use crate::config::icons_dir;
use crate::desktop::which;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use image::{ImageFormat, Rgba, RgbaImage};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const FALLBACK_FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
];

pub fn find_fallback_font() -> Option<PathBuf> {
    if which("fc-match").is_some() {
        if let Ok(out) = Command::new("fc-match")
            .args(["-f", "%{file}", "sans:bold"])
            .output()
        {
            if out.status.success() {
                let candidate = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !candidate.is_empty() && Path::new(&candidate).is_file() {
                    return Some(PathBuf::from(candidate));
                }
            }
        }
    }

    for path in FALLBACK_FONT_PATHS {
        if Path::new(path).is_file() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

fn draw_rounded_badge(img: &mut RgbaImage, bg: Rgba<u8>) {
    let size = img.width() as i32;
    let margin = 4_i32;
    let radius = 24.0_f32;
    let min = margin as f32 + radius;
    let max = (size - 1 - margin) as f32 - radius;

    for y in margin..(size - margin) {
        for x in margin..(size - margin) {
            let fx = x as f32;
            let fy = y as f32;
            let cx = fx.clamp(min, max);
            let cy = fy.clamp(min, max);
            let dx = fx - cx;
            let dy = fy - cy;
            if dx * dx + dy * dy <= radius * radius {
                img.put_pixel(x as u32, y as u32, bg);
            }
        }
    }
}

fn blend_pixel(img: &mut RgbaImage, x: u32, y: u32, fg: Rgba<u8>, alpha: f32) {
    if x >= img.width() || y >= img.height() || alpha <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let dst = img.get_pixel(x, y);
    let blend = |c_fg: u8, c_dst: u8| -> u8 {
        ((c_fg as f32) * a + (c_dst as f32) * (1.0 - a)).round() as u8
    };
    img.put_pixel(
        x,
        y,
        Rgba([
            blend(fg[0], dst[0]),
            blend(fg[1], dst[1]),
            blend(fg[2], dst[2]),
            255,
        ]),
    );
}

fn draw_letter_with_font(img: &mut RgbaImage, letter: char, font_path: &Path) -> bool {
    let Ok(bytes) = fs::read(font_path) else {
        return false;
    };
    let Ok(font) = FontVec::try_from_vec(bytes) else {
        return false;
    };
    let scale = PxScale::from(76.0);
    let scaled = font.as_scaled(scale);
    let glyph = scaled.glyph_id(letter).with_scale(scale);
    let Some(outlined) = font.outline_glyph(glyph) else {
        return false;
    };
    let bounds = outlined.px_bounds();
    let gw = bounds.width();
    let gh = bounds.height();
    let offset_x = ((img.width() as f32 - gw) / 2.0) - bounds.min.x;
    let offset_y = ((img.height() as f32 - gh) / 2.0) - bounds.min.y;

    outlined.draw(|gx, gy, coverage| {
        let px = (gx as f32 + bounds.min.x + offset_x).round() as i32;
        let py = (gy as f32 + bounds.min.y + offset_y).round() as i32;
        if px >= 0 && py >= 0 {
            blend_pixel(img, px as u32, py as u32, Rgba([255, 255, 255, 255]), coverage);
        }
    });
    true
}

fn draw_fallback_block_w(img: &mut RgbaImage) {
    // Simple crisp centered block glyph when no system TTF font is found
    let pattern = [
        0b10001_u8,
        0b10001,
        0b10001,
        0b10101,
        0b10101,
        0b11011,
        0b10001,
    ];
    let cell = 10_u32;
    let start_x = (img.width() - 5 * cell) / 2;
    let start_y = (img.height() - 7 * cell) / 2;
    for (row, bits) in pattern.iter().enumerate() {
        for col in 0..5 {
            if (bits >> (4 - col)) & 1 == 1 {
                for dy in 0..cell {
                    for dx in 0..cell {
                        img.put_pixel(
                            start_x + col as u32 * cell + dx,
                            start_y + row as u32 * cell + dy,
                            Rgba([255, 255, 255, 255]),
                        );
                    }
                }
            }
        }
    }
}

pub fn generate_fallback_icon(name: &str, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut img = RgbaImage::from_pixel(128, 128, Rgba([0, 0, 0, 0]));
    draw_rounded_badge(&mut img, Rgba([0x2e, 0x86, 0xde, 0xff]));

    let letter = name
        .trim()
        .chars()
        .next()
        .unwrap_or('W')
        .to_ascii_uppercase();

    let drawn = find_fallback_font()
        .map(|fp| draw_letter_with_font(&mut img, letter, &fp))
        .unwrap_or(false);
    if !drawn {
        draw_fallback_block_w(&mut img);
    }

    img.save_with_format(dest, ImageFormat::Png)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
}

fn extract_host(url: &str) -> String {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(trimmed)
        .split(':')
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

fn root_domain(host: &str) -> Option<String> {
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 3 {
        let root = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        if root != host {
            return Some(root);
        }
    }
    None
}

fn favicon_candidate_urls(host: &str) -> Vec<String> {
    let mut urls = vec![
        format!(
            "https://t2.gstatic.com/faviconV2?client=SOCIAL&type=FAVICON&fallback_opts=TYPE,SIZE,URL&url=https://{host}&size=128"
        ),
    ];
    if let Some(root) = root_domain(host) {
        urls.push(format!(
            "https://t2.gstatic.com/faviconV2?client=SOCIAL&type=FAVICON&fallback_opts=TYPE,SIZE,URL&url=https://{root}&size=128"
        ));
    }
    urls.push(format!("https://www.google.com/s2/favicons?domain={host}&sz=128"));
    urls.push(format!("https://icons.duckduckgo.com/ip3/{host}.ico"));
    urls.push(format!("https://{host}/favicon.ico"));
    urls
}

pub fn fetch_favicon(url: &str, name: &str, slug: &str) -> PathBuf {
    let dir = icons_dir();
    let _ = fs::create_dir_all(&dir);
    let dest = dir.join(format!("webapp-{slug}.png"));
    let host = extract_host(url);

    for favicon_url in favicon_candidate_urls(&host) {
        let Ok(resp) = ureq::get(&favicon_url)
            .timeout(Duration::from_secs(8))
            .set("User-Agent", "Mozilla/5.0")
            .call()
        else {
            continue;
        };
        let mut data = Vec::new();
        if resp
            .into_reader()
            .take(2 * 1024 * 1024)
            .read_to_end(&mut data)
            .is_err()
            || data.len() <= 100
        {
            continue;
        }
        if let Ok(img) = image::load_from_memory(&data) {
            if img.width() >= 16
                && img.height() >= 16
                && img.save_with_format(&dest, ImageFormat::Png).is_ok()
            {
                return dest;
            }
        }
    }

    let _ = generate_fallback_icon(name, &dest);
    dest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_root_domain_parsing() {
        assert_eq!(extract_host("https://web.whatsapp.com/"), "web.whatsapp.com");
        assert_eq!(extract_host("http://localhost:8080/app"), "localhost");
        assert_eq!(root_domain("web.whatsapp.com").as_deref(), Some("whatsapp.com"));
        assert_eq!(root_domain("whatsapp.com"), None);
    }

    #[test]
    fn favicon_candidates_prioritize_https_gstatic() {
        let urls = favicon_candidate_urls("web.whatsapp.com");
        assert!(urls[0].starts_with("https://t2.gstatic.com/faviconV2?"));
        assert!(urls[0].contains("url=https://web.whatsapp.com"));
        assert!(urls[1].contains("url=https://whatsapp.com"));
        assert_eq!(urls.len(), 5);
    }
}
