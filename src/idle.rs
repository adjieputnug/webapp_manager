use crate::desktop::which;
use crate::tray::TrayEvent;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchResult {
    Idle,
    Exited,
    Quit,
}

pub fn extract_user_data_dir(cmd: &[String]) -> Option<String> {
    for (i, tok) in cmd.iter().enumerate() {
        if let Some(val) = tok.strip_prefix("--user-data-dir=") {
            return Some(val.to_string());
        }
        if tok == "--user-data-dir" && i + 1 < cmd.len() {
            return Some(cmd[i + 1].clone());
        }
    }
    None
}

pub fn cmdline_matches_user_data_dir(cmdline: &[u8], user_data_dir: &str) -> bool {
    let args: Vec<&[u8]> = cmdline
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .collect();
    let Some(first) = args.first() else {
        return false;
    };
    let bin_name = first.rsplit(|&b| b == b'/').next().unwrap_or(first);
    if bin_name == b"webapp-launch" {
        return false;
    }

    let eq_arg = format!("--user-data-dir={user_data_dir}").into_bytes();
    let dir_bytes = user_data_dir.as_bytes();
    if args.iter().any(|&a| a == eq_arg.as_slice()) {
        return true;
    }
    args.windows(2)
        .any(|w| w[0] == b"--user-data-dir" && w[1] == dir_bytes)
}

pub fn find_webapp_pids(user_data_dir: Option<&str>) -> Vec<i32> {
    let Some(dir) = user_data_dir else {
        return Vec::new();
    };
    let my_uid = unsafe { libc::getuid() };
    let my_pid = std::process::id() as i32;
    let mut pids = Vec::new();

    let Ok(entries) = fs::read_dir("/proc") else {
        return pids;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<i32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }
        let proc_dir = entry.path();
        if let Ok(meta) = fs::metadata(&proc_dir) {
            if meta.uid() != my_uid {
                continue;
            }
        } else {
            continue;
        }
        if let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) {
            if cmdline_matches_user_data_dir(&cmdline, dir) {
                pids.push(pid);
            }
        }
    }
    pids
}

pub fn is_webapp_running(child: &mut Child, user_data_dir: Option<&str>) -> bool {
    if matches!(child.try_wait(), Ok(None)) {
        return true;
    }
    !find_webapp_pids(user_data_dir).is_empty()
}

pub fn terminate_webapp(child: &mut Child, user_data_dir: Option<&str>) {
    if matches!(child.try_wait(), Ok(None)) {
        unsafe {
            libc::kill(child.id() as i32, libc::SIGTERM);
        }
    }
    for pid in find_webapp_pids(user_data_dir) {
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if !is_webapp_running(child, user_data_dir) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    for pid in find_webapp_pids(user_data_dir) {
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
    }
    let _ = child.wait();
}

fn wl_pack_str(s: &str) -> Vec<u8> {
    let mut b = s.as_bytes().to_vec();
    b.push(0);
    let pad = (4 - (b.len() % 4)) % 4;
    let mut out = (b.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&b);
    out.resize(out.len() + pad, 0);
    out
}

fn wl_msg(oid: u32, op: u16, payload: &[u8]) -> Vec<u8> {
    let size_op: u32 = (((8 + payload.len()) as u32) << 16) | (op as u32);
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&oid.to_le_bytes());
    out.extend_from_slice(&size_op.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn poll_readable(fd: i32, timeout_ms: i32) -> bool {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut pfd as *mut libc::pollfd, 1, timeout_ms) };
    rc > 0 && (pfd.revents & libc::POLLIN != 0)
}

pub fn pw_dump_has_active_call(json_str: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return false;
    };
    let Some(arr) = val.as_array() else {
        return false;
    };
    for obj in arr {
        let Some(info) = obj.get("info") else {
            continue;
        };
        if info.get("state").and_then(|v| v.as_str()) != Some("running") {
            continue;
        }
        let Some(props) = info.get("props") else {
            continue;
        };
        let media_class = props
            .get("media.class")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !matches!(
            media_class,
            "Stream/Input/Audio" | "Stream/Input/Video" | "Video/Source"
        ) {
            continue;
        }
        let media_name = props
            .get("media.name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let app_name = props
            .get("application.name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let lower_media = media_name.to_ascii_lowercase();
        let lower_app = app_name.to_ascii_lowercase();
        if lower_media.contains("peak detect")
            || lower_app == "pulseaudio volume control"
            || lower_app == "pavucontrol"
        {
            continue;
        }
        return true;
    }
    false
}

pub fn pactl_source_outputs_active(output: &str) -> bool {
    let mut in_block = false;
    let mut corked_no = false;
    let mut ignored = false;

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.starts_with("Source Output #") {
            if in_block && corked_no && !ignored {
                return true;
            }
            in_block = true;
            corked_no = false;
            ignored = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if line.eq_ignore_ascii_case("Corked: no") {
            corked_no = true;
        } else {
            let lower = line.to_ascii_lowercase();
            if lower.contains("peak detect")
                || lower.contains("pulseaudio volume control")
                || lower.contains("pavucontrol")
            {
                ignored = true;
            }
        }
    }

    in_block && corked_no && !ignored
}

fn webapp_has_camera_fd(user_data_dir: Option<&str>) -> bool {
    for pid in find_webapp_pids(user_data_dir) {
        let fd_dir = format!("/proc/{pid}/fd");
        let Ok(entries) = fs::read_dir(&fd_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Ok(target) = fs::read_link(entry.path()) {
                if target.to_string_lossy().starts_with("/dev/video") {
                    return true;
                }
            }
        }
    }
    false
}

fn has_power_inhibit() -> bool {
    if which("gdbus").is_none() {
        return false;
    }
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.PowerManagement.Inhibit",
            "--object-path",
            "/org/freedesktop/PowerManagement/Inhibit",
            "--method",
            "org.freedesktop.PowerManagement.Inhibit.HasInhibit",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
        .unwrap_or(false)
}

pub fn is_call_or_media_active(user_data_dir: Option<&str>) -> bool {
    if webapp_has_camera_fd(user_data_dir) {
        return true;
    }
    if which("pw-dump").is_some() {
        if let Ok(out) = Command::new("pw-dump").output() {
            if out.status.success()
                && pw_dump_has_active_call(&String::from_utf8_lossy(&out.stdout))
            {
                return true;
            }
        }
    }
    if which("pactl").is_some() {
        if let Ok(out) = Command::new("pactl")
            .args(["list", "source-outputs"])
            .output()
        {
            if out.status.success()
                && pactl_source_outputs_active(&String::from_utf8_lossy(&out.stdout))
            {
                return true;
            }
        }
    }
    has_power_inhibit()
}

pub fn wait_for_idle_wayland(
    child: &mut Child,
    user_data_dir: Option<&str>,
    timeout_ms: u32,
    rx: &mpsc::Receiver<TrayEvent>,
    on_activate: &dyn Fn(),
) -> Option<WatchResult> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let wl_display = std::env::var_os("WAYLAND_DISPLAY")?;
    let sock_path = if Path::new(&wl_display).is_absolute() {
        Path::new(&wl_display).to_path_buf()
    } else {
        Path::new(&runtime_dir).join(&wl_display)
    };
    if !sock_path.exists() {
        return None;
    }

    let mut stream = UnixStream::connect(&sock_path).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;

    // wl_display.get_registry -> oid 2, wl_display.sync -> oid 3
    stream.write_all(&wl_msg(1, 1, &2_u32.to_le_bytes())).ok()?;
    stream.write_all(&wl_msg(1, 0, &3_u32.to_le_bytes())).ok()?;

    let mut buf = Vec::new();
    let mut seat: Option<(u32, u32)> = None;
    let mut notifier: Option<(u32, u32)> = None;
    let mut sync_done = false;
    let init_deadline = Instant::now() + Duration::from_secs(2);
    let mut tmp = [0u8; 4096];

    while !sync_done && Instant::now() < init_deadline {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        let mut pos = 0;
        while pos + 8 <= buf.len() {
            let oid = u32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap());
            let sop = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap());
            let size = (sop >> 16) as usize;
            let op = (sop & 0xFFFF) as u16;
            if size < 8 || pos + size > buf.len() {
                break;
            }
            if oid == 2 && op == 0 && pos + 16 <= buf.len() {
                let name = u32::from_le_bytes(buf[pos + 8..pos + 12].try_into().unwrap());
                let slen = u32::from_le_bytes(buf[pos + 12..pos + 16].try_into().unwrap()) as usize;
                let str_end = pos + 16 + slen.saturating_sub(1);
                let padded = (slen + 3) & !3;
                let ver_pos = pos + 16 + padded;
                if str_end <= buf.len() && ver_pos + 4 <= buf.len() {
                    let iface = String::from_utf8_lossy(&buf[pos + 16..str_end]);
                    let ver = u32::from_le_bytes(buf[ver_pos..ver_pos + 4].try_into().unwrap());
                    if iface == "wl_seat" && seat.is_none() {
                        seat = Some((name, ver.min(1)));
                    } else if iface == "ext_idle_notifier_v1" && notifier.is_none() {
                        notifier = Some((name, ver.min(1)));
                    }
                }
            } else if oid == 3 && op == 0 {
                sync_done = true;
            }
            pos += size;
        }
        buf.drain(..pos);
    }

    let (seat_name, seat_ver) = seat?;
    let (notif_name, notif_ver) = notifier?;

    let mut bind_seat = seat_name.to_le_bytes().to_vec();
    bind_seat.extend_from_slice(&wl_pack_str("wl_seat"));
    bind_seat.extend_from_slice(&seat_ver.to_le_bytes());
    bind_seat.extend_from_slice(&4_u32.to_le_bytes());
    stream.write_all(&wl_msg(2, 0, &bind_seat)).ok()?;

    let mut bind_notif = notif_name.to_le_bytes().to_vec();
    bind_notif.extend_from_slice(&wl_pack_str("ext_idle_notifier_v1"));
    bind_notif.extend_from_slice(&notif_ver.to_le_bytes());
    bind_notif.extend_from_slice(&5_u32.to_le_bytes());
    stream.write_all(&wl_msg(2, 0, &bind_notif)).ok()?;

    // ext_idle_notifier_v1.get_idle_notification(id=6, timeout_ms, seat=4)
    let mut notif_req = Vec::with_capacity(12);
    notif_req.extend_from_slice(&6_u32.to_le_bytes());
    notif_req.extend_from_slice(&timeout_ms.max(1).to_le_bytes());
    notif_req.extend_from_slice(&4_u32.to_le_bytes());
    stream.write_all(&wl_msg(5, 1, &notif_req)).ok()?;

    stream.set_nonblocking(true).ok()?;
    let fd = stream.as_raw_fd();
    let timeout_dur = Duration::from_millis(u64::from(timeout_ms));
    let mut idle_fired = false;
    let mut deferred_idle_since: Option<Instant> = None;
    let mut last_media_check = Instant::now();

    while is_webapp_running(child, user_data_dir) {
        while let Ok(ev) = rx.try_recv() {
            match ev {
                TrayEvent::Quit => return Some(WatchResult::Quit),
                TrayEvent::Activate => on_activate(),
            }
        }
        if idle_fired && last_media_check.elapsed() >= Duration::from_secs(2) {
            last_media_check = Instant::now();
            if is_call_or_media_active(user_data_dir) {
                deferred_idle_since = None;
            } else {
                let since = deferred_idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= timeout_dur {
                    return Some(WatchResult::Idle);
                }
            }
        }
        if !poll_readable(fd, 500) {
            continue;
        }
        match stream.read(&mut tmp) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                let mut pos = 0;
                while pos + 8 <= buf.len() {
                    let oid = u32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap());
                    let sop = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap());
                    let size = (sop >> 16) as usize;
                    let op = (sop & 0xFFFF) as u16;
                    if size < 8 || pos + size > buf.len() {
                        break;
                    }
                    if oid == 6 && op == 0 {
                        if !is_call_or_media_active(user_data_dir) {
                            return Some(WatchResult::Idle);
                        }
                        idle_fired = true;
                        deferred_idle_since = None;
                        last_media_check = Instant::now();
                    } else if oid == 6 && op == 1 {
                        idle_fired = false;
                        deferred_idle_since = None;
                    }
                    pos += size;
                }
                buf.drain(..pos);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(_) => return None,
        }
    }

    Some(WatchResult::Exited)
}

fn parse_first_uint(s: &str) -> Option<u64> {
    let digits: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

pub fn get_session_idle_ms() -> Option<u64> {
    if which("gdbus").is_some() {
        if let Ok(out) = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.gnome.Mutter.IdleMonitor",
                "--object-path",
                "/org/gnome/Mutter/IdleMonitor/Core",
                "--method",
                "org.gnome.Mutter.IdleMonitor.GetIdletime",
            ])
            .output()
        {
            if out.status.success() {
                if let Some(ms) = parse_first_uint(&String::from_utf8_lossy(&out.stdout)) {
                    return Some(ms);
                }
            }
        }

        if let Ok(out) = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.ScreenSaver",
                "--object-path",
                "/ScreenSaver",
                "--method",
                "org.freedesktop.ScreenSaver.GetSessionIdleTime",
            ])
            .output()
        {
            if out.status.success() {
                if let Some(secs) = parse_first_uint(&String::from_utf8_lossy(&out.stdout)) {
                    return Some(secs * 1000);
                }
            }
        }
    }

    if which("xprintidle").is_some() {
        if let Ok(out) = Command::new("xprintidle").output() {
            if out.status.success() {
                if let Ok(ms) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    return Some(ms);
                }
            }
        }
    }

    None
}

pub fn wait_for_idle_or_exit(
    child: &mut Child,
    user_data_dir: Option<&str>,
    timeout_ms: u32,
    rx: &mpsc::Receiver<TrayEvent>,
    on_activate: &dyn Fn(),
) -> WatchResult {
    if let Some(res) = wait_for_idle_wayland(child, user_data_dir, timeout_ms, rx, on_activate) {
        return res;
    }

    let timeout_dur = Duration::from_millis(u64::from(timeout_ms));
    let mut last_idle_check = Instant::now();
    let mut last_call_active: Option<Instant> = None;
    while is_webapp_running(child, user_data_dir) {
        while let Ok(ev) = rx.try_recv() {
            match ev {
                TrayEvent::Quit => return WatchResult::Quit,
                TrayEvent::Activate => on_activate(),
            }
        }
        if last_idle_check.elapsed() >= Duration::from_secs(2) {
            last_idle_check = Instant::now();
            if is_call_or_media_active(user_data_dir) {
                last_call_active = Some(Instant::now());
            } else if let Some(idle_ms) = get_session_idle_ms() {
                let call_cooldown_done = last_call_active
                    .map(|t| t.elapsed() >= timeout_dur)
                    .unwrap_or(true);
                if idle_ms >= u64::from(timeout_ms) && call_cooldown_done {
                    return WatchResult::Idle;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    WatchResult::Exited
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmdline_exact_profile_matching_avoids_prefix_collision() {
        let personal = b"/app/extra/chrome\0--user-data-dir=/home/u/.var/webapps/whatsapp\0--app=https://web.whatsapp.com/\0";
        let work = b"/app/extra/chrome\0--user-data-dir=/home/u/.var/webapps/whatsapp-work\0--app=https://web.whatsapp.com/\0";
        let wrapper = b"/home/u/.local/bin/webapp-launch\0webapp-whatsapp\0--\0flatpak\0run\0com.google.Chrome\0--user-data-dir=/home/u/.var/webapps/whatsapp\0";
        let separate_flag = b"/app/extra/chrome\0--user-data-dir\0/home/u/.var/webapps/whatsapp\0";

        assert!(cmdline_matches_user_data_dir(
            personal,
            "/home/u/.var/webapps/whatsapp"
        ));
        assert!(!cmdline_matches_user_data_dir(
            personal,
            "/home/u/.var/webapps/whatsapp-work"
        ));
        assert!(!cmdline_matches_user_data_dir(
            work,
            "/home/u/.var/webapps/whatsapp"
        ));
        assert!(cmdline_matches_user_data_dir(
            work,
            "/home/u/.var/webapps/whatsapp-work"
        ));
        assert!(!cmdline_matches_user_data_dir(
            wrapper,
            "/home/u/.var/webapps/whatsapp"
        ));
        assert!(cmdline_matches_user_data_dir(
            separate_flag,
            "/home/u/.var/webapps/whatsapp"
        ));
    }

    #[test]
    fn pw_dump_detects_active_call_and_ignores_peak_meter() {
        let suspended = r#"[
            {"info": {"state": "suspended", "props": {"media.class": "Video/Source"}}}
        ]"#;
        assert!(!pw_dump_has_active_call(suspended));

        let peak_meter = r#"[
            {"info": {"state": "running", "props": {
                "media.class": "Stream/Input/Audio",
                "application.name": "PulseAudio Volume Control",
                "media.name": "Peak detect"
            }}}
        ]"#;
        assert!(!pw_dump_has_active_call(peak_meter));

        let active_mic = r#"[
            {"info": {"state": "running", "props": {
                "media.class": "Stream/Input/Audio",
                "application.name": "Google Chrome",
                "media.name": "RecordStream"
            }}}
        ]"#;
        assert!(pw_dump_has_active_call(active_mic));

        let active_cam = r#"[
            {"info": {"state": "running", "props": {
                "media.class": "Video/Source"
            }}}
        ]"#;
        assert!(pw_dump_has_active_call(active_cam));
    }

    #[test]
    fn pactl_detects_uncorked_call_and_ignores_meter() {
        let corked = "Source Output #10\n\tCorked: yes\n\tProperties:\n\t\tapplication.name = \"Google Chrome\"\n";
        assert!(!pactl_source_outputs_active(corked));

        let meter = "Source Output #11\n\tCorked: no\n\tProperties:\n\t\tmedia.name = \"Peak detect\"\n";
        assert!(!pactl_source_outputs_active(meter));

        let active = "Source Output #12\n\tCorked: no\n\tProperties:\n\t\tapplication.name = \"Google Chrome\"\n";
        assert!(pactl_source_outputs_active(active));
    }
}
