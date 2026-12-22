use crate::cache::DaemonCache;
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::TexLabel;
use crate::protocol::{Diagram2DRef, EngineError, RpcResponse, Scene3DRef};
use mathdraw_core::ColorRgba;
use mathdraw_core::GeomHandle;
use mathdraw_export::display_list::ResolvedPage;
use mathdraw_export::{
    write_scene_glb, write_vector_pdf, write_vector_svg, MdvaError, MdvaFileWriter, MdvaSpec, ViewportPanel,
};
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

fn stage(path: &Path, bytes: &[u8]) -> std::io::Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    if path.exists() && !path.is_file() {
        return Err(std::io::Error::other("expected a regular output file"));
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

fn publish(path: &str, bytes: &[u8], tex: Option<&str>) -> std::io::Result<()> {
    let target = Path::new(path);
    let pdf = stage(target, bytes)?;
    let Some(source) = tex else {
        pdf.persist(target)?;
        return Ok(());
    };
    let sidecar = format!("{path}_tex");
    let labels = stage(Path::new(&sidecar), source.as_bytes())?;
    // Keep a same-directory link to the previous sidecar until the PDF rename succeeds.
    let backup = if Path::new(&sidecar).try_exists()? {
        let dir = tempfile::tempdir_in(labels.path().parent().unwrap_or(Path::new(".")))?;
        fs::hard_link(&sidecar, dir.path().join("previous"))?;
        Some(dir)
    } else {
        None
    };
    labels.persist(&sidecar)?;
    if let Err(error) = pdf.persist(target) {
        match backup {
            Some(dir) => fs::rename(dir.path().join("previous"), sidecar)?,
            None => fs::remove_file(sidecar)?,
        }
        return Err(error.error);
    }
    Ok(())
}

pub(super) fn pdf(
    path: &str,
    diagram: &Diagram2DRef,
    spec: &crate::protocol::PdfSpec,
    cache: &mut DaemonCache,
) -> RpcResponse {
    let mut attempt = || -> Result<RpcResponse, EngineError> {
        let (w, h, panels) = collect_layout_panels(diagram, cache)?;
        let tex = spec.tex_labels.as_ref().map(|labels| tex_source(path, w, h, &panels, labels)).transpose()?;
        let (bytes, mut report) =
            write_vector_pdf(w, h, &panels, spec.text_mode).map_err(|e| EngineError::new(e.0, e.1))?;
        publish(path, &bytes, tex.as_deref()).map_err(|e| EngineError::new("IO_ERROR", e.to_string()))?;
        report.tex_written = tex.is_some();
        Ok(RpcResponse::PdfReport { report })
    };
    attempt().unwrap_or_else(|error| RpcResponse::Err { error })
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
    let scene = match scene_inputs(scene_ref, cache, pins)
        .and_then(|i| build_scene_from_ref(scene_ref, None, cache, i.meshes))
    {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let bytes = write_scene_glb(&scene);
    write_output_bytes(path, &bytes)
}

struct ActiveAnim {
    id: u64,
    background: ColorRgba,
    writer: MdvaFileWriter,
}

/// Connection-private streaming MDVA animation writer state (at most one active per connection).
#[derive(Default)]
pub(crate) struct AnimSessionState {
    next_id: u64,
    active: Option<ActiveAnim>,
}

impl AnimSessionState {
    pub(crate) fn abort_active(&mut self) {
        if let Some(anim) = self.active.take() {
            anim.writer.abort();
        }
    }
}

impl Drop for AnimSessionState {
    fn drop(&mut self) {
        self.abort_active();
    }
}

fn mdva_err(e: MdvaError) -> EngineError {
    let code = match &e {
        MdvaError::Io(_) => "IO_ERROR",
        MdvaError::InvalidSpec(_) => "INVALID_SPEC",
        MdvaError::InvalidFormat(_) => "INVALID_FORMAT",
        MdvaError::FrameCountMismatch { .. } => "FRAME_COUNT_MISMATCH",
        MdvaError::FrameIndexMismatch { .. } => "FRAME_INDEX_MISMATCH",
        MdvaError::CanvasSizeMismatch { .. } => "CANVAS_SIZE_MISMATCH",
        MdvaError::DisallowedRaster { .. } => "DISALLOWED_RASTER",
        MdvaError::CoordinateOverflow { .. } => "COORDINATE_OVERFLOW",
        MdvaError::BudgetExceeded(_) => "BUDGET_EXCEEDED",
        MdvaError::CrcMismatch { .. } => "CRC_MISMATCH",
        MdvaError::UnsupportedCapability(_) => "UNSUPPORTED_CAPABILITY",
    };
    EngineError::new(code, e.to_string())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn begin_anim(
    path: &str,
    frame_count: u32,
    fps_num: u32,
    fps_den: u32,
    coord_mode: crate::protocol::RpcCoordMode,
    coord_scale: f32,
    playback_mode: crate::protocol::RpcPlaybackMode,
    export_policy: crate::protocol::RpcExportPolicy,
    background: ColorRgba,
    gop_size: u32,
    predictive_paths: bool,
    anim: &mut AnimSessionState,
) -> RpcResponse {
    if anim.active.is_some() {
        return RpcResponse::Err {
            error: EngineError::new("ANIM_IN_PROGRESS", "an animation session is already active on this connection"),
        };
    }
    let spec = MdvaSpec {
        expected_frames: frame_count,
        fps_num,
        fps_den,
        coord_mode: coord_mode.into(),
        coord_scale,
        playback_mode: playback_mode.into(),
        export_policy: export_policy.into(),
        compress_frames: true,
        gop_size,
        predictive_paths,
        page_background: background,
    };
    match MdvaFileWriter::create(path, spec) {
        Ok(writer) => {
            anim.next_id += 1;
            let anim_id = anim.next_id;
            anim.active = Some(ActiveAnim { id: anim_id, background, writer });
            RpcResponse::AnimSession { anim_id }
        }
        Err(e) => RpcResponse::Err { error: mdva_err(e) },
    }
}

pub(super) fn push_anim_frame(
    anim_id: u64,
    frame_idx: u32,
    diagram: &Diagram2DRef,
    cache: &mut DaemonCache,
    anim: &mut AnimSessionState,
) -> RpcResponse {
    let Some(active) = anim.active.as_mut().filter(|a| a.id == anim_id) else {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_ANIM_ID", format!("unknown or inactive anim_id {anim_id}")),
        };
    };
    let (page_w, page_h, panels) = match collect_layout_panels(diagram, cache) {
        Ok(v) => v,
        Err(error) => return RpcResponse::Err { error },
    };
    let page = ResolvedPage { width_pt: page_w, height_pt: page_h, background: active.background, panels: &panels };
    match active.writer.push_frame(frame_idx, &page) {
        Ok(()) => RpcResponse::Ok,
        Err(e) => RpcResponse::Err { error: mdva_err(e) },
    }
}

pub(super) fn finish_anim(anim_id: u64, anim: &mut AnimSessionState) -> RpcResponse {
    if !anim.active.as_ref().is_some_and(|a| a.id == anim_id) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_ANIM_ID", format!("unknown or inactive anim_id {anim_id}")),
        };
    }
    let active = anim.active.take().unwrap();
    match active.writer.finish() {
        Ok(report) => RpcResponse::AnimReport { report: report.into() },
        Err(e) => RpcResponse::Err { error: mdva_err(e) },
    }
}

pub(super) fn abort_anim(anim_id: u64, anim: &mut AnimSessionState) -> RpcResponse {
    if !anim.active.as_ref().is_some_and(|a| a.id == anim_id) {
        return RpcResponse::Err {
            error: EngineError::new("INVALID_ANIM_ID", format!("unknown or inactive anim_id {anim_id}")),
        };
    }
    if let Some(active) = anim.active.take() {
        active.writer.abort();
    }
    RpcResponse::Ok
}
