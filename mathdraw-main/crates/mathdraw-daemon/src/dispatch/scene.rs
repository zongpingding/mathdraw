use crate::cache::DaemonCache;
use crate::protocol::{
    CameraRef, CurveMarkerRef, EngineError, Marker3DRef, MarkerKindRef, Overlay2DLayerRef, OverlayNodeRef, Scene3DRef,
    SceneMeshRef, ViewSpecRef,
};
use glam::{DMat4, DVec2, DVec3, DVec4};
use mathdraw_core::{
    CameraSpec, Curve3D, CurveMarker, GeomHandle, Label3D, LightingSpec, Marker3D, MarkerKind, Overlay2DLayer,
    OverlayNode, Scene3D, SceneMesh, StampedAsset2D, TriMesh3D, TuningSpec,
};
use std::collections::HashSet;

use super::geometry::resolve_geom_input;

pub(super) struct SceneInputs {
    pub(super) meshes: Vec<GeomHandle>,
    pub(super) hashes: Vec<u64>,
}

pub(super) fn scene_inputs(
    scene: &Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<SceneInputs, EngineError> {
    let mut inputs = SceneInputs { meshes: Vec::new(), hashes: Vec::new() };
    for sm in &scene.meshes {
        let (h, hash) = resolve_geom_input(&sm.target, cache, pins)?;
        inputs.meshes.push(h);
        inputs.hashes.push(hash);
    }
    for h in scene_assets(scene) {
        if cache.asset_ref(h).is_none() {
            return Err(EngineError::new("INVALID_HANDLE", "expected scene asset"));
        }
        pin_dependency(h, cache, pins, &mut inputs.hashes)?;
    }
    for &h in &scene.decals {
        if cache.get_wrapped_asset(h).is_none() {
            return Err(EngineError::new("INVALID_HANDLE", "expected scene decal"));
        }
        pin_dependency(h, cache, pins, &mut inputs.hashes)?;
    }
    Ok(inputs)
}

fn pin_dependency(
    h: GeomHandle,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    hashes: &mut Vec<u64>,
) -> Result<(), EngineError> {
    let hash = cache.content_hash_of(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "missing scene resource"))?;
    cache.pin_handle(h, pins);
    hashes.push(hash);
    Ok(())
}

fn scene_assets(scene: &Scene3DRef) -> impl Iterator<Item = GeomHandle> + '_ {
    let markers = scene.curves.iter().flat_map(|c| &c.markers).filter_map(|m| match m.kind {
        crate::protocol::MarkerKindRef::ScreenAsset { asset, .. } => Some(asset),
        _ => None,
    });
    let mut overlay_assets = Vec::new();
    for l in &scene.overlays_2d {
        collect_overlay_asset_handles(l, &mut overlay_assets);
    }
    scene
        .labels
        .iter()
        .map(|l| l.asset)
        .chain(scene.markers_3d.iter().map(|m| m.asset))
        .chain(overlay_assets)
        .chain(markers)
}

fn transform_mesh_node(base_mesh: &TriMesh3D, raw: &[f64; 16]) -> Result<TriMesh3D, EngineError> {
    if *raw == DMat4::IDENTITY.to_cols_array() {
        return Ok(base_mesh.clone());
    }
    let mat = DMat4::from_cols_array(raw);
    if !mat.inverse().is_finite() || mat.row(3) != DVec4::W {
        return Err(EngineError::new("INVALID_TRANSFORM", "expected an invertible affine matrix"));
    }
    base_mesh.transform_affine(mat).map_err(|e| EngineError::new("INVALID_TRANSFORM", e.to_string()))
}

pub(super) fn build_scene_from_ref(
    scene_ref: &Scene3DRef,
    view_ref: Option<&ViewSpecRef>,
    cache: &mut DaemonCache,
    handles: Vec<GeomHandle>,
) -> Result<Scene3D, EngineError> {
    build_scene_from_nodes(scene_ref, &scene_ref.meshes, view_ref, cache, &handles)
}

pub(super) fn validate_node(sm: &SceneMeshRef, base_mesh: &TriMesh3D) -> Result<(), EngineError> {
    let mat = &sm.material;
    if !(0.0..=1.0).contains(&mat.base_color.a) {
        return Err(EngineError::new("INVALID_OPACITY", "material alpha must be in [0,1]"));
    }
    if mat.back_color.is_some_and(|back| back.a != mat.base_color.a) {
        return Err(EngineError::new("INVALID_OPACITY", "both sides must share one opacity"));
    }
    if base_mesh.grid_edges.is_none() && matches!(mat.mesh_edge, Some(mathdraw_core::MeshEdge::ParameterGrid(_))) {
        return Err(EngineError::new("MISSING_GRID", "missing original parameter grid topology"));
    }
    Ok(())
}

pub(super) fn build_scene_from_nodes(
    scene_ref: &Scene3DRef,
    nodes: &[SceneMeshRef],
    view_ref: Option<&ViewSpecRef>,
    cache: &mut DaemonCache,
    handles: &[GeomHandle],
) -> Result<Scene3D, EngineError> {
    let mut meshes = Vec::with_capacity(handles.len());
    for (sm, &h) in nodes.iter().zip(handles) {
        let base_mesh =
            cache.get_mesh(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "scene mesh handle missing"))?;
        validate_node(sm, base_mesh)?;
        let mesh = transform_mesh_node(base_mesh, &sm.transform)?;
        meshes.push(SceneMesh {
            mesh,
            material: sm.material.clone(),
            silhouette_stroke: sm.silhouette_stroke.clone(),
            hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
        });
    }

    let decals = scene_ref
        .decals
        .iter()
        .map(|h| {
            cache.get_wrapped_asset(*h).cloned().ok_or_else(|| EngineError::new("INVALID_HANDLE", "expected decal"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut labels = Vec::with_capacity(scene_ref.labels.len());
    for lr in &scene_ref.labels {
        let asset = cache
            .get_asset(lr.asset)
            .ok_or_else(|| EngineError::new("INVALID_HANDLE", "handle is not an Asset2D"))?
            .clone();
        labels.push(Label3D {
            anchor: DVec3::from_array(lr.anchor),
            offset_pt: DVec2::from_array(lr.offset_pt),
            width_pt: lr.width_pt,
            height_pt: lr.height_pt,
            asset,
            color_override: lr.color_override,
        });
    }

    Ok(assemble_scene_3d(scene_ref, view_ref, meshes, decals, labels, cache))
}

fn assemble_scene_3d(
    scene_ref: &Scene3DRef,
    view_ref: Option<&ViewSpecRef>,
    meshes: Vec<SceneMesh>,
    decals: Vec<std::sync::Arc<mathdraw_core::Decal>>,
    labels: Vec<Label3D>,
    cache: &mut DaemonCache,
) -> Scene3D {
    let curves = scene_ref
        .curves
        .iter()
        .map(|c| Curve3D {
            points: c.points.iter().map(|p| DVec3::from_array(*p)).collect(),
            visible_stroke: c.visible_stroke.clone(),
            hidden_stroke: c.hidden_stroke.clone(),
            engineering_lines: c.engineering_lines,
            vertex_colors: c.vertex_colors.clone(),
            markers: resolve_curve_markers(&c.markers, cache),
        })
        .collect();
    let (lighting, camera, tuning) = match view_ref {
        Some(v) => (
            LightingSpec {
                dir: DVec3::from_array(v.lighting.dir).normalize_or_zero(),
                ambient: v.lighting.ambient,
                diffuse: v.lighting.diffuse,
            },
            resolve_camera(&v.camera),
            v.tuning.unwrap_or_default(),
        ),
        None => (
            LightingSpec { dir: DVec3::Z, ambient: 0.3, diffuse: 0.7 },
            CameraSpec::perspective_with_clip(DVec3::new(0.0, 0.0, 5.0), DVec3::ZERO, 45.0, 0.05, 500.0),
            TuningSpec::default(),
        ),
    };
    Scene3D {
        meshes,
        curves,
        decals,
        labels,
        markers_3d: resolve_markers_3d(&scene_ref.markers_3d, cache),
        overlays_2d: scene_ref.overlays_2d.iter().map(|l| resolve_overlay_layer(l, cache)).collect(),
        lighting,
        camera,
        tuning,
    }
}

pub(super) fn collect_overlay_asset_handles(layer: &Overlay2DLayerRef, out: &mut Vec<GeomHandle>) {
    for node in &layer.nodes {
        match node {
            OverlayNodeRef::Path { .. } => {}
            OverlayNodeRef::Stamp { stamp } => out.push(stamp.asset),
            OverlayNodeRef::Group { layer: child } => collect_overlay_asset_handles(child, out),
        }
    }
}

pub(super) fn resolve_overlay_layer(layer_ref: &Overlay2DLayerRef, cache: &mut DaemonCache) -> Overlay2DLayer {
    let mut nodes = Vec::with_capacity(layer_ref.nodes.len());
    for node in &layer_ref.nodes {
        match node {
            OverlayNodeRef::Path { item } => nodes.push(OverlayNode::Path(item.clone())),
            OverlayNodeRef::Stamp { stamp: st } => {
                if let Some(asset) = cache.get_asset(st.asset) {
                    let resolved = StampedAsset2D::from_asset(
                        asset,
                        [st.x_pt, st.y_pt, st.width_pt, st.height_pt],
                        st.color_override,
                    );
                    nodes.push(OverlayNode::Stamp(resolved));
                }
            }
            OverlayNodeRef::Group { layer: child } => {
                nodes.push(OverlayNode::Group(resolve_overlay_layer(child, cache)));
            }
        }
    }
    Overlay2DLayer {
        clip_cmds: layer_ref.clip_cmds.clone(),
        clip_rule: layer_ref.clip_rule,
        opacity: layer_ref.opacity,
        nodes,
    }
}

pub(super) fn resolve_curve_markers(markers: &[CurveMarkerRef], cache: &mut DaemonCache) -> Vec<CurveMarker> {
    let mut out = Vec::new();
    for m in markers {
        match &m.kind {
            MarkerKindRef::ScreenAsset { tip, asset, width_pt, height_pt, color } => {
                if let Some(a) = cache.get_asset(*asset) {
                    out.push(CurveMarker {
                        position: m.position,
                        kind: MarkerKind::ScreenAsset {
                            tip: *tip,
                            asset: a.clone(),
                            width_pt: *width_pt,
                            height_pt: *height_pt,
                            color: *color,
                        },
                    });
                }
            }
            MarkerKindRef::Cone3D { radius, length, color, align } => {
                let core_align = match align {
                    crate::protocol::ConeAlignRef::Chord => mathdraw_core::markers::ConeAlign::Chord,
                    crate::protocol::ConeAlignRef::BaseTangent => mathdraw_core::markers::ConeAlign::BaseTangent,
                };
                out.push(CurveMarker {
                    position: m.position,
                    kind: MarkerKind::Cone3D { radius: *radius, length: *length, color: *color, align: core_align },
                });
            }
        }
    }
    out
}

fn resolve_markers_3d(markers: &[Marker3DRef], cache: &mut DaemonCache) -> Vec<Marker3D> {
    let mut out = Vec::new();
    for m in markers {
        if let Some(a) = cache.get_asset(m.asset) {
            out.push(Marker3D {
                position: DVec3::from_array(m.position),
                asset: a.clone(),
                width_pt: m.width_pt,
                height_pt: m.height_pt,
                color: m.color,
                depth_test: m.depth_test,
            });
        }
    }
    out
}

pub(super) fn resolve_camera(camera: &CameraRef) -> CameraSpec {
    let eye = DVec3::from_array(camera.eye);
    let target = DVec3::from_array(camera.target);
    let near = camera.near.unwrap_or(0.05);
    let far = camera.far.unwrap_or(500.0);
    match camera.ortho_half_height {
        Some(hh) => CameraSpec::orthographic_with_clip(eye, target, hh, near, far),
        None => CameraSpec::perspective_with_clip(eye, target, camera.fov_y_deg, near, far),
    }
}
