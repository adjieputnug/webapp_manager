use eframe::egui;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use webapp_manager::config::{
    get_default_idle_timeout, load_config, load_locks, save_config, save_locks, verify_password,
    MAX_IDLE_TIMEOUT_MINUTES,
};
use webapp_manager::desktop::{
    delete_webapp, detect_mobile_web, discover_browsers, is_likely_mobile_url, is_whatsapp_url,
    launch_webapp, load_webapps, normalize_url, save_webapp, set_webapp_mobile_mode,
    set_webapp_privacy_blur, set_webapp_tray, BrowserOption, WebApp,
};
use webapp_manager::prompts::browse_icon_file;

const APP_ICON_PNG: &[u8] = include_bytes!("../../desktop/webapp-manager.png");

struct FormState {
    editing_idx: Option<usize>,
    name: String,
    url: String,
    browser_idx: usize,
    icon_input: String,
    use_x11: bool,
    mute_audio: bool,
    privacy_blur: bool,
    use_tray: bool,
    mobile_mode: bool,
    mobile_user_touched: bool,
    want_lock: bool,
    was_locked: bool,
    current_pwd: String,
    pwd: String,
    confirm: String,
    idle_minutes: u32,
    error: Option<String>,
}

struct DeleteState {
    idx: usize,
    remove_data: bool,
}

struct IdleSettingsState {
    default_minutes: u32,
    apply_to_all: bool,
}

struct WebAppManagerApp {
    browsers: Vec<BrowserOption>,
    webapps: Vec<WebApp>,
    selected: Option<usize>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    form: Option<FormState>,
    delete_dialog: Option<DeleteState>,
    idle_dialog: Option<IdleSettingsState>,
    about_open: bool,
    app_logo_tex: Option<egui::TextureHandle>,
    status_error: Option<String>,
}

impl WebAppManagerApp {
    fn new() -> Self {
        let browsers = discover_browsers();
        let webapps = load_webapps();
        Self {
            browsers,
            webapps,
            selected: None,
            textures: HashMap::new(),
            form: None,
            delete_dialog: None,
            idle_dialog: None,
            about_open: false,
            app_logo_tex: None,
            status_error: None,
        }
    }

    fn ensure_app_logo(&mut self, ctx: &egui::Context) -> Option<&egui::TextureHandle> {
        if self.app_logo_tex.is_none() {
            if let Ok(img) = image::load_from_memory(APP_ICON_PNG) {
                let rgba = img
                    .resize_exact(64, 64, image::imageops::FilterType::Lanczos3)
                    .to_rgba8();
                let color_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], rgba.as_raw());
                self.app_logo_tex = Some(ctx.load_texture(
                    "webapp_manager_logo",
                    color_img,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        self.app_logo_tex.as_ref()
    }

    fn reload(&mut self) {
        self.webapps = load_webapps();
        if let Some(idx) = self.selected {
            if idx >= self.webapps.len() {
                self.selected = None;
            }
        }
        self.textures.clear();
    }

    fn icon_texture(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if path.is_empty() {
            return None;
        }
        if let Some(cached) = self.textures.get(path) {
            return cached.clone();
        }
        let loaded = if Path::new(path).is_file() {
            image::open(path).ok().map(|img| {
                let resized = img
                    .resize_exact(28, 28, image::imageops::FilterType::Lanczos3)
                    .to_rgba8();
                let color_img = egui::ColorImage::from_rgba_unmultiplied(
                    [28, 28],
                    resized.as_raw(),
                );
                ctx.load_texture(format!("icon:{path}"), color_img, egui::TextureOptions::LINEAR)
            })
        } else {
            None
        };
        self.textures.insert(path.to_string(), loaded.clone());
        loaded
    }

    fn open_add_dialog(&mut self) {
        let has_display = std::env::var_os("DISPLAY")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        self.form = Some(FormState {
            editing_idx: None,
            name: String::new(),
            url: String::new(),
            browser_idx: 0,
            icon_input: String::new(),
            use_x11: has_display,
            mute_audio: false,
            privacy_blur: false,
            use_tray: true,
            mobile_mode: false,
            mobile_user_touched: false,
            want_lock: false,
            was_locked: false,
            current_pwd: String::new(),
            pwd: String::new(),
            confirm: String::new(),
            idle_minutes: get_default_idle_timeout(),
            error: None,
        });
    }

    fn open_edit_dialog(&mut self, idx: usize) {
        let Some(app) = self.webapps.get(idx) else {
            return;
        };
        let browser_idx = self
            .browsers
            .iter()
            .position(|b| b.kind == app.browser_kind && b.target == app.browser_target)
            .unwrap_or(0);
        self.form = Some(FormState {
            editing_idx: Some(idx),
            name: app.name.clone(),
            url: app.url.clone(),
            browser_idx,
            icon_input: app.icon.clone(),
            use_x11: app.use_x11,
            mute_audio: app.mute_audio,
            privacy_blur: app.privacy_blur,
            use_tray: app.use_tray,
            mobile_mode: app.mobile_mode,
            mobile_user_touched: true,
            want_lock: app.locked,
            was_locked: app.locked,
            current_pwd: String::new(),
            pwd: String::new(),
            confirm: String::new(),
            idle_minutes: app.idle_timeout_minutes,
            error: None,
        });
    }

    fn render_form_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let mut keep_open = true;
        let title = if form.editing_idx.is_some() {
            "Edit WebApp"
        } else {
            "Add WebApp"
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(480.0)
            .show(ctx, |ui| {
                egui::Grid::new("webapp_form_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("App Name:");
                        ui.add(
                            egui::TextEdit::singleline(&mut form.name)
                                .hint_text("e.g. Gemini, Notion, WhatsApp")
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label("URL:");
                        let url_resp = ui.add(
                            egui::TextEdit::singleline(&mut form.url)
                                .hint_text("https://gemini.google.com")
                                .desired_width(320.0),
                        );
                        if url_resp.changed() && form.editing_idx.is_none() && !form.mobile_user_touched {
                            form.mobile_mode = is_likely_mobile_url(&form.url);
                        }
                        ui.end_row();

                        ui.label("Browser:");
                        let selected_label = self
                            .browsers
                            .get(form.browser_idx)
                            .map(|b| b.label.as_str())
                            .unwrap_or("Select Browser");
                        egui::ComboBox::from_id_salt("browser_combo")
                            .width(320.0)
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                for (i, b) in self.browsers.iter().enumerate() {
                                    ui.selectable_value(&mut form.browser_idx, i, &b.label);
                                }
                            });
                        ui.end_row();

                        ui.label("Custom Icon:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut form.icon_input)
                                    .hint_text("Leave blank to auto-download website icon")
                                    .desired_width(245.0),
                            );
                            if ui.button("Browse...").clicked() {
                                if let Some(path) = browse_icon_file() {
                                    form.icon_input = path;
                                }
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.checkbox(
                    &mut form.use_x11,
                    "Use X11/XWayland mode for stable taskbar icons (recommended)",
                );
                ui.checkbox(
                    &mut form.mute_audio,
                    "Mute audio (turn off notification & media sounds)",
                );
                ui.checkbox(
                    &mut form.use_tray,
                    "Keep in System Tray when closed (X)",
                );
                if ui
                    .checkbox(
                        &mut form.mobile_mode,
                        "Mobile Web Mode (portrait 430×800 window & mobile User-Agent)",
                    )
                    .changed()
                {
                    form.mobile_user_touched = true;
                }
                if is_whatsapp_url(&form.url) {
                    ui.checkbox(
                        &mut form.privacy_blur,
                        "Auto-blur text content (hover to reveal, Alt+B to toggle)",
                    );
                }
                ui.checkbox(&mut form.want_lock, "Require Password Lock on launch");
                ui.add_space(4.0);

                egui::Grid::new("webapp_lock_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        if form.was_locked {
                            ui.label("Current Password:");
                            ui.add(
                                egui::TextEdit::singleline(&mut form.current_pwd)
                                    .password(true)
                                    .hint_text("Required to change or disable lock")
                                    .desired_width(300.0),
                            );
                            ui.end_row();
                        }

                        let pwd_hint = if form.was_locked {
                            "Leave blank to keep existing password"
                        } else {
                            "Enter password"
                        };

                        ui.add_enabled_ui(form.want_lock, |ui| {
                            ui.label("Password:");
                        });
                        ui.add_enabled(
                            form.want_lock,
                            egui::TextEdit::singleline(&mut form.pwd)
                                .password(true)
                                .hint_text(pwd_hint)
                                .desired_width(300.0),
                        );
                        ui.end_row();

                        ui.add_enabled_ui(form.want_lock, |ui| {
                            ui.label("Confirm:");
                        });
                        ui.add_enabled(
                            form.want_lock,
                            egui::TextEdit::singleline(&mut form.confirm)
                                .password(true)
                                .hint_text(pwd_hint)
                                .desired_width(300.0),
                        );
                        ui.end_row();

                        ui.add_enabled_ui(form.want_lock, |ui| {
                            ui.label("Idle Auto-Lock:");
                        });
                        ui.add_enabled_ui(form.want_lock, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut form.idle_minutes)
                                        .range(0..=MAX_IDLE_TIMEOUT_MINUTES)
                                        .speed(0.2),
                                );
                                ui.label("minutes (0 = Off)");
                            });
                        });
                        ui.end_row();
                    });

                if let Some(err) = &form.error {
                    ui.add_space(6.0);
                    ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        let name = form.name.trim().to_string();
                        let url = normalize_url(&form.url);
                        if name.is_empty() || url.is_empty() {
                            form.error = Some("App Name and URL cannot be empty.".to_string());
                        } else {
                            let existing = form.editing_idx.and_then(|i| self.webapps.get(i));
                            let mut ok = true;
                            if form.was_locked && (!form.want_lock || !form.pwd.is_empty()) {
                                if let Some(ex) = existing {
                                    if let Some(lock_entry) = load_locks().get(&ex.wm_class) {
                                        if !verify_password(&form.current_pwd, lock_entry) {
                                            form.error =
                                                Some("Current password is incorrect.".to_string());
                                            ok = false;
                                        }
                                    }
                                }
                            }
                            if ok && form.want_lock {
                                if form.pwd != form.confirm {
                                    form.error = Some("Passwords do not match.".to_string());
                                    ok = false;
                                } else if form.pwd.is_empty() && !form.was_locked {
                                    form.error = Some(
                                        "Please enter a password to enable Password Lock."
                                            .to_string(),
                                    );
                                    ok = false;
                                }
                            }
                            if ok {
                                let browser = &self.browsers[form.browser_idx];
                                let new_pwd = if form.pwd.is_empty() {
                                    None
                                } else {
                                    Some(form.pwd.as_str())
                                };
                                let enable_blur = is_whatsapp_url(&url) && form.privacy_blur;
                                let mobile_mode = if form.editing_idx.is_none()
                                    && !form.mobile_user_touched
                                    && !form.mobile_mode
                                {
                                    detect_mobile_web(&url)
                                } else {
                                    form.mobile_mode
                                };
                                match save_webapp(
                                    &name,
                                    &url,
                                    browser,
                                    &form.icon_input,
                                    existing,
                                    form.use_x11,
                                    form.mute_audio,
                                    enable_blur,
                                    form.use_tray,
                                    mobile_mode,
                                    form.want_lock,
                                    new_pwd,
                                    form.idle_minutes,
                                ) {
                                    Ok(()) => {
                                        self.reload();
                                        keep_open = false;
                                    }
                                    Err(e) => {
                                        form.error = Some(format!("Failed to save: {e}"));
                                    }
                                }
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if keep_open {
            self.form = Some(form);
        }
    }

    fn render_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut del) = self.delete_dialog.take() else {
            return;
        };
        let Some(item) = self.webapps.get(del.idx).cloned() else {
            return;
        };
        let mut keep_open = true;

        egui::Window::new("Delete WebApp")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Delete WebApp '{}'?", item.name));
                ui.add_space(6.0);
                ui.checkbox(&mut del.remove_data, "Also delete isolated login/profile data");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Yes, Delete").clicked() {
                        delete_webapp(&item, del.remove_data);
                        self.selected = None;
                        self.reload();
                        keep_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if keep_open {
            self.delete_dialog = Some(del);
        }
    }

    fn render_idle_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.idle_dialog.take() else {
            return;
        };
        let mut keep_open = true;

        egui::Window::new("Idle Lockout Settings")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(380.0)
            .show(ctx, |ui| {
                ui.label("Automatically lock password-protected WebApps after inactivity:");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Default Idle Timeout:");
                    ui.add(
                        egui::DragValue::new(&mut dlg.default_minutes)
                            .range(0..=MAX_IDLE_TIMEOUT_MINUTES)
                            .speed(0.2),
                    );
                    ui.label("minutes (0 = Off)");
                });
                ui.add_space(6.0);
                ui.checkbox(
                    &mut dlg.apply_to_all,
                    "Apply this timeout to all currently locked WebApps",
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        let mut cfg = load_config();
                        cfg.default_idle_timeout_minutes = dlg.default_minutes;
                        if let Err(e) = save_config(&cfg) {
                            self.status_error = Some(format!("Failed to save config: {e}"));
                        } else if dlg.apply_to_all {
                            let mut locks = load_locks();
                            for entry in locks.values_mut() {
                                entry.idle_timeout_minutes = Some(dlg.default_minutes);
                            }
                            if let Err(e) = save_locks(&locks) {
                                self.status_error = Some(format!("Failed to update locks: {e}"));
                            }
                        }
                        self.reload();
                        keep_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if keep_open {
            self.idle_dialog = Some(dlg);
        }
    }

    fn render_about_dialog(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut keep_open = true;
        let logo = self.ensure_app_logo(ctx).cloned();

        egui::Window::new("About WebApp Manager")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(430.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(tex) = &logo {
                        ui.image((tex.id(), egui::vec2(64.0, 64.0)));
                        ui.add_space(8.0);
                    }
                    ui.heading("WebApp Manager");
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(4.0);
                    ui.label(
                        "Lightweight Rust desktop manager for isolated Chromium Web Apps on Linux.",
                    );
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                egui::Grid::new("about_info_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.strong("Author:");
                        ui.label("adjieputnug");
                        ui.end_row();

                        ui.strong("License:");
                        ui.label("MIT License");
                        ui.end_row();

                        ui.strong("GitHub:");
                        ui.hyperlink_to(
                            "github.com/adjieputnug/webapp_manager",
                            "https://github.com/adjieputnug/webapp_manager",
                        );
                        ui.end_row();

                        ui.strong("References:");
                        ui.vertical(|ui| {
                            ui.hyperlink_to(
                                "Linux Mint WebApp Manager",
                                "https://github.com/linuxmint/webapp-manager",
                            );
                            ui.hyperlink_to(
                                "Whatsie (Lock Screen UI inspiration)",
                                "https://github.com/ktechpit/whatsie",
                            );
                        });
                        ui.end_row();

                        ui.strong("Built with:");
                        ui.label("Rust, eframe/egui, ksni/zbus, pbkdf2, image, ureq");
                        ui.end_row();
                    });

                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if ui.button("Close").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        keep_open = false;
                    }
                });
            });

        self.about_open = keep_open;
    }
}

impl eframe::App for WebAppManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let modal_open = self.form.is_some()
            || self.delete_dialog.is_some()
            || self.idle_dialog.is_some()
            || self.about_open;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(!modal_open, |ui| {
                ui.label(
                    "Manage isolated Chromium Web Apps with stable taskbar/dock icons across Linux desktops.",
                );
                ui.add_space(8.0);

                let table_height = (ui.available_height() - 44.0).max(160.0);
                let mut double_clicked_idx: Option<usize> = None;
                let mut blur_toggle: Option<(usize, bool)> = None;
                let mut tray_toggle: Option<(usize, bool)> = None;
                let mut mobile_toggle: Option<(usize, bool)> = None;

                egui::Frame::group(ui.style()).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(table_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("webapps_table")
                                .striped(true)
                                .num_columns(9)
                                .spacing([14.0, 6.0])
                                .min_col_width(28.0)
                                .show(ui, |ui| {
                                    ui.strong("");
                                    ui.strong("Name");
                                    ui.strong("URL");
                                    ui.strong("Browser");
                                    ui.strong("Audio");
                                    ui.strong("Tray");
                                    ui.strong("Mobile");
                                    ui.strong("Blur");
                                    ui.strong("Lock");
                                    ui.end_row();

                                    let snapshot: Vec<(usize, String, String, String, String, bool, bool, bool, bool, bool, u32)> = self
                                        .webapps
                                        .iter()
                                        .enumerate()
                                        .map(|(i, a)| {
                                            (
                                                i,
                                                a.icon.clone(),
                                                a.name.clone(),
                                                a.url.clone(),
                                                a.browser_target.clone(),
                                                a.mute_audio,
                                                a.use_tray,
                                                a.mobile_mode,
                                                a.privacy_blur,
                                                a.locked,
                                                a.idle_timeout_minutes,
                                            )
                                        })
                                        .collect();

                                    for (idx, icon_path, name, url, browser, muted, tray_on, mobile_on, blur_on, locked, mins) in snapshot {
                                        if let Some(tex) = self.icon_texture(ctx, &icon_path) {
                                            ui.image((tex.id(), egui::vec2(24.0, 24.0)));
                                        } else {
                                            ui.label("🌐");
                                        }

                                        let is_sel = self.selected == Some(idx);
                                        let resp = ui.selectable_label(is_sel, &name);
                                        if resp.clicked() {
                                            self.selected = Some(idx);
                                        }
                                        if resp.double_clicked() {
                                            double_clicked_idx = Some(idx);
                                        }

                                        if ui.selectable_label(is_sel, &url).clicked() {
                                            self.selected = Some(idx);
                                        }
                                        ui.label(&browser);
                                        ui.label(if muted { "Muted" } else { "On" });

                                        let mut tray_checked = tray_on;
                                        let tray_lbl = if tray_checked { "On" } else { "Off" };
                                        if ui.checkbox(&mut tray_checked, tray_lbl).changed() {
                                            tray_toggle = Some((idx, tray_checked));
                                        }

                                        let mut mobile_checked = mobile_on;
                                        let mobile_lbl = if mobile_checked { "On" } else { "Off" };
                                        if ui.checkbox(&mut mobile_checked, mobile_lbl).changed() {
                                            mobile_toggle = Some((idx, mobile_checked));
                                        }

                                        if is_whatsapp_url(&url) {
                                            let mut checked = blur_on;
                                            let lbl = if checked { "On" } else { "Off" };
                                            if ui.checkbox(&mut checked, lbl).changed() {
                                                blur_toggle = Some((idx, checked));
                                            }
                                        } else {
                                            ui.label("—");
                                        }

                                        let lock_lbl = if locked {
                                            if mins > 0 {
                                                format!("Locked ({mins}m)")
                                            } else {
                                                "Locked".to_string()
                                            }
                                        } else {
                                            "—".to_string()
                                        };
                                        ui.label(lock_lbl);
                                        ui.end_row();
                                    }
                                });
                        });
                });

                if let Some((idx, new_mobile)) = mobile_toggle {
                    if let Some(app) = self.webapps.get(idx).cloned() {
                        match set_webapp_mobile_mode(&app, new_mobile) {
                            Ok(()) => self.reload(),
                            Err(e) => {
                                self.status_error = Some(format!("Failed to update mobile mode: {e}"));
                            }
                        }
                    }
                }

                if let Some((idx, new_tray)) = tray_toggle {
                    if let Some(app) = self.webapps.get(idx).cloned() {
                        match set_webapp_tray(&app, new_tray) {
                            Ok(()) => self.reload(),
                            Err(e) => {
                                self.status_error = Some(format!("Failed to update tray: {e}"));
                            }
                        }
                    }
                }

                if let Some((idx, new_blur)) = blur_toggle {
                    if let Some(app) = self.webapps.get(idx).cloned() {
                        match set_webapp_privacy_blur(&app, new_blur) {
                            Ok(()) => self.reload(),
                            Err(e) => {
                                self.status_error = Some(format!("Failed to update blur: {e}"));
                            }
                        }
                    }
                }

                if let Some(idx) = double_clicked_idx {
                    if let Some(app) = self.webapps.get(idx) {
                        launch_webapp(app);
                    }
                }

                if let Some(err) = &self.status_error {
                    ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Add WebApp").clicked() {
                        self.open_add_dialog();
                    }

                    let has_sel = self.selected.is_some_and(|i| i < self.webapps.len());
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Launch"))
                        .clicked()
                    {
                        if let Some(app) = self.selected.and_then(|i| self.webapps.get(i)) {
                            launch_webapp(app);
                        }
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Edit"))
                        .clicked()
                    {
                        if let Some(idx) = self.selected {
                            self.open_edit_dialog(idx);
                        }
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Delete"))
                        .clicked()
                    {
                        if let Some(idx) = self.selected {
                            self.delete_dialog = Some(DeleteState {
                                idx,
                                remove_data: false,
                            });
                        }
                    }
                    if ui.button("Idle Lockout...").clicked() {
                        self.idle_dialog = Some(IdleSettingsState {
                            default_minutes: get_default_idle_timeout(),
                            apply_to_all: false,
                        });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Refresh").clicked() {
                            self.reload();
                        }
                        if ui.button("About").clicked() {
                            self.about_open = true;
                        }
                    });
                });
            });
        });

        self.render_form_dialog(ctx);
        self.render_delete_dialog(ctx);
        self.render_idle_dialog(ctx);
        self.render_about_dialog(ctx);
    }
}

fn load_embedded_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?;
    let rgba = img
        .resize_exact(64, 64, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width: 64,
        height: 64,
    })
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("webapp-manager")
        .with_inner_size([940.0, 460.0]);
    if let Some(icon) = load_embedded_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "WebApp Manager",
        options,
        Box::new(|_cc| Ok(Box::new(WebAppManagerApp::new()))),
    )
}
