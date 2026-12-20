//! Self-contained HTML player wrapper for MDVA v1.1 animations.
//!
//! Uses chunked 3-byte-aligned streaming Base64 encoding so wrapping a large `.mdva` file
//! never needs to materialize the entire Base64 string in memory.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

const PLAYER_JS: &str = include_str!("player.js");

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
  #mdva-frame-label {{ font-variant-numeric: tabular-nums; color: #b7c2d4; min-width: 170px; text-align: right; }}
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
<script id="mdva-data" type="application/x-mdva-base64">"#
    )?;

    // Chunked 3-byte-aligned Base64 streaming (49,152 bytes = 3 * 16384 -> 65,536 Base64 chars, zero mid-stream padding)
    let mut raw_buf = vec![0u8; 3 * 16_384];
    let mut b64_buf = String::with_capacity(4 * 16_384);
    let mut carry = [0u8; 2];
    let mut carry_len = 0usize;

    loop {
        if carry_len > 0 {
            raw_buf[..carry_len].copy_from_slice(&carry[..carry_len]);
        }
        let n = mdva_reader.read(&mut raw_buf[carry_len..])?;
        let total = carry_len + n;
        if n == 0 {
            if total > 0 {
                b64_buf.clear();
                STANDARD.encode_string(&raw_buf[..total], &mut b64_buf);
                html_out.write_all(b64_buf.as_bytes())?;
            }
            break;
        }
        let aligned = (total / 3) * 3;
        carry_len = total - aligned;
        if carry_len > 0 {
            carry[..carry_len].copy_from_slice(&raw_buf[aligned..total]);
        }
        if aligned > 0 {
            b64_buf.clear();
            STANDARD.encode_string(&raw_buf[..aligned], &mut b64_buf);
            html_out.write_all(b64_buf.as_bytes())?;
        }
    }

    write!(
        html_out,
        "</script>\n<script>\n{PLAYER_JS}\n</script>\n</body>\n</html>\n"
    )?;
    html_out.flush()
}

/// Convenience helper: wrap an on-disk `.mdva` file into a self-contained HTML player file.
pub fn write_self_contained_html(mdva_path: &Path, html_path: &Path, title: &str) -> io::Result<()> {
    let reader = BufReader::new(File::open(mdva_path)?);
    let writer = BufWriter::new(File::create(html_path)?);
    write_self_contained_html_from_reader(reader, writer, title)
}
