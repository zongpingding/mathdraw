use crate::cache::DaemonCache;
use crate::protocol::*;
use glam::{DMat3, DMat4, DVec3, DVec4};
use mathdraw_core::{AffinePlacement, GeomHandle, GeomInput, MaterialSpec, MeshEdge, WorldTolerance};
use std::collections::HashSet;
use std::mem::size_of;

use super::render::measure_nodes;
use super::scene::{build_scene_from_nodes, scene_inputs, validate_node};

pub(crate) struct PreparedScene {
    scene: Scene3DRef,
    meshes: Vec<GeomHandle>,
    nodes: Vec<u64>,
    pub(crate) dependencies: HashSet<GeomHandle>,
}

fn heap<T>(v: &Vec<T>) -> usize {
    v.capacity() * size_of::<T>()
}

fn material_bytes(m: &MaterialSpec) -> usize {
    match &m.mesh_edge {
        Some(MeshEdge::TriangleEdges(s) | MeshEdge::ParameterGrid(s)) => heap(&s.dash_pt),
        None => 0,
    }
}

fn scene_bytes(scene: &Scene3DRef) -> usize {
    let mesh_styles = scene
        .meshes
        .iter()
        .map(|m| {
            material_bytes(&m.material)
                + m.silhouette_stroke.as_ref().map_or(0, |s| heap(&s.dash_pt))
                + m.hidden_silhouette_stroke.as_ref().map_or(0, |s| heap(&s.dash_pt))
        })
        .sum::<usize>();
    let curves = scene
        .curves
        .iter()
        .map(|c| {
            heap(&c.points)
                + heap(&c.markers)
                + c.vertex_colors.as_ref().map_or(0, heap)
                + heap(&c.visible_stroke.dash_pt)
                + c.hidden_stroke.as_ref().map_or(0, |s| heap(&s.dash_pt))
        })
        .sum::<usize>();
    fn overlay_ref_heap(l: &crate::protocol::Overlay2DLayerRef) -> usize {
        heap(&l.nodes)
            + l.clip_cmds.as_ref().map_or(0, heap)
            + l.nodes
                .iter()
                .map(|n| match n {
                    crate::protocol::OverlayNodeRef::Path { item } => {
                        heap(&item.cmds) + item.stroke.as_ref().map_or(0, |s| heap(&s.dash_pt))
                    }
                    crate::protocol::OverlayNodeRef::Stamp { .. } => 0,
                    crate::protocol::OverlayNodeRef::Group { layer } => overlay_ref_heap(layer),
                })
                .sum::<usize>()
    }
    let overlays = scene.overlays_2d.iter().map(overlay_ref_heap).sum::<usize>();
    heap(&scene.meshes)
        + mesh_styles
        + heap(&scene.curves)
        + curves
        + heap(&scene.decals)
        + heap(&scene.labels)
        + heap(&scene.markers_3d)
        + heap(&scene.overlays_2d)
        + overlays
}

fn validate_transform(transform: [f64; 16]) -> Result<(), EngineError> {
    let mat = DMat4::from_cols_array(&transform);
    if mat.row(3) != DVec4::W {
        return Err(EngineError::new("INVALID_TRANSFORM", "expected an affine matrix"));
    }
    AffinePlacement::from_mat4(mat).map(|_| ()).map_err(|e| EngineError::new("INVALID_TRANSFORM", e.to_string()))
}

fn validate_rigid(transform: [f64; 16]) -> Result<(), EngineError> {
    validate_transform(transform)?;
    let mat = DMat3::from_mat4(DMat4::from_cols_array(&transform));
    let error = (mat.transpose() * mat - DMat3::IDENTITY).to_cols_array().into_iter().map(f64::abs).fold(0., f64::max);
    if error > WorldTolerance::RIGID_POSE_EPS || mat.determinant() <= 0. {
        return Err(EngineError::new("INVALID_TRANSFORM", "frame pose must be a rotation and translation"));
    }
    Ok(())
}

fn validate_material(m: &MaterialSpec) -> Result<(), EngineError> {
    let valid_color = |c: mathdraw_core::ColorRgba| [c.r, c.g, c.b, c.a].into_iter().all(f32::is_finite);
    if !valid_color(m.base_color)
        || !m.back_color.is_none_or(valid_color)
        || !m.specular.is_finite()
        || !m.shininess.is_finite()
        || !(0. ..=180.).contains(&m.crease_angle_deg)
    {
        return Err(EngineError::new(
            "INVALID_MATERIAL",
            "expected finite material parameters and a crease angle in [0, 180]",
        ));
    }
    Ok(())
}

fn resolve_base(
    scene: &mut Scene3DRef,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<Vec<GeomHandle>, EngineError> {
    let inputs = scene_inputs(scene, cache, pins)?;
    for (node, &h) in scene.meshes.iter_mut().zip(&inputs.meshes) {
        let mesh = cache.peek_mesh(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "expected a mesh"))?;
        mesh.validate().map_err(|e| EngineError::new("INVALID_MESH", e.to_string()))?;
        validate_transform(node.transform)?;
        validate_material(&node.material)?;
        validate_node(node, mesh)?;
        node.target = GeomInput::Handle(h);
    }
    Ok(inputs.meshes)
}

pub(super) fn prepare(mut scene: Scene3DRef, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    let mut dependencies = HashSet::new();
    let meshes = match resolve_base(&mut scene, cache, &mut dependencies) {
        Ok(meshes) => meshes,
        Err(error) => {
            cache.unpin_session(&mut dependencies);
            return RpcResponse::Err { error };
        }
    };
    let nodes: Vec<_> = meshes.iter().map(|_| cache.fresh_id().0).collect();
    let bytes = size_of::<PreparedScene>()
        + scene_bytes(&scene)
        + heap(&nodes)
        + heap(&meshes)
        + dependencies.capacity() * (size_of::<GeomHandle>() + size_of::<u8>());
    match cache.insert_prepared(PreparedScene { scene, meshes, nodes: nodes.clone(), dependencies }, bytes, pins) {
        Ok(handle) => RpcResponse::Prepared { handle, nodes },
        Err(error) => RpcResponse::Err { error },
    }
}

impl PreparedScene {
    fn frame(&self, updates: &[NodeUpdateRef], cache: &DaemonCache) -> Result<Vec<SceneMeshRef>, EngineError> {
        let mut nodes = self.scene.meshes.clone();
        let mut seen = HashSet::new();
        for update in updates {
            let index = self
                .nodes
                .binary_search(&update.node)
                .map_err(|_| EngineError::new("INVALID_NODE", "node does not belong to the prepared scene"))?;
            if !seen.insert(index) {
                return Err(EngineError::new("INVALID_NODE", "duplicate node update"));
            }
            let node = &mut nodes[index];
            if let Some(transform) = update.transform {
                validate_rigid(transform)?;
                node.transform = transform;
            }
            if let Some(material) = &update.material {
                validate_material(material)?;
                node.material = material.clone();
            }
            let mesh = cache
                .peek_mesh(self.meshes[index])
                .ok_or_else(|| EngineError::new("INVALID_HANDLE", "missing prepared mesh"))?;
            validate_node(node, mesh)?;
        }
        Ok(nodes)
    }
}

fn validate_view(camera: CameraRef, vp: [f64; 2]) -> Result<(), EngineError> {
    if !vp.into_iter().all(|x| x.is_finite() && x > 0.) {
        return Err(EngineError::new("INVALID_VIEWPORT", "expected positive finite viewport"));
    }
    let direction = DVec3::from_array(camera.eye) - DVec3::from_array(camera.target);
    let near = camera.near.unwrap_or(0.05);
    let far = camera.far.unwrap_or(500.);
    let projection_ok = camera.ortho_half_height.map_or_else(
        || camera.fov_y_deg.is_finite() && camera.fov_y_deg > 0. && camera.fov_y_deg < 180. && near > 0.,
        |h| h.is_finite() && h > 0.,
    );
    if direction.try_normalize().is_none() || !projection_ok || !near.is_finite() || !far.is_finite() || near >= far {
        return Err(EngineError::new("INVALID_CAMERA", "expected finite camera, projection and ordered clip planes"));
    }
    Ok(())
}

fn frame(
    h: GeomHandle,
    updates: &[NodeUpdateRef],
    cache: &DaemonCache,
) -> Result<(std::sync::Arc<PreparedScene>, Vec<SceneMeshRef>), EngineError> {
    let prepared = cache.prepared(h).ok_or_else(|| EngineError::new("INVALID_HANDLE", "expected a prepared scene"))?;
    let nodes = prepared.frame(updates, cache)?;
    Ok((prepared, nodes))
}

fn render_frame(
    h: GeomHandle,
    updates: &[NodeUpdateRef],
    view: &ViewSpecRef,
    vp: [f64; 2],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<Diagram2DRef, EngineError> {
    validate_view(view.camera, vp)?;
    if view.render.fog.is_some_and(|f| !f.valid()) {
        return Err(EngineError::new("INVALID_FOG", "expected finite ordered depths or nonnegative density"));
    }
    let (prepared, nodes) = frame(h, updates, cache)?;
    let scene = build_scene_from_nodes(&prepared.scene, &nodes, Some(view), cache, &prepared.meshes)?;
    let panel = scene
        .render_with((vp[0], vp[1]), view.render)
        .map_err(|e| EngineError::new("INVALID_TRANSFORM", e.to_string()))?;
    let h = cache.insert_frame_panel(panel, pins)?;
    Ok(Diagram2DRef::Panel { id: h.0, width_pt: vp[0], height_pt: vp[1] })
}

pub(super) fn render(
    h: GeomHandle,
    updates: &[NodeUpdateRef],
    view: &ViewSpecRef,
    vp: [f64; 2],
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> RpcResponse {
    match render_frame(h, updates, view, vp, cache, pins) {
        Ok(diagram) => RpcResponse::Diagram { diagram },
        Err(error) => RpcResponse::Err { error },
    }
}

pub(super) fn measure(
    h: GeomHandle,
    updates: &[NodeUpdateRef],
    camera: CameraRef,
    vp: [f64; 2],
    cache: &mut DaemonCache,
) -> RpcResponse {
    match validate_view(camera, vp).and_then(|()| frame(h, updates, cache)) {
        Ok((p, nodes)) => measure_nodes(camera, vp, &p.scene, &nodes, &p.meshes, cache),
        Err(error) => RpcResponse::Err { error },
    }
}

#[cfg(test)]
mod tests;
