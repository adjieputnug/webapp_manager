use rand::RngCore;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

pub const PRIVACY_BLUR_JS: &str = r#"(function(){
  var STYLE_ID = 'webapp-privacy-blur-style';
  var root = document.documentElement;
  if (!root) return 'no-root';
  if (!root.hasAttribute('data-webapp-blur')) {
    root.setAttribute('data-webapp-blur', 'on');
  }
  if (window.__webappPrivacyBlurInstalled && document.getElementById(STYLE_ID)) {
    return 'already-active';
  }
  var isWhatsApp = /(^|\.)whatsapp\.com$/i.test(location.hostname);
  var css = isWhatsApp ? [
    'html[data-webapp-blur="on"] #pane-side [role="listitem"],',
    'html[data-webapp-blur="on"] #pane-side [role="row"],',
    'html[data-webapp-blur="on"] #app [role="listitem"],',
    'html[data-webapp-blur="on"] #app [role="grid"] [role="row"] { filter: blur(6px); transition: filter 0.15s ease; }',
    'html[data-webapp-blur="on"] #pane-side [role="listitem"]:hover,',
    'html[data-webapp-blur="on"] #pane-side [role="row"]:hover,',
    'html[data-webapp-blur="on"] #app [role="listitem"]:hover,',
    'html[data-webapp-blur="on"] #app [role="grid"] [role="row"]:hover { filter: none !important; }',
    'html[data-webapp-blur="on"] #main [data-testid="msg-container"],',
    'html[data-webapp-blur="on"] #main .message-in,',
    'html[data-webapp-blur="on"] #main .message-out,',
    'html[data-webapp-blur="on"] #main [role="row"] { filter: blur(7px); transition: filter 0.15s ease; }',
    'html[data-webapp-blur="on"] #main [data-testid="msg-container"]:hover,',
    'html[data-webapp-blur="on"] #main .message-in:hover,',
    'html[data-webapp-blur="on"] #main .message-out:hover,',
    'html[data-webapp-blur="on"] #main [role="row"]:hover { filter: none !important; }',
    'html[data-webapp-blur="on"] #main header { filter: blur(6px); transition: filter 0.15s ease; }',
    'html[data-webapp-blur="on"] #main header:hover { filter: none !important; }',
    'html[data-webapp-blur="on"] #main footer [contenteditable="true"] { filter: blur(5px); transition: filter 0.15s ease; }',
    'html[data-webapp-blur="on"] #main footer [contenteditable="true"]:hover,',
    'html[data-webapp-blur="on"] #main footer [contenteditable="true"]:focus { filter: none !important; }'
  ].join('\n') : [
    'html[data-webapp-blur="on"] p, html[data-webapp-blur="on"] li, html[data-webapp-blur="on"] td,',
    'html[data-webapp-blur="on"] article, html[data-webapp-blur="on"] [role="listitem"],',
    'html[data-webapp-blur="on"] [role="row"] { filter: blur(6px); transition: filter 0.15s ease; }',
    'html[data-webapp-blur="on"] p:hover, html[data-webapp-blur="on"] li:hover, html[data-webapp-blur="on"] td:hover,',
    'html[data-webapp-blur="on"] article:hover, html[data-webapp-blur="on"] [role="listitem"]:hover,',
    'html[data-webapp-blur="on"] [role="row"]:hover { filter: none !important; }'
  ].join('\n');

  function ensureStyle() {
    var r = document.documentElement;
    if (!r) return;
    if (!r.hasAttribute('data-webapp-blur')) {
      r.setAttribute('data-webapp-blur', 'on');
    }
    if (!document.getElementById(STYLE_ID)) {
      var st = document.createElement('style');
      st.id = STYLE_ID;
      st.textContent = css;
      (document.head || r).appendChild(st);
    }
  }

  ensureStyle();

  if (!window.__webappPrivacyBlurInstalled) {
    window.__webappPrivacyBlurInstalled = true;
    document.addEventListener('DOMContentLoaded', ensureStyle);
    window.addEventListener('blur', function() {
      var r = document.documentElement;
      if (r) r.setAttribute('data-webapp-blur', 'on');
    });
    window.addEventListener('keydown', function(e) {
      if (e.altKey && !e.ctrlKey && !e.metaKey && (e.key === 'b' || e.key === 'B')) {
        e.preventDefault();
        var r = document.documentElement;
        if (!r) return;
        var cur = r.getAttribute('data-webapp-blur');
        r.setAttribute('data-webapp-blur', cur === 'off' ? 'on' : 'off');
      }
    }, true);
  }
  return 'installed';
})();"#;

#[derive(Debug, Deserialize)]
struct CdpTarget {
    #[serde(rename = "type")]
    kind: String,
    url: Option<String>,
    #[serde(rename = "webSocketDebuggerUrl")]
    ws_url: Option<String>,
}

pub fn pick_free_port() -> Option<u16> {
    TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
}

pub fn ws_build_masked_text_frame(payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x81); // FIN + text frame
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    frame
}

fn ws_send_text_frame(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let mut mask = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut mask);
    let frame = ws_build_masked_text_frame(text.as_bytes(), mask);
    stream.write_all(&frame)?;
    stream.flush()
}

fn parse_ws_url(ws_url: &str) -> Option<(String, String)> {
    let rest = ws_url.strip_prefix("ws://")?;
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp.to_string(), format!("/{p}")),
        None => (rest.to_string(), "/".to_string()),
    };
    Some((host_port, path))
}

fn base64_16(bytes: &[u8; 16]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(24);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i] as u32;
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if i + 1 < bytes.len() {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < bytes.len() {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

pub fn inject_blur_into_target(ws_url: &str) -> bool {
    let Some((host_port, path)) = parse_ws_url(ws_url) else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect(&host_port) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut key_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut key_bytes);
    let ws_key = base64_16(&key_bytes);

    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host_port}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader.read_line(&mut status_line).is_err() || !status_line.contains("101") {
        return false;
    }
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            return false;
        }
        if line == "\r\n" || line.is_empty() {
            break;
        }
    }

    let mut stream = reader.into_inner();
    let msg = serde_json::json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": {
            "expression": PRIVACY_BLUR_JS,
            "awaitPromise": false,
            "returnByValue": true
        }
    })
    .to_string();

    if ws_send_text_frame(&mut stream, &msg).is_err() {
        return false;
    }

    // Wait for Chrome's CDP reply frame so evaluation completes before closing socket
    let mut reply = [0u8; 2048];
    matches!(stream.read(&mut reply), Ok(n) if n > 0)
}

pub fn spawn_blur_injector(port: u16, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let list_url = format!("http://127.0.0.1:{port}/json/list");

        while !stop.load(Ordering::Relaxed) {
            if let Ok(resp) = ureq::get(&list_url).timeout(Duration::from_secs(2)).call() {
                if let Ok(body) = resp.into_string() {
                    if let Ok(targets) = serde_json::from_str::<Vec<CdpTarget>>(&body) {
                        for target in targets {
                            if target.kind != "page" {
                                continue;
                            }
                            let is_http = target
                                .url
                                .as_deref()
                                .map(|u| u.starts_with("http://") || u.starts_with("https://"))
                                .unwrap_or(false);
                            if !is_http {
                                continue;
                            }
                            if let Some(ws_url) = target.ws_url.as_deref() {
                                let _ = inject_blur_into_target(ws_url);
                            }
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(1200));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_masked_frame_encoding_short_and_medium() {
        let mask = [0x12, 0x34, 0x56, 0x78];

        let short_payload = b"hello";
        let short_frame = ws_build_masked_text_frame(short_payload, mask);
        assert_eq!(short_frame[0], 0x81);
        assert_eq!(short_frame[1], 0x80 | 5);
        assert_eq!(&short_frame[2..6], &mask);
        let unmasked_short: Vec<u8> = short_frame[6..]
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ mask[i % 4])
            .collect();
        assert_eq!(unmasked_short, short_payload);

        let med_payload = vec![b'a'; 300];
        let med_frame = ws_build_masked_text_frame(&med_payload, mask);
        assert_eq!(med_frame[0], 0x81);
        assert_eq!(med_frame[1], 0x80 | 126);
        assert_eq!(u16::from_be_bytes([med_frame[2], med_frame[3]]), 300);
        assert_eq!(&med_frame[4..8], &mask);
        let unmasked_med: Vec<u8> = med_frame[8..]
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ mask[i % 4])
            .collect();
        assert_eq!(unmasked_med, med_payload);
    }

    #[test]
    fn blur_script_contains_whatsapp_selectors() {
        assert!(PRIVACY_BLUR_JS.contains("whatsapp\\.com"));
        assert!(PRIVACY_BLUR_JS.contains("#pane-side"));
        assert!(PRIVACY_BLUR_JS.contains("#main"));
        assert!(PRIVACY_BLUR_JS.contains("data-webapp-blur"));
        assert!(PRIVACY_BLUR_JS.contains(r#"[role="grid"]"#));
        assert!(PRIVACY_BLUR_JS.contains(r#"#app [role="listitem"]"#));
    }
}
