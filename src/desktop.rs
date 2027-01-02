use crate::config::{
    apps_dir, effective_idle_timeout, get_default_idle_timeout, hash_password, home_dir,
    launcher_bin, load_locks, native_webapps_dir, save_locks, LockEntry,
};
use crate::icons::fetch_favicon;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserKind {
    Flatpak,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserOption {
    pub label: String,
    pub kind: BrowserKind,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct WebApp {
    pub path: PathBuf,
    pub wm_class: String,
    pub slug: String,
    pub name: String,
    pub url: String,
    pub icon: String,
    pub user_data_dir: String,
    pub browser_kind: BrowserKind,
    pub browser_target: String,
    pub use_x11: bool,
    pub mute_audio: bool,
    pub privacy_blur: bool,
    pub use_tray: bool,
    pub mobile_mode: bool,
    pub exec: String,
    pub locked: bool,
    pub idle_timeout_minutes: u32,
}

pub const MOBILE_WINDOW_SIZE: &str = "430,800";
pub const MOBILE_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

const FLATPAK_BROWSERS: &[(&str, &str)] = &[
    ("Google Chrome (Flatpak)", "com.google.Chrome"),
    ("Brave (Flatpak)", "com.brave.Browser"),
    ("Chromium (Flatpak)", "org.chromium.Chromium"),
    ("Microsoft Edge (Flatpak)", "com.microsoft.Edge"),
    ("Vivaldi (Flatpak)", "com.vivaldi.Vivaldi"),
];

const NATIVE_BROWSERS: &[(&str, &str)] = &[
    ("Google Chrome (System)", "google-chrome-stable"),
    ("Google Chrome (System)", "google-chrome"),
    ("Chromium (System)", "chromium"),
    ("Chromium (System)", "chromium-browser"),
    ("Brave (System)", "brave-browser"),
    ("Brave (System)", "brave"),
    ("Microsoft Edge (System)", "microsoft-edge-stable"),
    ("Microsoft Edge (System)", "microsoft-edge"),
    ("Vivaldi (System)", "vivaldi-stable"),
    ("Vivaldi (System)", "vivaldi"),
];

pub fn which(cmd: &str) -> Option<PathBuf> {
    let p = Path::new(cmd);
    if cmd.contains('/') {
        if is_executable(p) {
            return Some(p.to_path_buf());
        }
        return None;
    }
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let candidate = dir.join(cmd);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "webapp".to_string()
    } else {
        trimmed
    }
}

pub fn normalize_url(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() {
        return String::new();
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        u.to_string()
    } else {
        format!("https://{u}")
    }
}

pub fn discover_browsers() -> Vec<BrowserOption> {
    let mut found = Vec::new();
    let installed_flatpaks: HashSet<String> = Command::new("flatpak")
        .args(["list", "--app", "--columns=application"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    for (label, target) in FLATPAK_BROWSERS {
        if installed_flatpaks.contains(*target) {
            found.push(BrowserOption {
                label: (*label).to_string(),
                kind: BrowserKind::Flatpak,
                target: (*target).to_string(),
            });
        }
    }

    let mut seen_native_labels = HashSet::new();
    for (label, target) in NATIVE_BROWSERS {
        if !seen_native_labels.contains(*label) && which(target).is_some() {
            found.push(BrowserOption {
                label: (*label).to_string(),
                kind: BrowserKind::Native,
                target: (*target).to_string(),
            });
            seen_native_labels.insert(*label);
        }
    }

    if found.is_empty() {
        found.push(BrowserOption {
            label: "Google Chrome (Flatpak)".to_string(),
            kind: BrowserKind::Flatpak,
            target: "com.google.Chrome".to_string(),
        });
    }
    found
}

pub fn profile_dir_for(kind: &BrowserKind, target: &str, slug: &str) -> PathBuf {
    match kind {
        BrowserKind::Flatpak => home_dir()
            .join(".var")
            .join("app")
            .join(target)
            .join("data")
            .join("webapps")
            .join(slug),
        BrowserKind::Native => native_webapps_dir().join(slug),
    }
}

pub fn refresh_desktop_caches() {
    let apps = apps_dir().to_string_lossy().to_string();
    let cmds: &[(&str, &[&str])] = &[
        ("update-desktop-database", &[&apps]),
        ("kbuildsycoca6", &["--noincremental"]),
    ];
    for (bin, args) in cmds {
        if which(bin).is_some() {
            let _ = Command::new(bin)
                .args(*args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}

pub fn parse_webapp_desktop(
    path: &Path,
    locks: &std::collections::BTreeMap<String, LockEntry>,
    default_idle: u32,
) -> Option<WebApp> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_desktop_entry = false;
    let mut name = None;
    let mut exec_line = None;
    let mut icon = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "Name" => name = Some(v.trim().to_string()),
                "Exec" => exec_line = Some(v.trim().to_string()),
                "Icon" => icon = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }

    if !in_desktop_entry && exec_line.is_none() && name.is_none() {
        return None;
    }

    let exec_str = exec_line.unwrap_or_default();
    let mut tokens: Vec<String> = shlex::split(&exec_str)
        .unwrap_or_else(|| exec_str.split_whitespace().map(str::to_string).collect());

    let mut privacy_blur = false;
    let mut use_tray = false;
    if let Some(first) = tokens.first() {
        let is_launcher = Path::new(first)
            .file_name()
            .and_then(|n| n.to_str())
            == Some("webapp-launch");
        if is_launcher {
            if let Some(pos) = tokens.iter().position(|t| t == "--") {
                privacy_blur = tokens[1..pos].iter().any(|t| t == "--privacy-blur");
                use_tray = tokens[1..pos].iter().any(|t| t == "--tray");
                tokens = tokens[pos + 1..].to_vec();
            }
        }
    }

    let mut url = String::new();
    let mut user_data_dir = String::new();
    let mut browser_target = "com.google.Chrome".to_string();
    let mut browser_kind = BrowserKind::Flatpak;

    for i in 0..tokens.len() {
        let tok = &tokens[i];
        if tok == "run" && i + 1 < tokens.len() && tokens.first().map(String::as_str) == Some("flatpak") {
            browser_target = tokens[i + 1].clone();
            browser_kind = BrowserKind::Flatpak;
        } else if let Some(u) = tok.strip_prefix("--app=") {
            url = u.to_string();
        } else if let Some(p) = tok.strip_prefix("--user-data-dir=") {
            user_data_dir = p.to_string();
        }
    }

    if let Some(first) = tokens.first() {
        if first != "flatpak" {
            browser_kind = BrowserKind::Native;
            browser_target = Path::new(first)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(first)
                .to_string();
        }
    }

    let wm_class = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("webapp")
        .to_string();
    let slug = wm_class
        .strip_prefix("webapp-")
        .unwrap_or(&wm_class)
        .to_string();
    let lock_entry = locks.get(&wm_class);
    let locked = lock_entry.is_some();
    let idle_timeout_minutes = lock_entry
        .map(|e| effective_idle_timeout(e, default_idle))
        .unwrap_or(default_idle);
    let use_x11 = tokens.iter().any(|t| t == "--ozone-platform=x11");
    let mute_audio = tokens.iter().any(|t| t == "--mute-audio");
    let mobile_mode = tokens
        .iter()
        .any(|t| t.starts_with("--window-size=") || (t.starts_with("--user-agent=") && t.contains("Mobile")));

    Some(WebApp {
        path: path.to_path_buf(),
        wm_class,
        slug: slug.clone(),
        name: name.unwrap_or(slug),
        url,
        icon: icon.unwrap_or_default(),
        user_data_dir,
        browser_kind,
        browser_target,
        use_x11,
        mute_audio,
        privacy_blur,
        use_tray,
        mobile_mode,
        exec: exec_str,
        locked,
        idle_timeout_minutes,
    })
}

pub fn load_webapps() -> Vec<WebApp> {
    let dir = apps_dir();
    if !dir.is_dir() {
        return Vec::new();
    }
    let locks = load_locks();
    let default_idle = get_default_idle_timeout();
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    n.starts_with("webapp-")
                        && n.ends_with(".desktop")
                        && n != "webapp-manager.desktop"
                })
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|p| parse_webapp_desktop(&p, &locks, default_idle))
        .collect()
}

fn quote_arg(arg: &str) -> String {
    shlex::try_quote(arg)
        .map(|cow| cow.into_owned())
        .unwrap_or_else(|_| arg.to_string())
}

#[allow(clippy::too_many_arguments)]
pub fn save_webapp(
    name: &str,
    url: &str,
    browser: &BrowserOption,
    icon_input: &str,
    existing: Option<&WebApp>,
    use_x11: bool,
    mute_audio: bool,
    privacy_blur: bool,
    use_tray: bool,
    mobile_mode: bool,
    want_lock: bool,
    new_password: Option<&str>,
    idle_timeout_minutes: u32,
) -> std::io::Result<()> {
    let apps = apps_dir();
    fs::create_dir_all(&apps)?;

    let slug = if let Some(ex) = existing {
        ex.slug.clone()
    } else {
        let base = slugify(name);
        let mut candidate = base.clone();
        let mut counter = 2_u32;
        while apps.join(format!("webapp-{candidate}.desktop")).exists() {
            candidate = format!("{base}-{counter}");
            counter += 1;
        }
        candidate
    };

    let pdir = if let Some(ex) = existing.filter(|e| !e.user_data_dir.is_empty()) {
        PathBuf::from(&ex.user_data_dir)
    } else {
        profile_dir_for(&browser.kind, &browser.target, &slug)
    };
    fs::create_dir_all(&pdir)?;

    let trimmed_icon = icon_input.trim();
    let icon_path = if !trimmed_icon.is_empty() && Path::new(trimmed_icon).exists() {
        PathBuf::from(trimmed_icon)
    } else {
        fetch_favicon(url, name, &slug)
    };

    let wm_class = format!("webapp-{slug}");
    let ozone_flag = if use_x11 { " --ozone-platform=x11" } else { "" };
    let mute_flag = if mute_audio { " --mute-audio" } else { "" };
    let mobile_flags = if mobile_mode {
        format!(
            " --window-size={} --user-agent={}",
            MOBILE_WINDOW_SIZE,
            quote_arg(MOBILE_USER_AGENT)
        )
    } else {
        String::new()
    };
    let pdir_quoted = quote_arg(&pdir.to_string_lossy());
    let url_quoted = quote_arg(url);

    let browser_cmd = match browser.kind {
        BrowserKind::Flatpak => format!(
            "flatpak run {} --user-data-dir={} --app={}{}{}{} --class={}",
            browser.target, pdir_quoted, url_quoted, ozone_flag, mute_flag, mobile_flags, wm_class
        ),
        BrowserKind::Native => format!(
            "{} --user-data-dir={} --app={}{}{}{} --class={}",
            browser.target, pdir_quoted, url_quoted, ozone_flag, mute_flag, mobile_flags, wm_class
        ),
    };

    if existing.map(|e| e.mobile_mode) != Some(mobile_mode) {
        reset_saved_window_placement(&pdir);
    }

    let mut locks = load_locks();
    if want_lock {
        let mut entry = if let Some(pwd) = new_password {
            hash_password(pwd, Some(idle_timeout_minutes))
        } else if let Some(mut old_entry) = locks.remove(&wm_class) {
            old_entry.idle_timeout_minutes = Some(idle_timeout_minutes);
            old_entry
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Missing password for new lock",
            ));
        };
        entry.idle_timeout_minutes = Some(idle_timeout_minutes);
        locks.insert(wm_class.clone(), entry);
        save_locks(&locks)?;
    } else if locks.remove(&wm_class).is_some() {
        save_locks(&locks)?;
    }

    let exec_cmd = if want_lock || privacy_blur || use_tray {
        let mut flags = String::new();
        if privacy_blur {
            flags.push_str(" --privacy-blur");
        }
        if use_tray {
            flags.push_str(" --tray");
        }
        format!(
            "{} {}{} -- {}",
            quote_arg(&launcher_bin().to_string_lossy()),
            wm_class,
            flags,
            browser_cmd
        )
    } else {
        browser_cmd
    };

    let desktop_path = apps.join(format!("{wm_class}.desktop"));
    let desktop_content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={name}\n\
         Comment={name} Web App (Isolated)\n\
         Exec={exec_cmd}\n\
         Icon={}\n\
         StartupWMClass={wm_class}\n\
         Terminal=false\n\
         Categories=Network;WebBrowser;\n",
        icon_path.display()
    );
    fs::write(desktop_path, desktop_content)?;
    refresh_desktop_caches();
    Ok(())
}

pub fn delete_webapp(item: &WebApp, remove_data: bool) {
    let _ = fs::remove_file(&item.path);
    let mut locks = load_locks();
    if locks.remove(&item.wm_class).is_some() {
        let _ = save_locks(&locks);
    }
    if remove_data && !item.user_data_dir.is_empty() {
        let _ = fs::remove_dir_all(&item.user_data_dir);
    }
    refresh_desktop_caches();
}

pub fn is_likely_mobile_url(url: &str) -> bool {
    let trimmed = url.trim().to_ascii_lowercase();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&trimmed);
    let (host_port, rest_path) = match without_scheme.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (without_scheme, String::new()),
    };
    let host = host_port
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    if ["m.", "mobile.", "wap.", "touch."]
        .iter()
        .any(|prefix| host.starts_with(prefix))
    {
        return true;
    }
    let path = rest_path.split(['?', '#']).next().unwrap_or("");
    path == "/m" || path == "/mobile" || path.starts_with("/m/") || path.starts_with("/mobile/")
}

pub fn detect_mobile_web(url: &str) -> bool {
    if is_likely_mobile_url(url) {
        return true;
    }
    use std::io::Read;
    let Ok(resp) = ureq::get(url)
        .timeout(std::time::Duration::from_secs(3))
        .set("User-Agent", MOBILE_USER_AGENT)
        .call()
    else {
        return false;
    };
    let mut buf = Vec::new();
    let _ = resp.into_reader().take(16_384).read_to_end(&mut buf);
    let lower = String::from_utf8_lossy(&buf).to_ascii_lowercase();
    if let Some(start) = lower.find("<title") {
        if let Some(gt) = lower[start..].find('>') {
            let content_start = start + gt + 1;
            if let Some(end) = lower[content_start..].find("</title>") {
                let title = &lower[content_start..content_start + end];
                return title.contains("mobile");
            }
        }
    }
    false
}

pub fn reset_saved_window_placement(user_data_dir: &Path) {
    let prefs_path = user_data_dir.join("Default").join("Preferences");
    let Ok(raw) = fs::read_to_string(&prefs_path) else {
        return;
    };
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    let mut changed = false;
    if let Some(browser) = val.get_mut("browser").and_then(|v| v.as_object_mut()) {
        changed |= browser.remove("app_window_placement").is_some();
        changed |= browser.remove("window_placement").is_some();
    }
    if changed {
        if let Ok(updated) = serde_json::to_string(&val) {
            let _ = fs::write(&prefs_path, updated);
        }
    }
}

pub fn is_whatsapp_url(url: &str) -> bool {
    let trimmed = url.trim().to_ascii_lowercase();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&trimmed);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    host == "whatsapp.com" || host.ends_with(".whatsapp.com")
}

pub fn set_webapp_privacy_blur(item: &WebApp, enabled: bool) -> std::io::Result<()> {
    let browser = BrowserOption {
        label: item.browser_target.clone(),
        kind: item.browser_kind.clone(),
        target: item.browser_target.clone(),
    };
    save_webapp(
        &item.name,
        &item.url,
        &browser,
        &item.icon,
        Some(item),
        item.use_x11,
        item.mute_audio,
        enabled,
        item.use_tray,
        item.mobile_mode,
        item.locked,
        None,
        item.idle_timeout_minutes,
    )
}

pub fn set_webapp_tray(item: &WebApp, enabled: bool) -> std::io::Result<()> {
    let browser = BrowserOption {
        label: item.browser_target.clone(),
        kind: item.browser_kind.clone(),
        target: item.browser_target.clone(),
    };
    save_webapp(
        &item.name,
        &item.url,
        &browser,
        &item.icon,
        Some(item),
        item.use_x11,
        item.mute_audio,
        item.privacy_blur,
        enabled,
        item.mobile_mode,
        item.locked,
        None,
        item.idle_timeout_minutes,
    )
}

pub fn set_webapp_mobile_mode(item: &WebApp, enabled: bool) -> std::io::Result<()> {
    let browser = BrowserOption {
        label: item.browser_target.clone(),
        kind: item.browser_kind.clone(),
        target: item.browser_target.clone(),
    };
    save_webapp(
        &item.name,
        &item.url,
        &browser,
        &item.icon,
        Some(item),
        item.use_x11,
        item.mute_audio,
        item.privacy_blur,
        item.use_tray,
        enabled,
        item.locked,
        None,
        item.idle_timeout_minutes,
    )
}

pub fn launch_webapp(item: &WebApp) {
    if item.exec.is_empty() {
        return;
    }
    let parts = shlex::split(&item.exec)
        .unwrap_or_else(|| item.exec.split_whitespace().map(str::to_string).collect());
    if let Some((prog, args)) = parts.split_first() {
        let _ = Command::new(prog)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn slugify_and_normalize() {
        assert_eq!(slugify("  My Gemini App! "), "my-gemini-app");
        assert_eq!(slugify("///"), "webapp");
        assert_eq!(normalize_url("gemini.google.com"), "https://gemini.google.com");
        assert_eq!(normalize_url("http://localhost:8080"), "http://localhost:8080");
        assert!(is_whatsapp_url("https://web.whatsapp.com/"));
        assert!(is_whatsapp_url("whatsapp.com"));
        assert!(!is_whatsapp_url("https://gemini.google.com"));
        assert!(is_likely_mobile_url("https://m.example.com/auth/login"));
        assert!(is_likely_mobile_url("https://mobile.example.com/"));
        assert!(is_likely_mobile_url("https://example.com/mobile/home"));
        assert!(is_likely_mobile_url("https://example.com/m"));
        assert!(!is_likely_mobile_url("https://www.example.com/mail"));
    }

    #[test]
    fn reset_window_placement_preserves_other_prefs() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("webapp_mgr_prefs_{uniq}"));
        let def = dir.join("Default");
        fs::create_dir_all(&def).unwrap();
        let prefs = def.join("Preferences");
        fs::write(
            &prefs,
            r#"{"profile":{"name":"Default"},"browser":{"app_window_placement":{"m":{}},"window_placement":{"left":0},"has_seen_welcome_page":true}}"#,
        )
        .unwrap();
        reset_saved_window_placement(&dir);
        let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&prefs).unwrap()).unwrap();
        assert!(v["browser"].get("app_window_placement").is_none());
        assert!(v["browser"].get("window_placement").is_none());
        assert_eq!(v["browser"]["has_seen_welcome_page"], true);
        assert_eq!(v["profile"]["name"], "Default");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_locked_and_unlocked_desktop_entries() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("webapp_mgr_desk_{uniq}"));
        fs::create_dir_all(&dir).unwrap();

        let unlocked_path = dir.join("webapp-notes.desktop");
        fs::write(
            &unlocked_path,
            "[Desktop Entry]\nType=Application\nName=Notes\n\
             Exec=/home/user/.local/bin/webapp-launch webapp-notes --tray -- flatpak run com.google.Chrome --user-data-dir=/tmp/notes --app=https://notes.example --ozone-platform=x11 --class=webapp-notes\n\
             Icon=/tmp/notes.png\n",
        )
        .unwrap();

        let locked_path = dir.join("webapp-mail.desktop");
        fs::write(
            &locked_path,
            "[Desktop Entry]\nType=Application\nName=Mail\n\
             Exec=/home/user/.local/bin/webapp-launch webapp-mail --privacy-blur --tray -- chromium --user-data-dir=/tmp/mail --app=https://mail.example --mute-audio --class=webapp-mail\n\
             Icon=/tmp/mail.png\n",
        )
        .unwrap();

        let blur_only_path = dir.join("webapp-chat.desktop");
        fs::write(
            &blur_only_path,
            "[Desktop Entry]\nType=Application\nName=Chat\n\
             Exec=/home/user/.local/bin/webapp-launch webapp-chat --privacy-blur -- chromium --user-data-dir=/tmp/chat --app=https://chat.example --window-size=430,800 --class=webapp-chat\n\
             Icon=/tmp/chat.png\n",
        )
        .unwrap();

        let mut locks = BTreeMap::new();
        locks.insert("webapp-mail".to_string(), hash_password("pw", Some(12)));

        let u = parse_webapp_desktop(&unlocked_path, &locks, 5).unwrap();
        assert_eq!(u.slug, "notes");
        assert_eq!(u.browser_kind, BrowserKind::Flatpak);
        assert_eq!(u.browser_target, "com.google.Chrome");
        assert!(u.use_x11);
        assert!(u.use_tray);
        assert!(!u.mute_audio);
        assert!(!u.privacy_blur);
        assert!(!u.locked);

        let l = parse_webapp_desktop(&locked_path, &locks, 5).unwrap();
        assert_eq!(l.slug, "mail");
        assert_eq!(l.browser_kind, BrowserKind::Native);
        assert_eq!(l.browser_target, "chromium");
        assert!(!l.use_x11);
        assert!(l.use_tray);
        assert!(l.mute_audio);
        assert!(l.privacy_blur);
        assert!(l.locked);
        assert_eq!(l.idle_timeout_minutes, 12);

        let b = parse_webapp_desktop(&blur_only_path, &locks, 5).unwrap();
        assert!(b.privacy_blur);
        assert!(!b.use_tray);
        assert!(b.mobile_mode);
        assert!(!b.locked);

        let _ = fs::remove_dir_all(&dir);
    }
}
