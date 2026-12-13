use crate::cache::DaemonCache;
use crate::protocol::{
    CameraRef, CurveMarkerRef, EngineError, Marker3DRef, MarkerKindRef, Overlay2DLayerRef, Scene3DRef,
};
use glam::{DVec2, DVec3};
use mathdraw_core::{
    Asset2D, CameraSpec, Curve3D, CurveMarker, GeomHandle, Label3D, LightingSpec, Marker3D, MarkerKind, Overlay2DLayer,
    Scene3D, SceneMesh, SceneWrappedPoly, StampedAsset2D, WrappedAsset3D,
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
    let markers = scene.curves.iter().flat_map(|c| &c.markers).filter_map(|m| match m.kind {
        crate::protocol::MarkerKindRef::ScreenAsset { asset, .. } => Some(asset),
        _ => None,
    });
    let assets = scene
        .labels
        .iter()
        .map(|l| l.asset)
        .chain(scene.markers_3d.iter().map(|m| m.asset))
        .chain(scene.overlays_2d.iter().flat_map(|l| l.stamps.iter().map(|s| s.asset)))
        .chain(markers);
    for h in scene.wrapped_polys.iter().copied().chain(assets) {
        let hash = cache.content_hash_of(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "missing scene asset"))?;
        cache.pin_handle(h, pins);
        inputs.hashes.push(hash);
    }
    Ok(inputs)
}

pub(super) fn build_scene_from_ref(
    scene_ref: &Scene3DRef,
    cache: &mut DaemonCache,
    handles: Vec<GeomHandle>,
) -> Result<Scene3D, EngineError> {
    let mut meshes = Vec::with_capacity(handles.len());
    for (sm, h) in scene_ref.meshes.iter().zip(handles) {
        let base_mesh =
            cache.get_mesh(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "scene mesh handle missing"))?;
        let delta = DVec3::from_array(sm.translate);
        let mesh = if delta.length_squared() > 0.0 { base_mesh.translate(delta) } else { base_mesh.clone() };
        meshes.push(SceneMesh {
            mesh,
            material: sm.material.clone(),
            silhouette_stroke: sm.silhouette_stroke.clone(),
            hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
        });
    }

    let mut wrapped_polys = Vec::with_capacity(scene_ref.wrapped_polys.len());
    let mut wrapped_rasters = Vec::new();
    for &wh in &scene_ref.wrapped_polys {
        if let Some(poly) = cache.get_wrapped(wh).cloned() {
            wrapped_polys.push(SceneWrappedPoly { poly });
        } else if let Some(wa) = cache.get_wrapped_asset(wh).cloned() {
            match wa {
                WrappedAsset3D::Polys(ps) => {
                    wrapped_polys.extend(ps.into_iter().map(|poly| SceneWrappedPoly { poly }));
                }
                WrappedAsset3D::Raster(r) => wrapped_rasters.push(r),
            }
        } else {
            return Err(EngineError::new("INVALID_HANDLE", "handle is not a wrapped poly or asset"));
        }
    }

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

    let scene = assemble_scene_3d(scene_ref, meshes, wrapped_polys, wrapped_rasters, labels, cache);
    Ok(scene)
}

fn assemble_scene_3d(
    scene_ref: &Scene3DRef,
    meshes: Vec<SceneMesh>,
    wrapped_polys: Vec<SceneWrappedPoly>,
    wrapped_rasters: Vec<mathdraw_core::WrappedRaster3D>,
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
            vertex_colors: c.vertex_colors.clone(),
            markers: resolve_curve_markers(&c.markers, cache),
        })
        .collect();
    Scene3D {
        meshes,
        curves,
        wrapped_polys,
        wrapped_rasters,
        labels,
        markers_3d: resolve_markers_3d(&scene_ref.markers_3d, cache),
        overlays_2d: scene_ref.overlays_2d.iter().map(|l| resolve_overlay_layer(l, cache)).collect(),
        lighting: LightingSpec {
            dir: DVec3::from_array(scene_ref.lighting.dir).normalize_or_zero(),
            ambient: scene_ref.lighting.ambient,
            diffuse: scene_ref.lighting.diffuse,
        },
        camera: resolve_camera(&scene_ref.camera),
        tuning: scene_ref.tuning,
    }
}

pub(super) fn resolve_overlay_layer(layer_ref: &Overlay2DLayerRef, cache: &mut DaemonCache) -> Overlay2DLayer {
    let mut stamped_assets = Vec::new();
    for st in &layer_ref.stamps {
        if let Some(Asset2D::Vector { shapes, .. }) = cache.get_asset(st.asset) {
            let mut cloned = shapes.clone();
            for sh in &mut cloned {
                sh.fill = sh.fill.map(|v| st.color_override.unwrap_or(v));
            }
            stamped_assets.push(StampedAsset2D {
                x_pt: st.x_pt,
                y_pt: st.y_pt,
                width_pt: st.width_pt,
                height_pt: st.height_pt,
                shapes: cloned,
            });
        }
    }
    Overlay2DLayer { clip_cmds: layer_ref.clip_cmds.clone(), items: layer_ref.items.clone(), stamped_assets }
}

pub(super) fn resolve_curve_markers(markers: &[CurveMarkerRef], cache: &mut DaemonCache) -> Vec<CurveMarker> {
    let mut out = Vec::new();
    for m in markers {
        match &m.kind {
            MarkerKindRef::ScreenAsset { asset, width_pt, height_pt, color } => {
                if let Some(a) = cache.get_asset(*asset) {
                    out.push(CurveMarker {
                        position: m.position,
                        kind: MarkerKind::ScreenAsset {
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
