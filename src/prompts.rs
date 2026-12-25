use crate::desktop::which;
use eframe::egui;
use std::process::Command;

pub fn prompt_password(title: &str, message: &str) -> Option<String> {
    if which("kdialog").is_some() {
        if let Ok(out) = Command::new("kdialog")
            .args(["--title", title, "--password", message])
            .output()
        {
            return if out.status.success() {
                Some(
                    String::from_utf8_lossy(&out.stdout)
                        .trim_end_matches(['\r', '\n'])
                        .to_string(),
                )
            } else {
                None
            };
        }
    }

    if which("zenity").is_some() {
        if let Ok(out) = Command::new("zenity")
            .args(["--password", "--title", title, "--text", message])
            .output()
        {
            return if out.status.success() {
                Some(
                    String::from_utf8_lossy(&out.stdout)
                        .trim_end_matches(['\r', '\n'])
                        .to_string(),
                )
            } else {
                None
            };
        }
    }

    prompt_password_egui(title, message)
}

pub fn show_error(title: &str, message: &str) {
    if which("kdialog").is_some() {
        let _ = Command::new("kdialog")
            .args(["--title", title, "--error", message])
            .status();
    } else if which("zenity").is_some() {
        let _ = Command::new("zenity")
            .args(["--error", "--title", title, "--text", message])
            .status();
    } else {
        show_error_egui(title, message);
    }
}

pub fn browse_icon_file() -> Option<String> {
    if which("kdialog").is_some() {
        if let Ok(out) = Command::new("kdialog")
            .args([
                "--title",
                "Choose Icon",
                "--getopenfilename",
                ".",
                "Images (*.png *.svg *.ico *.jpg *.webp)",
            ])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
            return None;
        }
    }

    if which("zenity").is_some() {
        if let Ok(out) = Command::new("zenity")
            .args([
                "--file-selection",
                "--title=Choose Icon",
                "--file-filter=Images | *.png *.svg *.ico *.jpg *.webp",
            ])
            .output()
        {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
            return None;
        }
    }

    None
}

struct PasswordPromptApp {
    message: String,
    password: String,
    submitted: Option<String>,
    focused: bool,
}

impl eframe::App for PasswordPromptApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(&self.message);
                ui.add_space(8.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .desired_width(f32::INFINITY),
                );
                if !self.focused {
                    resp.request_focus();
                    self.focused = true;
                }
                let enter_pressed =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() || enter_pressed {
                        self.submitted = Some(self.password.clone());
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Cancel").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.submitted = None;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
    }
}

fn prompt_password_egui(title: &str, message: &str) -> Option<String> {
    let result = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let result_clone = std::sync::Arc::clone(&result);
    let msg = message.to_string();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([360.0, 130.0])
            .with_resizable(false),
        ..Default::default()
    };

    struct Wrapper {
        inner: PasswordPromptApp,
        out: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    }
    impl eframe::App for Wrapper {
        fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
            self.inner.update(ctx, frame);
            if self.inner.submitted.is_some() {
                if let Ok(mut guard) = self.out.lock() {
                    *guard = self.inner.submitted.clone();
                }
            }
        }
    }

    let _ = eframe::run_native(
        title,
        options,
        Box::new(move |_cc| {
            Ok(Box::new(Wrapper {
                inner: PasswordPromptApp {
                    message: msg,
                    password: String::new(),
                    submitted: None,
                    focused: false,
                },
                out: result_clone,
            }))
        }),
    );

    result.lock().ok().and_then(|g| g.clone())
}

struct ErrorDialogApp {
    message: String,
}

impl eframe::App for ErrorDialogApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(&self.message);
                ui.add_space(12.0);
                if ui.button("OK").clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

fn show_error_egui(title: &str, message: &str) {
    let msg = message.to_string();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([360.0, 110.0])
            .with_resizable(false),
        ..Default::default()
    };
    let _ = eframe::run_native(
        title,
        options,
        Box::new(move |_cc| Ok(Box::new(ErrorDialogApp { message: msg }))),
    );
}
