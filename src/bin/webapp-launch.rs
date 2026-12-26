use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use webapp_manager::blur::{pick_free_port, spawn_blur_injector};
use webapp_manager::config::{get_default_idle_timeout, load_locks, MAX_IDLE_TIMEOUT_MINUTES};
use webapp_manager::idle::{
    extract_user_data_dir, is_webapp_running, terminate_webapp, wait_for_idle_or_exit, WatchResult,
};
use webapp_manager::prompts::{display_name_from_slug, run_lock_screen, show_error};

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
        eprintln!("Usage: webapp-launch <slug> [--privacy-blur] -- <command> [args...]");
        return ExitCode::from(2);
    };
    if sep < 2 || sep + 1 >= args.len() {
        eprintln!("Usage: webapp-launch <slug> [--privacy-blur] -- <command> [args...]");
        return ExitCode::from(2);
    }

    let slug = &args[1];
    let privacy_blur = args[2..sep].iter().any(|a| a == "--privacy-blur");
    let cmd = &args[sep + 1..];
    let display_name = display_name_from_slug(slug);
    let user_data_dir = extract_user_data_dir(cmd);

    let is_locked = load_locks().contains_key(slug);
    if !is_locked && !privacy_blur {
        exec_browser(cmd);
    }

    if is_locked && !unlock_via_lock_screen(slug, false) {
        return ExitCode::from(1);
    }

    loop {
        let locks = load_locks();
        let entry = locks.get(slug);
        if entry.is_none() && !privacy_blur {
            exec_browser(cmd);
        }

        let timeout_min = entry
            .map(|e| {
                e.idle_timeout_minutes
                    .unwrap_or_else(get_default_idle_timeout)
                    .min(MAX_IDLE_TIMEOUT_MINUTES)
            })
            .unwrap_or(0);

        if timeout_min == 0 && !privacy_blur {
            exec_browser(cmd);
        }

        let (mut child, injector) = match spawn_browser_with_optional_blur(cmd, privacy_blur) {
            Ok(pair) => pair,
            Err(err) => {
                show_error(
                    &format!("Launch {display_name}"),
                    &format!("Failed to start browser: {err}"),
                );
                return ExitCode::from(1);
            }
        };

        std::thread::sleep(Duration::from_secs(2));
        if !is_webapp_running(&mut child, user_data_dir.as_deref()) {
            stop_injector(injector);
            return ExitCode::SUCCESS;
        }

        if timeout_min == 0 {
            while is_webapp_running(&mut child, user_data_dir.as_deref()) {
                std::thread::sleep(Duration::from_secs(2));
            }
            stop_injector(injector);
            return ExitCode::SUCCESS;
        }

        let timeout_ms = timeout_min.saturating_mul(60_000);
        match wait_for_idle_or_exit(&mut child, user_data_dir.as_deref(), timeout_ms) {
            WatchResult::Exited => {
                stop_injector(injector);
                return ExitCode::SUCCESS;
            }
            WatchResult::Idle => {
                stop_injector(injector);
                terminate_webapp(&mut child, user_data_dir.as_deref());
                if !unlock_via_lock_screen(slug, true) {
                    return ExitCode::from(1);
                }
            }
        }
    }
}
