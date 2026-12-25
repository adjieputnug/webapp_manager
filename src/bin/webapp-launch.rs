use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::time::Duration;
use webapp_manager::config::{
    get_default_idle_timeout, load_locks, verify_password, MAX_IDLE_TIMEOUT_MINUTES,
};
use webapp_manager::idle::{
    extract_user_data_dir, is_webapp_running, terminate_webapp, wait_for_idle_or_exit, WatchResult,
};
use webapp_manager::prompts::{prompt_password, show_error};

const MAX_ATTEMPTS: usize = 3;

fn display_name_from_slug(slug: &str) -> String {
    slug.strip_prefix("webapp-")
        .unwrap_or(slug)
        .split('-')
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn prompt_and_verify(slug: &str, display_name: &str, initial_msg: &str) -> bool {
    let title = format!("Unlock {display_name}");
    let mut msg = initial_msg.to_string();

    for attempt in 1..=MAX_ATTEMPTS {
        let locks = load_locks();
        let Some(entry) = locks.get(slug) else {
            return true;
        };
        let Some(pwd) = prompt_password(&title, &msg) else {
            return false;
        };
        if verify_password(&pwd, entry) {
            return true;
        }
        let remaining = MAX_ATTEMPTS - attempt;
        if remaining > 0 {
            msg = format!("Incorrect password. {remaining} attempt(s) left:");
        } else {
            show_error(&title, "Too many incorrect password attempts.");
            return false;
        }
    }
    false
}

fn exec_browser(cmd: &[String]) -> ! {
    let err = Command::new(&cmd[0]).args(&cmd[1..]).exec();
    eprintln!("Failed to launch {}: {err}", cmd[0]);
    std::process::exit(1);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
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
    if !prompt_and_verify(
        slug,
        &display_name,
        &format!("Enter password to open {display_name}:"),
    ) {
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
                let msg = format!(
                    "{display_name} was locked due to inactivity.\nEnter password to unlock:"
                );
                if !prompt_and_verify(slug, &display_name, &msg) {
                    return ExitCode::from(1);
                }
            }
        }
    }
}
