use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use webapp_manager::blur::{pick_free_port, spawn_blur_injector};
use webapp_manager::config::{apps_dir, get_default_idle_timeout, load_locks, MAX_IDLE_TIMEOUT_MINUTES};
use webapp_manager::desktop::parse_webapp_desktop;
use webapp_manager::idle::{
    extract_user_data_dir, is_webapp_running, terminate_webapp, wait_for_idle_or_exit, WatchResult,
};
use webapp_manager::prompts::{display_name_from_slug, run_lock_screen, show_error};
use webapp_manager::tray::{
    focus_existing_window, spawn_tray, start_control_socket, try_activate_existing, TrayEvent,
};

fn unlock_via_lock_screen(slug: &str, idle: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut cmd = Command::new(exe);
    cmd.args(["--lock-screen", slug]);
    if idle {
        cmd.arg("--idle");
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

fn exec_browser(cmd: &[String]) -> ! {
    let err = Command::new(&cmd[0]).args(&cmd[1..]).exec();
    eprintln!("Failed to launch {}: {err}", cmd[0]);
    std::process::exit(1);
}

fn spawn_browser_with_optional_blur(
    cmd: &[String],
    privacy_blur: bool,
) -> std::io::Result<(Child, Option<(Arc<AtomicBool>, JoinHandle<()>)>)> {
    let mut effective_cmd = cmd.to_vec();
    let mut injector = None;

    if privacy_blur {
        if let Some(port) = pick_free_port() {
            effective_cmd.push(format!("--remote-debugging-port={port}"));
            let stop = Arc::new(AtomicBool::new(false));
            let handle = spawn_blur_injector(port, Arc::clone(&stop));
            injector = Some((stop, handle));
        }
    }

    let child = Command::new(&effective_cmd[0])
        .args(&effective_cmd[1..])
        .spawn()?;
    Ok((child, injector))
}

fn stop_injector(injector: Option<(Arc<AtomicBool>, JoinHandle<()>)>) {
    if let Some((stop, handle)) = injector {
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}

fn resolve_app_metadata(slug: &str) -> (String, String) {
    let desktop_path = apps_dir().join(format!("{slug}.desktop"));
    let locks = load_locks();
    let default_idle = get_default_idle_timeout();
    parse_webapp_desktop(&desktop_path, &locks, default_idle)
        .map(|app| (app.name, app.icon))
        .unwrap_or_else(|| (display_name_from_slug(slug), String::new()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.len() >= 3 && args[1] == "--lock-screen" {
        let slug = &args[2];
        let idle = args.iter().skip(3).any(|a| a == "--idle");
        return if run_lock_screen(slug, idle) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    let Some(sep) = args.iter().position(|a| a == "--") else {
        eprintln!("Usage: webapp-launch <slug> [--privacy-blur] [--tray] -- <command> [args...]");
        return ExitCode::from(2);
    };
    if sep < 2 || sep + 1 >= args.len() {
        eprintln!("Usage: webapp-launch <slug> [--privacy-blur] [--tray] -- <command> [args...]");
        return ExitCode::from(2);
    }

    let slug = &args[1];
    let wrapper_args = &args[2..sep];
    let privacy_blur = wrapper_args.iter().any(|a| a == "--privacy-blur");
    let use_tray = wrapper_args.iter().any(|a| a == "--tray");
    let cmd = &args[sep + 1..];

    if use_tray && try_activate_existing(slug) {
        return ExitCode::SUCCESS;
    }

    let is_locked = load_locks().contains_key(slug);
    if !is_locked && !privacy_blur && !use_tray {
        exec_browser(cmd);
    }

    if is_locked && !unlock_via_lock_screen(slug, false) {
        return ExitCode::from(1);
    }

    let (app_name, icon_path) = resolve_app_metadata(slug);
    let user_data_dir = extract_user_data_dir(cmd);

    let (tx, rx) = mpsc::channel::<TrayEvent>();
    let stop_sock = Arc::new(AtomicBool::new(false));
    let sock_guard = if use_tray {
        start_control_socket(slug, tx.clone(), Arc::clone(&stop_sock))
    } else {
        None
    };
    let tray_handle = if use_tray {
        spawn_tray(slug, &app_name, &icon_path, tx)
    } else {
        None
    };

    let mut exit_code = ExitCode::SUCCESS;
    let mut needs_unlock = false;

    'outer: loop {
        let (mut child, injector) = match spawn_browser_with_optional_blur(cmd, privacy_blur) {
            Ok(pair) => pair,
            Err(err) => {
                show_error(
                    &format!("Launch {app_name}"),
                    &format!("Failed to start browser: {err}"),
                );
                exit_code = ExitCode::from(1);
                break 'outer;
            }
        };

        std::thread::sleep(Duration::from_secs(2));

        let in_tray_since;

        if is_webapp_running(&mut child, user_data_dir.as_deref()) {
            let locks = load_locks();
            let timeout_min = locks
                .get(slug)
                .map(|e| {
                    e.idle_timeout_minutes
                        .unwrap_or_else(get_default_idle_timeout)
                        .min(MAX_IDLE_TIMEOUT_MINUTES)
                })
                .unwrap_or(0);

            let on_activate = || focus_existing_window(slug);

            if timeout_min > 0 {
                let timeout_ms = timeout_min.saturating_mul(60_000);
                match wait_for_idle_or_exit(&mut child, user_data_dir.as_deref(), timeout_ms, &rx, &on_activate) {
                    WatchResult::Quit => {
                        stop_injector(injector);
                        terminate_webapp(&mut child, user_data_dir.as_deref());
                        break 'outer;
                    }
                    WatchResult::Idle => {
                        stop_injector(injector);
                        terminate_webapp(&mut child, user_data_dir.as_deref());
                        if unlock_via_lock_screen(slug, true) {
                            continue 'outer;
                        }
                        if !use_tray {
                            break 'outer;
                        }
                        needs_unlock = true;
                        in_tray_since = Instant::now();
                    }
                    WatchResult::Exited => {
                        stop_injector(injector);
                        if !use_tray {
                            break 'outer;
                        }
                        needs_unlock = true;
                        in_tray_since = Instant::now();
                    }
                }
            } else {
                while is_webapp_running(&mut child, user_data_dir.as_deref()) {
                    while let Ok(ev) = rx.try_recv() {
                        match ev {
                            TrayEvent::Quit => {
                                stop_injector(injector);
                                terminate_webapp(&mut child, user_data_dir.as_deref());
                                break 'outer;
                            }
                            TrayEvent::Activate => on_activate(),
                        }
                    }
                    std::thread::sleep(Duration::from_millis(300));
                }
                stop_injector(injector);
                if !use_tray {
                    break 'outer;
                }
                needs_unlock = true;
                in_tray_since = Instant::now();
            }
        } else {
            stop_injector(injector);
            if !use_tray {
                break 'outer;
            }
            needs_unlock = true;
            in_tray_since = Instant::now();
        }

        if tray_handle.is_none() && sock_guard.is_none() {
            break 'outer;
        }

        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(TrayEvent::Quit) => break 'outer,
                Ok(TrayEvent::Activate) => {
                    if load_locks().contains_key(slug) && needs_unlock {
                        if unlock_via_lock_screen(slug, false) {
                            needs_unlock = false;
                            continue 'outer;
                        }
                    } else {
                        continue 'outer;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !needs_unlock {
                        if let Some(entry) = load_locks().get(slug) {
                            let timeout_min = entry
                                .idle_timeout_minutes
                                .unwrap_or_else(get_default_idle_timeout)
                                .min(MAX_IDLE_TIMEOUT_MINUTES);
                            if timeout_min > 0
                                && in_tray_since.elapsed()
                                    >= Duration::from_secs(u64::from(timeout_min) * 60)
                            {
                                needs_unlock = true;
                            }
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break 'outer,
            }
        }
    }

    if let Some(handle) = tray_handle {
        handle.shutdown();
    }
    stop_sock.store(true, Ordering::Relaxed);
    if let Some((sock_path, handle)) = sock_guard {
        let _ = handle.join();
        let _ = std::fs::remove_file(sock_path);
    }

    exit_code
}
