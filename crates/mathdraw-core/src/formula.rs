use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::DVec2;
use serde::{Deserialize, Serialize};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Pure-vector 2D formula glyph contours and rules in physical PostScript pt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VectorLayout2D {
    pub width_pt: f64,
    pub height_pt: f64,
    pub paths: Vec<Vec<[f64; 2]>>,
}

/// Pluggable formula typesetting trait (supports dvisvgm, realtime-tex rtex, Typst, etc.).
pub trait FormulaProvider: Send + Sync {
    fn layout_tex(&self, source: &str) -> Result<VectorLayout2D, String>;
}

/// On-demand zero-resident-memory LaTeX + dvisvgm (--no-fonts) provider.
pub struct DvisvgmProvider;

fn make_temp_work_dir() -> Result<PathBuf, String> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mathdraw_tex_{}_{}", std::process::id(), seq));
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create tex temp dir: {}", e))?;
    Ok(dir)
}

fn eval_cubic(p0: DVec2, p1: DVec2, p2: DVec2, p3: DVec2, steps: usize, out: &mut Vec<[f64; 2]>) {
    for s in 1..=steps {
        let t = s as f64 / steps as f64;
        let u = 1.0 - t;
        let p = p0 * (u * u * u)
            + p1 * (3.0 * u * u * t)
            + p2 * (3.0 * u * t * t)
            + p3 * (t * t * t);
        out.push([p.x, p.y]);
    }
}

fn tokenize_svg_path(d: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let bytes = d.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            tokens.push(ch.to_string());
        } else if ch == ',' || ch.is_ascii_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else if (ch == '-' || ch == '+') && !cur.is_empty() && !cur.ends_with(['e', 'E']) {
            tokens.push(std::mem::take(&mut cur));
            cur.push(ch);
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn next_f64(tokens: &[String], idx: &mut usize) -> Option<f64> {
    let val = tokens.get(*idx)?.parse::<f64>().ok()?;
    *idx += 1;
    Some(val)
}

fn eval_quad(p0: DVec2, p1: DVec2, p2: DVec2, steps: usize, out: &mut Vec<[f64; 2]>) {
    for s in 1..=steps {
        let t = s as f64 / steps as f64;
        let u = 1.0 - t;
        let p = p0 * (u * u) + p1 * (2.0 * u * t) + p2 * (t * t);
        out.push([p.x, p.y]);
    }
}

struct PathCursor {
    pos: DVec2,
    start: DVec2,
    last_ctrl: Option<DVec2>,
    cmd: char,
    cur_path: Vec<[f64; 2]>,
    out: Vec<Vec<[f64; 2]>>,
}

impl PathCursor {
    fn flush(&mut self) {
        let raw = std::mem::take(&mut self.cur_path);
        let mut clean: Vec<[f64; 2]> = Vec::with_capacity(raw.len());
        for pt in raw {
            let dup = clean
                .last()
                .map_or(false, |&q| (pt[0] - q[0]).hypot(pt[1] - q[1]) < 1e-7);
            if !dup {
                clean.push(pt);
            }
        }
        while clean.len() > 2 {
            let first = clean[0];
            let last = *clean.last().unwrap();
            if (last[0] - first[0]).hypot(last[1] - first[1]) < 1e-7 {
                clean.pop();
            } else {
                break;
            }
        }
        if clean.len() >= 2 {
            self.out.push(clean);
        }
    }

    fn step_cubic(&mut self, tokens: &[String], idx: &mut usize) -> bool {
        let vals = [
            next_f64(tokens, idx), next_f64(tokens, idx),
            next_f64(tokens, idx), next_f64(tokens, idx),
            next_f64(tokens, idx), next_f64(tokens, idx),
        ];
        let [Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)] = vals else {
            return false;
        };
        let base = if self.cmd == 'C' { DVec2::ZERO } else { self.pos };
        let p1 = base + DVec2::new(x1, y1);
        let p2 = base + DVec2::new(x2, y2);
        let p3 = base + DVec2::new(x, y);
        eval_cubic(self.pos, p1, p2, p3, 6, &mut self.cur_path);
        self.last_ctrl = Some(p2);
        self.pos = p3;
        true
    }

    fn step_smooth_cubic(&mut self, tokens: &[String], idx: &mut usize) -> bool {
        let vals = [
            next_f64(tokens, idx), next_f64(tokens, idx),
            next_f64(tokens, idx), next_f64(tokens, idx),
        ];
        let [Some(x2), Some(y2), Some(x), Some(y)] = vals else {
            return false;
        };
        let p1 = match self.last_ctrl {
            Some(prev) => 2.0 * self.pos - prev,
            None => self.pos,
        };
        let base = if self.cmd == 'S' { DVec2::ZERO } else { self.pos };
        let p2 = base + DVec2::new(x2, y2);
        let p3 = base + DVec2::new(x, y);
        eval_cubic(self.pos, p1, p2, p3, 6, &mut self.cur_path);
        self.last_ctrl = Some(p2);
        self.pos = p3;
        true
    }

    fn step_quad(&mut self, tokens: &[String], idx: &mut usize) -> bool {
        let vals = [
            next_f64(tokens, idx), next_f64(tokens, idx),
            next_f64(tokens, idx), next_f64(tokens, idx),
        ];
        let [Some(x1), Some(y1), Some(x), Some(y)] = vals else {
            return false;
        };
        let base = if self.cmd == 'Q' { DVec2::ZERO } else { self.pos };
        let p1 = base + DVec2::new(x1, y1);
        let p2 = base + DVec2::new(x, y);
        eval_quad(self.pos, p1, p2, 6, &mut self.cur_path);
        self.last_ctrl = None;
        self.pos = p2;
        true
    }

    fn apply_cmd(&mut self, tokens: &[String], idx: &mut usize) -> bool {
        match self.cmd {
            'M' | 'm' => {
                let (Some(x), Some(y)) = (next_f64(tokens, idx), next_f64(tokens, idx)) else {
                    return false;
                };
                self.flush();
                self.pos = if self.cmd == 'M' { DVec2::new(x, y) } else { self.pos + DVec2::new(x, y) };
                self.start = self.pos;
                self.last_ctrl = None;
                self.cur_path.push([self.pos.x, self.pos.y]);
                self.cmd = if self.cmd == 'M' { 'L' } else { 'l' };
                true
            }
            'L' | 'l' => {
                let (Some(x), Some(y)) = (next_f64(tokens, idx), next_f64(tokens, idx)) else {
                    return false;
                };
                self.pos = if self.cmd == 'L' { DVec2::new(x, y) } else { self.pos + DVec2::new(x, y) };
                self.last_ctrl = None;
                self.cur_path.push([self.pos.x, self.pos.y]);
                true
            }
            'H' | 'h' => {
                let Some(x) = next_f64(tokens, idx) else { return false };
                self.pos.x = if self.cmd == 'H' { x } else { self.pos.x + x };
                self.last_ctrl = None;
                self.cur_path.push([self.pos.x, self.pos.y]);
                true
            }
            'V' | 'v' => {
                let Some(y) = next_f64(tokens, idx) else { return false };
                self.pos.y = if self.cmd == 'V' { y } else { self.pos.y + y };
                self.last_ctrl = None;
                self.cur_path.push([self.pos.x, self.pos.y]);
                true
            }
            'C' | 'c' => self.step_cubic(tokens, idx),
            'S' | 's' => self.step_smooth_cubic(tokens, idx),
            'Q' | 'q' => self.step_quad(tokens, idx),
            _ => {
                *idx += 1;
                self.last_ctrl = None;
                true
            }
        }
    }
}

fn parse_svg_path_d(d: &str) -> Vec<Vec<[f64; 2]>> {
    let tokens = tokenize_svg_path(d);
    let mut cur = PathCursor {
        pos: DVec2::ZERO,
        start: DVec2::ZERO,
        last_ctrl: None,
        cmd: 'M',
        cur_path: Vec::new(),
        out: Vec::new(),
    };
    let mut idx = 0;

    while idx < tokens.len() {
        let tok = &tokens[idx];
        if tok.len() == 1 && tok.as_bytes()[0].is_ascii_alphabetic() {
            cur.cmd = tok.as_bytes()[0] as char;
            idx += 1;
            if cur.cmd == 'Z' || cur.cmd == 'z' {
                cur.flush();
                cur.pos = cur.start;
                cur.last_ctrl = None;
            }
            continue;
        }
        if !cur.apply_cmd(&tokens, &mut idx) {
            break;
        }
    }
    cur.flush();
    cur.out
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{}=", name);
    let mut rest = tag;
    while let Some(idx) = rest.find(&needle) {
        let valid = idx == 0 || matches!(rest.as_bytes()[idx - 1], b' ' | b'\t' | b'\n' | b'<');
        let after = &rest[idx + needle.len()..];
        if !valid {
            rest = after;
            continue;
        }
        let q = after.as_bytes().first().copied()?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        let body = &after[1..];
        let end = body.find(q as char)?;
        return Some(&body[..end]);
    }
    None
}

fn translate_contours(contours: &[Vec<[f64; 2]>], dx: f64, dy: f64) -> Vec<Vec<[f64; 2]>> {
    contours
        .iter()
        .map(|c| c.iter().map(|&[x, y]| [x + dx, y + dy]).collect())
        .collect()
}

fn process_path_tag(
    tag: &str,
    in_defs: bool,
    defs: &mut std::collections::HashMap<String, Vec<Vec<[f64; 2]>>>,
    out: &mut Vec<Vec<[f64; 2]>>,
) {
    let Some(d_str) = extract_attr(tag, "d") else {
        return;
    };
    let parsed = parse_svg_path_d(d_str);
    if !in_defs {
        out.extend(parsed);
        return;
    }
    if let Some(id) = extract_attr(tag, "id") {
        defs.insert(id.to_string(), parsed);
    }
}

fn process_use_tag(
    tag: &str,
    defs: &std::collections::HashMap<String, Vec<Vec<[f64; 2]>>>,
    out: &mut Vec<Vec<[f64; 2]>>,
) {
    let href = extract_attr(tag, "xlink:href").or_else(|| extract_attr(tag, "href"));
    let Some(id_ref) = href else {
        return;
    };
    let id = id_ref.trim_start_matches('#');
    let dx = extract_attr(tag, "x").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let dy = extract_attr(tag, "y").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    if let Some(glyph) = defs.get(id) {
        out.extend(translate_contours(glyph, dx, dy));
    }
}

fn collect_svg_elements(svg: &str) -> Vec<Vec<[f64; 2]>> {
    let mut defs = std::collections::HashMap::new();
    let mut all_paths = Vec::new();
    let mut in_defs = false;
    let mut rest = svg;

    while let Some(lt) = rest.find('<') {
        let after_lt = &rest[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            break;
        };
        let tag = after_lt[..gt].trim();
        rest = &after_lt[gt + 1..];

        if tag.starts_with("defs") {
            in_defs = !tag.ends_with('/');
        } else if tag.starts_with("/defs") {
            in_defs = false;
        } else if tag.starts_with("path") {
            process_path_tag(tag, in_defs, &mut defs, &mut all_paths);
        } else if tag.starts_with("use") {
            process_use_tag(tag, &defs, &mut all_paths);
        }
    }
    all_paths
}

fn extract_svg_paths(svg: &str) -> VectorLayout2D {
    let all_paths = collect_svg_elements(svg);

    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for path in &all_paths {
        for &[x, y] in path {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if !min_x.is_finite() {
        return VectorLayout2D {
            width_pt: 0.0,
            height_pt: 0.0,
            paths: Vec::new(),
        };
    }

    // Flip SVG Y-down into PDF Y-up and normalize origin to (0, 0).
    let width_pt = (max_x - min_x).max(1.0);
    let height_pt = (max_y - min_y).max(1.0);
    let normalized = all_paths
        .into_iter()
        .map(|p| {
            p.into_iter()
                .map(|[x, y]| [x - min_x, max_y - y])
                .collect()
        })
        .collect();
    VectorLayout2D {
        width_pt,
        height_pt,
        paths: normalized,
    }
}

impl FormulaProvider for DvisvgmProvider {
    fn layout_tex(&self, source: &str) -> Result<VectorLayout2D, String> {
        let dir = make_temp_work_dir()?;
        let tex_path = dir.join("formula.tex");
        let dvi_path = dir.join("formula.dvi");
        let svg_path = dir.join("formula.svg");

        let tex_doc = format!(
            "\\documentclass[10pt]{{article}}\n\\usepackage{{amsmath,amssymb}}\n\\pagestyle{{empty}}\n\\begin{{document}}\n${}$\n\\end{{document}}\n",
            source.trim().trim_matches('$')
        );
        fs::write(&tex_path, tex_doc).map_err(|e| e.to_string())?;

        let latex_status = Command::new("latex")
            .args(["-interaction=nonstopmode", "-halt-on-error", "formula.tex"])
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("failed to invoke latex: {}", e))?;
        if !latex_status.status.success() || !dvi_path.exists() {
            let _ = fs::remove_dir_all(&dir);
            return Err("latex failed to compile formula".to_string());
        }

        let dvisvgm_out = Command::new("dvisvgm")
            .args([
                "--no-fonts",
                "--exact-bbox",
                "-o",
                "formula.svg",
                "formula.dvi",
            ])
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("failed to invoke dvisvgm: {}", e))?;
        if !dvisvgm_out.status.success() || !svg_path.exists() {
            let _ = fs::remove_dir_all(&dir);
            return Err("dvisvgm failed to convert DVI to vector paths".to_string());
        }

        let svg = fs::read_to_string(&svg_path).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&dir);
        Ok(extract_svg_paths(&svg))
    }
}


impl DvisvgmProvider {
    /// Compiles LaTeX with dvisvgm --no-fonts and parses the resulting SVG via pure-Rust usvg
    /// so all <defs>/<use>/transform/compound-holes are resolved faithfully.
    pub fn layout_tex_asset(&self, source: &str) -> Result<crate::types::Asset2D, String> {
        let dir = make_temp_work_dir()?;
        let tex_path = dir.join("formula.tex");
        let dvi_path = dir.join("formula.dvi");
        let svg_path = dir.join("formula.svg");

        let tex_doc = format!(
            "\\documentclass[10pt]{{article}}\n\\usepackage{{amsmath,amssymb}}\n\\pagestyle{{empty}}\n\\begin{{document}}\n${}$\n\\end{{document}}\n",
            source.trim().trim_matches('$')
        );
        fs::write(&tex_path, tex_doc).map_err(|e| e.to_string())?;

        let latex_status = Command::new("latex")
            .args(["-interaction=nonstopmode", "-halt-on-error", "formula.tex"])
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("failed to invoke latex: {}", e))?;
        if !latex_status.status.success() || !dvi_path.exists() {
            let _ = fs::remove_dir_all(&dir);
            return Err("latex failed to compile formula".to_string());
        }

        let dvisvgm_out = Command::new("dvisvgm")
            .args([
                "--no-fonts",
                "--exact-bbox",
                "-n",
                "-o",
                "formula.svg",
                "formula.dvi",
            ])
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("failed to invoke dvisvgm: {}", e))?;
        if !dvisvgm_out.status.success() || !svg_path.exists() {
            let _ = fs::remove_dir_all(&dir);
            return Err("dvisvgm failed to convert DVI to SVG".to_string());
        }

        let svg_bytes = fs::read(&svg_path).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&dir);
        crate::asset::load_svg_bytes(&svg_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_svg_path_commands_to_normalized_contours() {
        let svg = "<svg><path d='M0 0 L10 0 L10 5 Z'/></svg>";
        let layout = extract_svg_paths(svg);
        assert!((layout.width_pt - 10.0).abs() < 1e-6);
        assert!((layout.height_pt - 5.0).abs() < 1e-6);
        assert_eq!(layout.paths.len(), 1);
    }
}
