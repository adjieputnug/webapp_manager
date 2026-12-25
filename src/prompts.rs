use crate::config::{apps_dir, get_default_idle_timeout, load_locks, verify_password};
use crate::desktop::{parse_webapp_desktop, which};
use eframe::egui::{self, Color32, CornerRadius, Margin, Shadow, Stroke, Vec2};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

const MAX_ATTEMPTS: usize = 3;

pub fn display_name_from_slug(slug: &str) -> String {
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

fn load_icon_rgba(path: &str, size: u32) -> Option<Vec<u8>> {
    if path.is_empty() || !Path::new(path).is_file() {
        return None;
    }
    let img = image::open(path).ok()?;
    let resized = img
        .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some(resized.into_raw())
}

fn paint_subtle_pattern(painter: &egui::Painter, rect: egui::Rect) {
    let line_col = Color32::from_rgba_unmultiplied(255, 255, 255, 7);
    let accent_col = Color32::from_rgba_unmultiplied(255, 255, 255, 5);
    let stroke = Stroke::new(1.0_f32, line_col);
    let cell = 84.0_f32;
    let cols = ((rect.width() / cell).ceil() as i32) + 1;
    let rows = ((rect.height() / cell).ceil() as i32) + 1;

    for row in 0..rows {
        for col in 0..cols {
            let x = rect.left() + col as f32 * cell + if row % 2 == 1 { cell * 0.5 } else { 0.0 };
            let y = rect.top() + row as f32 * cell;
            let c = egui::pos2(x, y);
            match (row + col) % 4 {
                0 => {
                    painter.circle_stroke(c, 12.0, stroke);
                    painter.circle_filled(c, 2.0, accent_col);
                }
                1 => {
                    let r = egui::Rect::from_center_size(c, Vec2::new(20.0, 14.0));
                    painter.rect_stroke(r, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
                }
                2 => {
                    painter.line_segment(
                        [egui::pos2(x - 10.0, y + 6.0), egui::pos2(x, y - 9.0)],
                        stroke,
                    );
                    painter.line_segment(
                        [egui::pos2(x, y - 9.0), egui::pos2(x + 10.0, y + 6.0)],
                        stroke,
                    );
                    painter.line_segment(
                        [egui::pos2(x - 10.0, y + 6.0), egui::pos2(x + 10.0, y + 6.0)],
                        stroke,
                    );
                }
                _ => {
                    painter.line_segment(
                        [egui::pos2(x - 8.0, y), egui::pos2(x + 8.0, y)],
                        stroke,
                    );
                    painter.line_segment(
                        [egui::pos2(x, y - 8.0), egui::pos2(x, y + 8.0)],
                        stroke,
                    );
                }
            }
        }
    }
}

fn paint_fallback_lock_badge(ui: &mut egui::Ui) {
    let size = Vec2::splat(68.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    p.circle_filled(center, 32.0, Color32::from_rgb(36, 195, 103));
    let white = Color32::WHITE;
    let body = egui::Rect::from_center_size(egui::pos2(center.x, center.y + 6.0), Vec2::new(28.0, 22.0));
    p.rect_filled(body, CornerRadius::same(4), white);
    p.circle_stroke(
        egui::pos2(center.x, center.y - 6.0),
        8.5,
        Stroke::new(4.0_f32, white),
    );
    p.rect_filled(
        egui::Rect::from_center_size(egui::pos2(center.x, center.y - 2.0), Vec2::new(22.0, 8.0)),
        CornerRadius::ZERO,
        Color32::from_rgb(36, 195, 103),
    );
    p.rect_filled(body, CornerRadius::same(4), white);
    p.circle_filled(
        egui::pos2(center.x, center.y + 6.0),
        3.0,
        Color32::from_rgb(36, 195, 103),
    );
}

struct LockScreenApp {
    slug: String,
    app_name: String,
    idle_locked: bool,
    icon_rgba: Option<(u32, Vec<u8>)>,
    icon_tex: Option<egui::TextureHandle>,
    password: String,
    attempts: usize,
    error_msg: Option<String>,
    locked_out: bool,
    focused: bool,
    visuals_set: bool,
    unlocked_out: Arc<Mutex<bool>>,
}

impl LockScreenApp {
    fn try_unlock(&mut self, ctx: &egui::Context) {
        if self.locked_out {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let locks = load_locks();
        let Some(entry) = locks.get(&self.slug) else {
            if let Ok(mut g) = self.unlocked_out.lock() {
                *g = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };

        if verify_password(&self.password, entry) {
            if let Ok(mut g) = self.unlocked_out.lock() {
                *g = true;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        self.attempts += 1;
        self.password.clear();
        self.focused = false;
        if self.attempts >= MAX_ATTEMPTS {
            self.locked_out = true;
            self.error_msg = Some("Too many incorrect password attempts.".to_string());
        } else {
            let remaining = MAX_ATTEMPTS - self.attempts;
            self.error_msg = Some(format!("Incorrect password. {remaining} attempt(s) left."));
        }
    }
}

impl eframe::App for LockScreenApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.visuals_set {
            ctx.set_visuals(egui::Visuals::dark());
            self.visuals_set = true;
        }

        if self.icon_tex.is_none() {
            if let Some((sz, rgba)) = self.icon_rgba.take() {
                let color_img =
                    egui::ColorImage::from_rgba_unmultiplied([sz as usize, sz as usize], &rgba);
                self.icon_tex = Some(ctx.load_texture(
                    "webapp_lock_icon",
                    color_img,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let bg = Color32::from_rgb(27, 29, 31);
        let card_bg = Color32::from_rgb(34, 36, 38);
        let card_border = Color32::from_rgb(56, 60, 66);
        let input_bg = Color32::from_rgb(22, 24, 26);
        let green = Color32::from_rgb(36, 195, 103);
        let green_hover = Color32::from_rgb(46, 210, 116);
        let red = Color32::from_rgb(229, 83, 83);
        let muted = Color32::from_rgb(140, 146, 154);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(bg))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                paint_subtle_pattern(ui.painter(), rect);
            });

        egui::Area::new(egui::Id::new("whatsie_lock_card"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    egui::Frame::new()
                        .fill(card_bg)
                        .stroke(Stroke::new(1.0_f32, card_border))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(32))
                        .shadow(Shadow {
                            offset: [0, 10],
                            blur: 28,
                            spread: 0,
                            color: Color32::from_black_alpha(120),
                        })
                        .show(ui, |ui| {
                            ui.set_width(320.0);
                            ui.vertical_centered(|ui| {
                                if let Some(tex) = &self.icon_tex {
                                    ui.image((tex.id(), Vec2::splat(68.0)));
                                } else {
                                    paint_fallback_lock_badge(ui);
                                }

                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new(format!("{} is locked", self.app_name))
                                        .size(21.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );

                                if self.idle_locked {
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new("Locked due to inactivity")
                                            .size(12.5)
                                            .color(muted),
                                    );
                                }

                                ui.add_space(20.0);

                                let border_col = if self.error_msg.is_some() {
                                    red
                                } else {
                                    green
                                };

                                let mut enter_pressed = false;
                                egui::Frame::new()
                                    .fill(input_bg)
                                    .stroke(Stroke::new(1.5_f32, border_col))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 9))
                                    .show(ui, |ui| {
                                        let resp = ui.add_enabled(
                                            !self.locked_out,
                                            egui::TextEdit::singleline(&mut self.password)
                                                .password(true)
                                                .frame(false)
                                                .hint_text(
                                                    egui::RichText::new("Enter password")
                                                        .color(Color32::from_rgb(100, 106, 114)),
                                                )
                                                .horizontal_align(egui::Align::Center)
                                                .desired_width(292.0),
                                        );
                                        if !self.focused && !self.locked_out {
                                            resp.request_focus();
                                            self.focused = true;
                                        }
                                        enter_pressed = (resp.lost_focus() || resp.has_focus())
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    });

                                ui.add_space(12.0);

                                let btn_label = if self.locked_out { "Close" } else { "Unlock" };
                                let btn_fill = if self.locked_out {
                                    Color32::from_rgb(90, 95, 102)
                                } else {
                                    green
                                };
                                let btn = egui::Button::new(
                                    egui::RichText::new(btn_label)
                                        .size(15.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(btn_fill)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(320.0, 42.0));

                                let btn_resp = ui.add(btn);
                                if btn_resp.hovered() && !self.locked_out {
                                    ui.painter().rect_filled(
                                        btn_resp.rect,
                                        CornerRadius::same(8),
                                        Color32::from_rgba_unmultiplied(
                                            green_hover.r(),
                                            green_hover.g(),
                                            green_hover.b(),
                                            40,
                                        ),
                                    );
                                }

                                if btn_resp.clicked()
                                    || enter_pressed
                                    || (self.locked_out
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                {
                                    self.try_unlock(ctx);
                                }

                                if let Some(err) = &self.error_msg {
                                    ui.add_space(12.0);
                                    ui.label(
                                        egui::RichText::new(err)
                                            .size(12.5)
                                            .color(Color32::from_rgb(242, 109, 109)),
                                    );
                                }
                            });
                        });

                    ui.add_space(18.0);
                    ui.label(
                        egui::RichText::new("Protected by WebApp Manager")
                            .size(12.0)
                            .color(Color32::from_rgb(122, 128, 136)),
                    );
                });
            });
    }
}

pub fn run_lock_screen(slug: &str, idle_locked: bool) -> bool {
    let locks = load_locks();
    if !locks.contains_key(slug) {
        return true;
    }

    let desktop_path = apps_dir().join(format!("{slug}.desktop"));
    let default_idle = get_default_idle_timeout();
    let (app_name, icon_path) = parse_webapp_desktop(&desktop_path, &locks, default_idle)
        .map(|app| (app.name, app.icon))
        .unwrap_or_else(|| (display_name_from_slug(slug), String::new()));

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id(slug)
        .with_inner_size([1024.0, 680.0])
        .with_min_inner_size([480.0, 420.0])
        .with_resizable(true);

    if let Some(rgba64) = load_icon_rgba(&icon_path, 64) {
        viewport = viewport.with_icon(Arc::new(egui::IconData {
            rgba: rgba64,
            width: 64,
            height: 64,
        }));
    }

    let icon_rgba = load_icon_rgba(&icon_path, 128).map(|rgba| (128, rgba));
    let unlocked = Arc::new(Mutex::new(false));
    let unlocked_clone = Arc::clone(&unlocked);
    let slug_owned = slug.to_string();
    let title = app_name.clone();

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let _ = eframe::run_native(
        &title,
        options,
        Box::new(move |_cc| {
            Ok(Box::new(LockScreenApp {
                slug: slug_owned,
                app_name,
                idle_locked,
                icon_rgba,
                icon_tex: None,
                password: String::new(),
                attempts: 0,
                error_msg: None,
                locked_out: false,
                focused: false,
                visuals_set: false,
                unlocked_out: unlocked_clone,
            }))
        }),
    );

    unlocked.lock().map(|g| *g).unwrap_or(false)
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
                    || ui.input(|i| {
                        i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)
                    })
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
