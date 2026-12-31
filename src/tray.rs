use crate::desktop::which;
use ksni::blocking::TrayMethods;
use ksni::MenuItem;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Activate,
    Quit,
}

pub fn socket_path_for(slug: &str) -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let uid = unsafe { libc::getuid() };
            std::env::temp_dir().join(format!("webapp-manager-{uid}"))
        });
    base.join("webapp-manager").join(format!("{slug}.sock"))
}

pub fn try_activate_existing(slug: &str) -> bool {
    let sock_path = socket_path_for(slug);
    if !sock_path.exists() {
        return false;
    }
    let Ok(mut stream) = UnixStream::connect(&sock_path) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream.write_all(b"ACTIVATE\n").is_ok()
}

pub fn start_control_socket(
    slug: &str,
    tx: mpsc::Sender<TrayEvent>,
    stop: Arc<AtomicBool>,
) -> Option<(PathBuf, JoinHandle<()>)> {
    let sock_path = socket_path_for(slug);
    if let Some(parent) = sock_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).ok()?;
    let _ = listener.set_nonblocking(true);
    let path_clone = sock_path.clone();

    let handle = std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_ok() {
                        match line.trim() {
                            "ACTIVATE" => {
                                let _ = tx.send(TrayEvent::Activate);
                            }
                            "QUIT" => {
                                let _ = tx.send(TrayEvent::Quit);
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(_) => break,
            }
        }
        let _ = fs::remove_file(&path_clone);
    });

    Some((sock_path, handle))
}

pub fn rgba_to_argb32(rgba: &[u8]) -> Vec<u8> {
    let mut argb = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        argb.push(px[3]); // A
        argb.push(px[0]); // R
        argb.push(px[1]); // G
        argb.push(px[2]); // B
    }
    argb
}

pub fn load_tray_pixmap(icon_path: &str) -> Vec<ksni::Icon> {
    if icon_path.is_empty() || !std::path::Path::new(icon_path).is_file() {
        return Vec::new();
    }
    let Ok(img) = image::open(icon_path) else {
        return Vec::new();
    };
    let rgba = img
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    vec![ksni::Icon {
        width: 32,
        height: 32,
        data: rgba_to_argb32(rgba.as_raw()),
    }]
}

pub struct WebAppTray {
    slug: String,
    app_name: String,
    pixmap: Vec<ksni::Icon>,
    tx: mpsc::Sender<TrayEvent>,
}

impl ksni::Tray for WebAppTray {
    fn id(&self) -> String {
        self.slug.clone()
    }

    fn title(&self) -> String {
        self.app_name.clone()
    }

    fn icon_name(&self) -> String {
        if self.pixmap.is_empty() {
            "applications-internet".to_string()
        } else {
            String::new()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.pixmap.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayEvent::Activate);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let open_label = format!("Open {}", self.app_name);
        let quit_label = format!("Quit {}", self.app_name);
        vec![
            ksni::menu::StandardItem {
                label: open_label,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(TrayEvent::Activate);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            ksni::menu::StandardItem {
                label: quit_label,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(TrayEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn spawn_tray(
    slug: &str,
    app_name: &str,
    icon_path: &str,
    tx: mpsc::Sender<TrayEvent>,
) -> Option<ksni::blocking::Handle<WebAppTray>> {
    let tray = WebAppTray {
        slug: slug.to_string(),
        app_name: app_name.to_string(),
        pixmap: load_tray_pixmap(icon_path),
        tx,
    };
    tray.spawn().ok()
}

pub fn focus_existing_window(wm_class: &str) {
    if which("xdotool").is_some() {
        let exact_pattern = format!("^{wm_class}$");
        let _ = std::process::Command::new("xdotool")
            .args(["search", "--class", &exact_pattern, "windowactivate"])
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_argb_network_order() {
        let rgba = [0x11, 0x22, 0x33, 0xFF, 0xAA, 0xBB, 0xCC, 0x00];
        let argb = rgba_to_argb32(&rgba);
        assert_eq!(argb, vec![0xFF, 0x11, 0x22, 0x33, 0x00, 0xAA, 0xBB, 0xCC]);
    }

    #[test]
    fn socket_path_ends_with_slug_sock() {
        let p = socket_path_for("webapp-whatsapp");
        assert!(p.to_string_lossy().ends_with("webapp-manager/webapp-whatsapp.sock"));
    }
}
