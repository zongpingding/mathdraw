use crate::cache::DaemonCache;
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::{Diagram2DRef, EngineError, RpcResponse, Scene3DRef};
use mathdraw_core::GeomHandle;
use mathdraw_export::{write_scene_glb, write_vector_pdf, write_vector_svg, ViewportPanel};
use std::collections::HashSet;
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

pub(super) fn pdf(path: &str, diagram: &Diagram2DRef, cache: &mut DaemonCache) -> RpcResponse {
    let (page_w, page_h, panels) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let bytes = write_vector_pdf(page_w, page_h, &panels);
    write_output_bytes(path, &bytes)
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
        match scene_inputs(scene_ref, cache, pins).and_then(|i| build_scene_from_ref(scene_ref, cache, i.meshes)) {
            Ok(v) => v,
            Err(error) => return RpcResponse::Err { error },
        };
    let bytes = write_scene_glb(&scene);
    write_output_bytes(path, &bytes)
}
