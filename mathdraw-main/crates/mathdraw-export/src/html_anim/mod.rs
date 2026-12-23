//! Self-contained HTML player wrapper for MDVA animations.
//!
//! Uses streaming Base122 (7-bit UTF-8 safe encoding, +14.29% overhead vs Base64's +33.33%)
//! so wrapping a large `.mdva` file never materializes the full payload string in memory.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

const PLAYER_JS: &str = include_str!("player.js");
const BASE122_ILLEGAL: [u8; 6] = [0x00, 0x0A, 0x0D, 0x3C, 0x3E, 0x5C];

fn illegal_index(v: u8) -> Option<u8> {
    BASE122_ILLEGAL.iter().position(|&b| b == v).map(|i| i as u8)
}

struct Base122Writer<W: Write> {
    out: W,
    bit_buf: u32,
    bit_cnt: u32,
    pending_illegal: Option<u8>,
    buf: Vec<u8>,
}

impl<W: Write> Base122Writer<W> {
    fn new(out: W) -> Self {
        Self { out, bit_buf: 0, bit_cnt: 0, pending_illegal: None, buf: Vec::with_capacity(65_536) }
    }

    fn push_7bit(&mut self, v: u8) -> io::Result<()> {
        if let Some(k) = self.pending_illegal.take() {
            let cp = 128u16 + (u16::from(k) << 7) + u16::from(v);
            self.buf.push(0xC0 | ((cp >> 6) as u8));
            self.buf.push(0x80 | ((cp & 0x3F) as u8));
        } else if let Some(k) = illegal_index(v) {
            self.pending_illegal = Some(k);
        } else {
            self.buf.push(v);
        }
        if self.buf.len() >= 60_000 {
            self.out.write_all(&self.buf)?;
            self.buf.clear();
        }
        Ok(())
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        for &b in bytes {
            self.bit_buf = (self.bit_buf << 8) | u32::from(b);
            self.bit_cnt += 8;
            while self.bit_cnt >= 7 {
                self.bit_cnt -= 7;
                let v = ((self.bit_buf >> self.bit_cnt) & 0x7F) as u8;
                self.push_7bit(v)?;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> io::Result<W> {
        if self.bit_cnt > 0 {
            let v = ((self.bit_buf << (7 - self.bit_cnt)) & 0x7F) as u8;
            self.push_7bit(v)?;
        }
        if let Some(k) = self.pending_illegal.take() {
            let cp = 128u16 + (6u16 << 7) + u16::from(k);
            self.buf.push(0xC0 | ((cp >> 6) as u8));
            self.buf.push(0x80 | ((cp & 0x3F) as u8));
        }
        if !self.buf.is_empty() {
            self.out.write_all(&self.buf)?;
            self.buf.clear();
        }
        Ok(self.out)
    }
}

/// Decode a Base122 UTF-8 string produced by `write_self_contained_html_from_reader`.
pub fn decode_base122(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((s.len() * 7) / 8);
    let mut bit_buf = 0u32;
    let mut bit_cnt = 0u32;
    let mut push7 = |v: u8| {
        bit_buf = (bit_buf << 7) | u32::from(v & 0x7F);
        bit_cnt += 7;
        if bit_cnt >= 8 {
            bit_cnt -= 8;
            out.push(((bit_buf >> bit_cnt) & 0xFF) as u8);
        }
    };
    for ch in s.chars() {
        let cp = ch as u32;
        if cp < 128 {
            push7(cp as u8);
            continue;
        }
        let d = cp.checked_sub(128).ok_or_else(|| "invalid Base122 codepoint".to_string())?;
        let k = (d >> 7) as usize;
        let next = (d & 0x7F) as usize;
        if k == 6 {
            let &b = BASE122_ILLEGAL.get(next).ok_or_else(|| "invalid Base122 EOF escape".to_string())?;
            push7(b);
        } else if let Some(&b) = BASE122_ILLEGAL.get(k) {
            push7(b);
            push7(next as u8);
        } else {
            return Err(format!("invalid Base122 escape index {k}"));
        }
    }
    Ok(out)
}

/// Escape a title string for safe HTML text content.
fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Stream an `.mdva` binary reader into a self-contained single-file HTML Canvas2D player.
pub fn write_self_contained_html_from_reader<R: Read, W: Write>(
    mut mdva_reader: R,
    mut html_out: W,
    title: &str,
) -> io::Result<()> {
    let safe_title = escape_html(title);
    write!(
        html_out,
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{safe_title}</title>
<style>
  * {{ box-sizing: border-box; }}
  html, body {{ margin: 0; padding: 0; height: 100%; background: #14171d; color: #e6ebf2; font-family: system-ui, -apple-system, sans-serif; }}
  body {{ display: flex; flex-direction: column; }}
  #mdva-stage {{ flex: 1; position: relative; overflow: hidden; display: flex; align-items: center; justify-content: center; }}
  #mdva-canvas {{ width: 100%; height: 100%; display: block; cursor: grab; }}
  #mdva-canvas:active {{ cursor: grabbing; }}
  #mdva-bar {{ display: flex; align-items: center; gap: 10px; padding: 8px 14px; background: #1c212b; border-top: 1px solid #2c3342; font-size: 13px; }}
  #mdva-bar button, #mdva-bar select {{ background: #2a3242; color: #eef2f8; border: 1px solid #3c465b; border-radius: 5px; padding: 4px 10px; cursor: pointer; font-size: 13px; }}
  #mdva-bar button:hover {{ background: #364055; }}
  #mdva-scrubber {{ flex: 1; min-width: 120px; accent-color: #5b9dff; }}
  #mdva-frame-label {{ font-variant-numeric: tabular-nums; color: #b7c2d4; min-width: 230px; text-align: right; }}
  #mdva-status {{ color: #8c99b0; font-size: 12px; }}
</style>
</head>
<body>
<div id="mdva-stage"><canvas id="mdva-canvas"></canvas></div>
<div id="mdva-bar">
  <button id="mdva-play" type="button">Pause</button>
  <input id="mdva-scrubber" type="range" min="0" max="0" value="0" step="1">
  <span id="mdva-frame-label">0 / 0</span>
  <select id="mdva-speed" aria-label="Playback speed">
    <option value="0.25">0.25×</option>
    <option value="0.5">0.5×</option>
    <option value="1" selected>1×</option>
    <option value="2">2×</option>
  </select>
  <button id="mdva-reset" type="button">Reset View</button>
  <span id="mdva-status">Loading…</span>
</div>
<script id="mdva-data" type="application/x-mdva-base122">"#
    )?;

    let mut enc = Base122Writer::new(html_out);
    let mut raw_buf = vec![0u8; 49_152];
    loop {
        let n = mdva_reader.read(&mut raw_buf)?;
        if n == 0 {
            break;
        }
        enc.write_bytes(&raw_buf[..n])?;
    }
    let mut html_out = enc.finish()?;

    write!(html_out, "</script>\n<script>\n{PLAYER_JS}\n</script>\n</body>\n</html>\n")?;
    html_out.flush()
}

/// Convenience helper: wrap an on-disk `.mdva` file into a self-contained HTML player file.
pub fn write_self_contained_html(mdva_path: &Path, html_path: &Path, title: &str) -> io::Result<()> {
    let reader = BufReader::new(File::open(mdva_path)?);
    let writer = BufWriter::new(File::create(html_path)?);
    write_self_contained_html_from_reader(reader, writer, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base122_roundtrip_all_lengths_and_bytes() {
        let full: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
        for len in 0..=70 {
            let src = &full[..len];
            let mut enc = Base122Writer::new(Vec::new());
            enc.write_bytes(src).unwrap();
            let encoded = enc.finish().unwrap();
            let text = String::from_utf8(encoded).expect("valid utf-8");
            for bad in ['\0', '\n', '\r', '<', '>', '\\'] {
                assert!(!text.contains(bad), "illegal char {bad:?} in base122 output");
            }
            let decoded = decode_base122(&text).expect("decode base122");
            assert_eq!(decoded, src, "mismatch at len {len}");
        }
    }
}
