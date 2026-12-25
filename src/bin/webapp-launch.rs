use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::time::Duration;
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

    if args.len() < 4 || args[2] != "--" {
        eprintln!("Usage: webapp-launch <slug> -- <command> [args...]");
        return ExitCode::from(2);
    }

    let slug = &args[1];
    let cmd = &args[3..];

    if !load_locks().contains_key(slug) {
        exec_browser(cmd);
    }

    let display_name = display_name_from_slug(slug);
    if !unlock_via_lock_screen(slug, false) {
        return ExitCode::from(1);
    }

    let user_data_dir = extract_user_data_dir(cmd);

    loop {
        let locks = load_locks();
        let Some(entry) = locks.get(slug) else {
            exec_browser(cmd);
        };
        let timeout_min = entry
            .idle_timeout_minutes
            .unwrap_or_else(get_default_idle_timeout)
            .min(MAX_IDLE_TIMEOUT_MINUTES);

        if timeout_min == 0 {
            exec_browser(cmd);
        }

        let mut child = match Command::new(&cmd[0]).args(&cmd[1..]).spawn() {
            Ok(c) => c,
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
            return ExitCode::SUCCESS;
        }

        let timeout_ms = timeout_min.saturating_mul(60_000);
        match wait_for_idle_or_exit(&mut child, user_data_dir.as_deref(), timeout_ms) {
            WatchResult::Exited => return ExitCode::SUCCESS,
            WatchResult::Idle => {
                terminate_webapp(&mut child, user_data_dir.as_deref());
                if !unlock_via_lock_screen(slug, true) {
                    return ExitCode::from(1);
                }
            }
        }
    }
}
