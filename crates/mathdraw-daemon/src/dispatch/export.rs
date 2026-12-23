use crate::cache::DaemonCache;
use crate::layout::{layout_diagram, measure_diagram};
use crate::protocol::TexLabel;
use crate::protocol::{Diagram2DRef, EngineError, RpcResponse, Scene3DRef};
use mathdraw_core::tolerance::transform as tol;
use mathdraw_core::{ColorRgba, GeomHandle, RenderedScene2D};
use mathdraw_export::display_list::ResolvedPage;
use mathdraw_export::{
    write_scene_glb, write_vector_pdf, write_vector_svg, MdvaError, MdvaFileWriter, MdvaSpec, ViewportPanel,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

pub(crate) struct OwnedPanel {
    pub(crate) offset_x_pt: f32,
    pub(crate) offset_y_pt: f32,
    pub(crate) scene: Arc<RenderedScene2D>,
}

pub(crate) struct ResolvedOwnedDiagram {
    pub(crate) width_pt: f32,
    pub(crate) height_pt: f32,
    pub(crate) panels: Vec<OwnedPanel>,
}

pub(crate) fn collect_layout_panel_arcs(
    diagram: &Diagram2DRef,
    cache: &mut DaemonCache,
) -> Result<ResolvedOwnedDiagram, EngineError> {
    let margin = 14.0_f64;
    let (content_w, content_h) = measure_diagram(diagram);
    let width_pt = (content_w + 2.0 * margin) as f32;
    let height_pt = (content_h + 2.0 * margin) as f32;

    let mut placed = Vec::new();
    layout_diagram(diagram, margin, margin, &mut placed);

    for p in &placed {
        cache.touch(GeomHandle(p.id));
    }
    let mut panels = Vec::with_capacity(placed.len());
    for p in &placed {
        let Some(scene) = cache.panel_arc(GeomHandle(p.id)) else {
            return Err(EngineError::new("INVALID_PANEL", format!("missing panel handle {}", p.id)));
        };
        panels.push(OwnedPanel { offset_x_pt: p.x_pt, offset_y_pt: p.y_pt, scene });
    }
    Ok(ResolvedOwnedDiagram { width_pt, height_pt, panels })
}

fn borrow_viewport_panels(owned: &[OwnedPanel]) -> Vec<ViewportPanel<'_>> {
    owned
        .iter()
        .map(|p| ViewportPanel { offset_x_pt: p.offset_x_pt, offset_y_pt: p.offset_y_pt, scene: p.scene.as_ref() })
        .collect()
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
    let mut tex = format!("\\begingroup%\n\\setlength{{\\unitlength}}{{1bp}}%\n\\begin{{picture}}({w},{h})%\n\\put(0,0){{\\includegraphics{{{name}}}}}%\n");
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

pub(super) fn pdf_owned(path: &str, resolved: &ResolvedOwnedDiagram, spec: &crate::protocol::PdfSpec) -> RpcResponse {
    let attempt = || -> Result<RpcResponse, EngineError> {
        let panels = borrow_viewport_panels(&resolved.panels);
        let tex = spec
            .tex_labels
            .as_ref()
            .map(|labels| tex_source(path, resolved.width_pt, resolved.height_pt, &panels, labels))
            .transpose()?;
        let (bytes, mut report) = write_vector_pdf(resolved.width_pt, resolved.height_pt, &panels, spec.text_mode)
            .map_err(|e| EngineError::new(e.0, e.1))?;
        publish(path, &bytes, tex.as_deref()).map_err(|e| EngineError::new("IO_ERROR", e.to_string()))?;
        report.tex_written = tex.is_some();
        Ok(RpcResponse::PdfReport { report })
    };
    attempt().unwrap_or_else(|error| RpcResponse::Err { error })
}

pub(super) fn svg_owned(path: &str, resolved: &ResolvedOwnedDiagram) -> RpcResponse {
    let panels = borrow_viewport_panels(&resolved.panels);
    let svg_text = write_vector_svg(resolved.width_pt, resolved.height_pt, &panels);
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

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

struct SharedAnim {
    expected_frames: u32,
    next_expected_idx: u32,
    canvas_size: Option<(f32, f32)>,
    pending: BTreeMap<u32, ResolvedOwnedDiagram>,
    background: ColorRgba,
    writer: Option<MdvaFileWriter>,
    failed: Option<EngineError>,
}

impl Drop for SharedAnim {
    fn drop(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.abort();
        }
    }
}

struct AnimEntry {
    owner_session_id: u64,
    anim: Arc<Mutex<SharedAnim>>,
}

#[derive(Default)]
struct AnimRegistryInner {
    next_id: u64,
    anims: HashMap<u64, AnimEntry>,
}

/// Cross-connection MDVA animation registry supporting out-of-order concurrent frame submission.
#[derive(Default)]
pub(crate) struct AnimRegistry {
    inner: Mutex<AnimRegistryInner>,
}

/// Tracks the animation session owned by a single client connection for disconnect cleanup.
pub(crate) struct AnimOwnership {
    session_id: u64,
    owned: Option<u64>,
}

impl Default for AnimOwnership {
    fn default() -> Self {
        Self { session_id: NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed), owned: None }
    }
}

impl AnimOwnership {
    pub(crate) fn abort_owned(&mut self, registry: &AnimRegistry) {
        if let Some(anim_id) = self.owned.take() {
            registry.abort_if_present(anim_id, self.session_id);
        }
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

fn check_admitted_canvas_size(
    anim: &mut SharedAnim,
    frame_idx: u32,
    width_pt: f32,
    height_pt: f32,
) -> Result<(), EngineError> {
    let eps = tol::VIEWPORT_MATCH_EPS as f32;
    if let Some((ew, eh)) = anim.canvas_size {
        if (width_pt - ew).abs() > eps || (height_pt - eh).abs() > eps {
            return Err(mdva_err(MdvaError::CanvasSizeMismatch {
                frame_idx,
                expected: (ew, eh),
                actual: (width_pt, height_pt),
            }));
        }
    } else {
        anim.canvas_size = Some((width_pt, height_pt));
    }
    Ok(())
}

impl AnimRegistry {
    pub(crate) fn begin(&self, owner_session_id: u64, path: &str, spec: MdvaSpec) -> Result<u64, EngineError> {
        let expected_frames = spec.expected_frames;
        let background = spec.page_background;
        let writer = MdvaFileWriter::create(path, spec).map_err(mdva_err)?;
        let shared = Arc::new(Mutex::new(SharedAnim {
            expected_frames,
            next_expected_idx: 0,
            canvas_size: None,
            pending: BTreeMap::new(),
            background,
            writer: Some(writer),
            failed: None,
        }));
        let mut guard = self.inner.lock().unwrap();
        guard.next_id += 1;
        let anim_id = guard.next_id;
        guard.anims.insert(anim_id, AnimEntry { owner_session_id, anim: shared });
        Ok(anim_id)
    }

    pub(crate) fn push_frame(
        &self,
        anim_id: u64,
        frame_idx: u32,
        frame: ResolvedOwnedDiagram,
    ) -> Result<(), EngineError> {
        let entry = {
            let guard = self.inner.lock().unwrap();
            guard.anims.get(&anim_id).map(|e| Arc::clone(&e.anim))
        }
        .ok_or_else(|| EngineError::new("INVALID_ANIM_ID", format!("unknown or inactive anim_id {anim_id}")))?;

        let mut anim = entry.lock().unwrap();
        if let Some(err) = &anim.failed {
            return Err(err.clone());
        }
        if anim.writer.is_none() {
            return Err(EngineError::new("INVALID_ANIM_ID", format!("animation {anim_id} is no longer active")));
        }
        if frame_idx >= anim.expected_frames
            || frame_idx < anim.next_expected_idx
            || anim.pending.contains_key(&frame_idx)
        {
            return Err(EngineError::new(
                "FRAME_INDEX_MISMATCH",
                format!("unexpected or duplicate frame_idx {frame_idx} (next={})", anim.next_expected_idx),
            ));
        }
        check_admitted_canvas_size(&mut anim, frame_idx, frame.width_pt, frame.height_pt)?;
        anim.pending.insert(frame_idx, frame);
        flush_contiguous_frames(&mut anim)
    }

    fn take_owned(&self, anim_id: u64, session_id: u64) -> Result<Arc<Mutex<SharedAnim>>, EngineError> {
        let mut guard = self.inner.lock().unwrap();
        let owner = guard
            .anims
            .get(&anim_id)
            .map(|e| e.owner_session_id)
            .ok_or_else(|| EngineError::new("INVALID_ANIM_ID", format!("unknown or inactive anim_id {anim_id}")))?;
        if owner != session_id {
            return Err(EngineError::new(
                "ANIM_OWNER_MISMATCH",
                format!("animation {anim_id} is owned by another connection"),
            ));
        }
        Ok(guard.anims.remove(&anim_id).expect("verified anim entry").anim)
    }

    pub(crate) fn finish(&self, anim_id: u64, session_id: u64) -> Result<mathdraw_export::AnimReport, EngineError> {
        let entry = self.take_owned(anim_id, session_id)?;
        let mut anim = entry.lock().unwrap();
        if let Some(err) = anim.failed.clone() {
            return Err(err);
        }
        let writer = anim
            .writer
            .take()
            .ok_or_else(|| EngineError::new("INVALID_ANIM_ID", format!("animation {anim_id} already finalized")))?;
        writer.finish().map_err(mdva_err)
    }

    pub(crate) fn abort(&self, anim_id: u64, session_id: u64) -> Result<(), EngineError> {
        let entry = self.take_owned(anim_id, session_id)?;
        let mut anim = entry.lock().unwrap();
        anim.pending.clear();
        if let Some(writer) = anim.writer.take() {
            writer.abort();
        }
        Ok(())
    }

    pub(crate) fn abort_if_present(&self, anim_id: u64, session_id: u64) {
        let _ = self.abort(anim_id, session_id);
    }
}

fn flush_contiguous_frames(anim: &mut SharedAnim) -> Result<(), EngineError> {
    while let Some(frame) = anim.pending.get(&anim.next_expected_idx) {
        let idx = anim.next_expected_idx;
        let panels = borrow_viewport_panels(&frame.panels);
        let page = ResolvedPage {
            width_pt: frame.width_pt,
            height_pt: frame.height_pt,
            background: anim.background,
            panels: &panels,
        };
        let push_res = anim.writer.as_mut().expect("active writer").push_frame(idx, &page).map_err(mdva_err);
        if let Err(err) = push_res {
            anim.pending.clear();
            if let Some(writer) = anim.writer.take() {
                writer.abort();
            }
            anim.failed = Some(err.clone());
            return Err(err);
        }
        anim.pending.remove(&idx);
        anim.next_expected_idx += 1;
    }
    Ok(())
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
    registry: &AnimRegistry,
    ownership: &mut AnimOwnership,
) -> RpcResponse {
    if ownership.owned.is_some() {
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
    match registry.begin(ownership.session_id, path, spec) {
        Ok(anim_id) => {
            ownership.owned = Some(anim_id);
            RpcResponse::AnimSession { anim_id }
        }
        Err(error) => RpcResponse::Err { error },
    }
}

pub(super) fn finish_anim(anim_id: u64, registry: &AnimRegistry, ownership: &mut AnimOwnership) -> RpcResponse {
    let res = registry.finish(anim_id, ownership.session_id);
    if ownership.owned == Some(anim_id) {
        ownership.owned = None;
    }
    match res {
        Ok(report) => RpcResponse::AnimReport { report: report.into() },
        Err(error) => RpcResponse::Err { error },
    }
}

pub(super) fn abort_anim(anim_id: u64, registry: &AnimRegistry, ownership: &mut AnimOwnership) -> RpcResponse {
    let res = registry.abort(anim_id, ownership.session_id);
    if ownership.owned == Some(anim_id) {
        ownership.owned = None;
    }
    match res {
        Ok(()) => RpcResponse::Ok,
        Err(error) => RpcResponse::Err { error },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathdraw_export::{CoordMode, ExportPolicy, PlaybackMode};
    use tempfile::tempdir;

    fn test_spec(expected_frames: u32, export_policy: ExportPolicy) -> MdvaSpec {
        MdvaSpec {
            expected_frames,
            fps_num: 30,
            fps_den: 1,
            coord_mode: CoordMode::I32PlanarDelta,
            coord_scale: 16.0,
            playback_mode: PlaybackMode::Loop,
            export_policy,
            compress_frames: true,
            gop_size: 4,
            predictive_paths: true,
            page_background: ColorRgba::rgb(1.0, 1.0, 1.0),
        }
    }

    fn blank_frame(w: f32, h: f32) -> ResolvedOwnedDiagram {
        let scene = Arc::new(RenderedScene2D::empty((f64::from(w), f64::from(h))));
        ResolvedOwnedDiagram {
            width_pt: w,
            height_pt: h,
            panels: vec![OwnedPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene }],
        }
    }

    #[test]
    fn non_owner_cannot_abort_or_finish_another_connections_animation() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("owned.mdva");
        let registry = AnimRegistry::default();
        let mut owner = AnimOwnership::default();
        let worker = AnimOwnership::default();

        let anim_id =
            registry.begin(owner.session_id, path.to_str().unwrap(), test_spec(2, ExportPolicy::VectorOnly)).unwrap();
        owner.owned = Some(anim_id);

        assert_eq!(registry.abort(anim_id, worker.session_id).unwrap_err().code, "ANIM_OWNER_MISMATCH");
        assert_eq!(registry.finish(anim_id, worker.session_id).unwrap_err().code, "ANIM_OWNER_MISMATCH");
        assert_eq!(owner.owned, Some(anim_id));
        assert!(worker.owned.is_none());

        assert!(matches!(abort_anim(anim_id, &registry, &mut owner), RpcResponse::Ok));
        assert!(owner.owned.is_none());
    }

    #[test]
    fn out_of_order_size_mismatch_does_not_corrupt_next_expected_idx() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sizes.mdva");
        let registry = AnimRegistry::default();
        let owner = AnimOwnership::default();

        let anim_id =
            registry.begin(owner.session_id, path.to_str().unwrap(), test_spec(2, ExportPolicy::VectorOnly)).unwrap();
        registry.push_frame(anim_id, 1, blank_frame(24.0, 24.0)).unwrap();

        let err1 = registry.push_frame(anim_id, 0, blank_frame(12.0, 12.0)).unwrap_err();
        assert_eq!(err1.code, "CANVAS_SIZE_MISMATCH");
        let err2 = registry.push_frame(anim_id, 0, blank_frame(12.0, 12.0)).unwrap_err();
        assert_eq!(err2.code, "CANVAS_SIZE_MISMATCH");

        // Retrying frame 0 with matching dimensions succeeds and flushes both frames.
        registry.push_frame(anim_id, 0, blank_frame(24.0, 24.0)).unwrap();
        let report = registry.finish(anim_id, owner.session_id).unwrap();
        assert_eq!(report.frame_count, 2);
    }

    #[test]
    fn flush_stage_error_atomically_aborts_and_poisons_animation() {
        use mathdraw_core::{Overlay2DLayer, OverlayNode, ProjectedRaster2D, StampContent, StampedAsset2D};
        let dir = tempdir().unwrap();
        let path = dir.path().join("flush_err.mdva");
        let registry = AnimRegistry::default();
        let owner = AnimOwnership::default();

        let anim_id =
            registry.begin(owner.session_id, path.to_str().unwrap(), test_spec(2, ExportPolicy::VectorOnly)).unwrap();

        let mut bad_scene = RenderedScene2D::empty((24.0, 24.0));
        bad_scene.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::Stamp(StampedAsset2D {
            rect: [0.0, 0.0, 10.0, 10.0],
            content: StampContent::Raster(Box::new(ProjectedRaster2D {
                interpolate: false,
                bbox_min: glam::DVec2::ZERO,
                bbox_max: glam::DVec2::new(10.0, 10.0),
                width: 1,
                height: 1,
                rgb: Arc::from([255u8, 0, 0]),
                alpha: Arc::from([255u8]),
                clip_rings: vec![],
            })),
        })]));
        let bad_frame = ResolvedOwnedDiagram {
            width_pt: 24.0,
            height_pt: 24.0,
            panels: vec![OwnedPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: Arc::new(bad_scene) }],
        };

        // Queue frame 1 (contains disallowed raster) first, then push valid frame 0 to trigger flush.
        registry.push_frame(anim_id, 1, bad_frame).unwrap();
        let err = registry.push_frame(anim_id, 0, blank_frame(24.0, 24.0)).unwrap_err();
        assert_eq!(err.code, "DISALLOWED_RASTER");
        assert!(err.message.contains("frame 1"), "expected failing frame 1 in error: {}", err.message);

        // Subsequent finish must surface the failure rather than publishing a partial file.
        let finish_err = registry.finish(anim_id, owner.session_id).unwrap_err();
        assert_eq!(finish_err.code, "DISALLOWED_RASTER");
        assert!(!path.exists());
    }
}
