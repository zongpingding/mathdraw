use crate::cache::DaemonCache;
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::TexLabel;
use crate::protocol::{Diagram2DRef, EngineError, RpcResponse, Scene3DRef};
use mathdraw_core::GeomHandle;
use mathdraw_export::{write_scene_glb, write_vector_pdf, write_vector_svg, ViewportPanel};
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;

use super::scene::{build_scene_from_ref, scene_inputs};

fn write_output_bytes(path: &str, bytes: &[u8]) -> RpcResponse {
    let out_path = Path::new(path);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return RpcResponse::Err { error: EngineError::new("IO_ERROR", "failed to create output directory") };
        }
    }
    match fs::write(out_path, bytes) {
        Ok(()) => RpcResponse::Ok,
        Err(e) => RpcResponse::Err { error: EngineError::new("IO_ERROR", e.to_string()) },
    }
}

type ResolvedDiagram<'a> = (f32, f32, Vec<ViewportPanel<'a>>);

fn collect_layout_panels<'a>(
    diagram: &Diagram2DRef,
    cache: &'a mut DaemonCache,
) -> Result<ResolvedDiagram<'a>, EngineError> {
    let margin = 14.0_f64;
    let (content_w, content_h) = measure_diagram(diagram);
    let page_w = (content_w + 2.0 * margin) as f32;
    let page_h = (content_h + 2.0 * margin) as f32;

    let mut placed = Vec::new();
    layout_diagram(diagram, margin, margin, &mut placed);

    for p in &placed {
        cache.touch(GeomHandle(p.id));
    }
    let mut panels = Vec::with_capacity(placed.len());
    for p in &placed {
        let Some(scene) = cache.get_panel(GeomHandle(p.id)) else {
            return Err(EngineError::new("INVALID_PANEL", format!("missing panel handle {}", p.id)));
        };
        panels.push(ViewportPanel { offset_x_pt: p.x_pt, offset_y_pt: p.y_pt, scene });
    }
    Ok((page_w, page_h, panels))
}

// Baseline coordinates are panel-local PDF points (TeX bp). The document
// supplies its own font and math setup. The daemon never executes the TeX.
fn tex_source(
    path: &str,
    w: f32,
    h: f32,
    panels: &[ViewportPanel<'_>],
    labels: &[TexLabel],
) -> Result<String, EngineError> {
    let name = Path::new(path).file_name().and_then(|p| p.to_str()).unwrap_or("");
    if !name.ends_with(".pdf") || !name.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) {
        return Err(EngineError::new("INVALID_PATH", "expected a simple filename ending in .pdf"));
    }
    if labels.iter().any(|l| l.panel >= panels.len() || !l.baseline.iter().all(|v| v.is_finite())) {
        return Err(EngineError::new("INVALID_LABEL", "expected a valid panel index and finite coordinates"));
    }
    let mut tex=format!("\\begingroup%\n\\setlength{{\\unitlength}}{{1bp}}%\n\\begin{{picture}}({w},{h})%\n\\put(0,0){{\\includegraphics{{{name}}}}}%\n");
    for (index, p) in panels.iter().enumerate() {
        let (width, height) = p.scene.viewport_pt;
        let _ = writeln!(
            tex,
            "\\put({},{}){{\\clipbox{{0pt 0pt 0pt 0pt}}{{\\begin{{picture}}({width},{height})%",
            p.offset_x_pt, p.offset_y_pt
        );
        for label in labels.iter().filter(|l| l.panel == index) {
            let [x, y] = label.baseline;
            let _ = writeln!(tex, "\\put({x},{y}){{\\smash{{\\rlap{{{}}}}}}}%", label.latex);
        }
        tex.push_str("\\end{picture}}}%\n");
    }
    tex.push_str("\\end{picture}%\n\\endgroup%\n");
    Ok(tex)
}

pub(super) fn pdf(
    path: &str,
    diagram: &Diagram2DRef,
    labels: Option<&[TexLabel]>,
    cache: &mut DaemonCache,
) -> RpcResponse {
    let (page_w, page_h, panels) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let tex = match labels.map(|ls| tex_source(path, page_w, page_h, &panels, ls)).transpose() {
        Ok(t) => t,
        Err(error) => return RpcResponse::Err { error },
    };
    let bytes = write_vector_pdf(page_w, page_h, &panels);
    let result = write_output_bytes(path, &bytes);
    if let (RpcResponse::Ok, Some(source)) = (&result, tex) {
        return write_output_bytes(&format!("{path}_tex"), source.as_bytes());
    }
    result
}

pub(super) fn svg(path: &str, diagram: &Diagram2DRef, cache: &mut DaemonCache) -> RpcResponse {
    let (page_w, page_h, panels) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let svg_text = write_vector_svg(page_w, page_h, &panels);
    write_output_bytes(path, svg_text.as_bytes())
}

pub(super) fn glb(
    path: &str,
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    let scene =
        match scene_inputs(scene_ref, cache, pins).and_then(|i| build_scene_from_ref(scene_ref, None, cache, i.meshes))
        {
            Ok(v) => v,
            Err(error) => return RpcResponse::Err { error },
        };
    let bytes = write_scene_glb(&scene);
    write_output_bytes(path, &bytes)
}
