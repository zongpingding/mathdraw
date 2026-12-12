use mathdraw_core::Scene3D;
use serde_json::json;

fn pad4(buf: &mut Vec<u8>, byte: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(byte);
    }
}

fn push_f32_vec(buf: &mut Vec<u8>, vals: &[f32]) -> (usize, usize) {
    pad4(buf, 0);
    let offset = buf.len();
    for &v in vals {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    (offset, buf.len() - offset)
}

fn push_u32_vec(buf: &mut Vec<u8>, vals: &[u32]) -> (usize, usize) {
    pad4(buf, 0);
    let offset = buf.len();
    for &v in vals {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    (offset, buf.len() - offset)
}

struct GlbBuilder {
    bin: Vec<u8>,
    buffer_views: Vec<serde_json::Value>,
    accessors: Vec<serde_json::Value>,
    materials: Vec<serde_json::Value>,
    meshes: Vec<serde_json::Value>,
    nodes: Vec<serde_json::Value>,
}

impl GlbBuilder {
    fn new() -> Self {
        Self {
            bin: Vec::new(),
            buffer_views: Vec::new(),
            accessors: Vec::new(),
            materials: Vec::new(),
            meshes: Vec::new(),
            nodes: Vec::new(),
        }
    }

    fn append_mesh(&mut self, mesh_idx: usize, sm: &mathdraw_core::SceneMesh) {
        if sm.mesh.vertices.is_empty() || sm.mesh.indices.is_empty() {
            return;
        }
        let mut pos_data = Vec::with_capacity(sm.mesh.vertices.len() * 3);
        let mut nrm_data = Vec::with_capacity(sm.mesh.vertices.len() * 3);
        let mut min_p = [f32::INFINITY; 3];
        let mut max_p = [f32::NEG_INFINITY; 3];
        for v in &sm.mesh.vertices {
            let p = [v.pos.x as f32, v.pos.y as f32, v.pos.z as f32];
            for k in 0..3 {
                min_p[k] = min_p[k].min(p[k]);
                max_p[k] = max_p[k].max(p[k]);
            }
            pos_data.extend_from_slice(&p);
            let n = v.normal.normalize_or_zero();
            nrm_data.extend_from_slice(&[n.x as f32, n.y as f32, n.z as f32]);
        }
        let mut idx_data = Vec::with_capacity(sm.mesh.indices.len() * 3);
        for &[a, b, c] in &sm.mesh.indices {
            idx_data.extend_from_slice(&[a as u32, b as u32, c as u32]);
        }

        let (pos_off, pos_len) = push_f32_vec(&mut self.bin, &pos_data);
        let bv_pos = self.buffer_views.len();
        self.buffer_views.push(json!({ "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len, "target": 34962 }));
        let acc_pos = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv_pos, "componentType": 5126, "count": sm.mesh.vertices.len(),
            "type": "VEC3", "min": min_p, "max": max_p
        }));

        let (nrm_off, nrm_len) = push_f32_vec(&mut self.bin, &nrm_data);
        let bv_nrm = self.buffer_views.len();
        self.buffer_views.push(json!({ "buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len, "target": 34962 }));
        let acc_nrm = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv_nrm, "componentType": 5126, "count": sm.mesh.vertices.len(), "type": "VEC3"
        }));

        let (idx_off, idx_len) = push_u32_vec(&mut self.bin, &idx_data);
        let bv_idx = self.buffer_views.len();
        self.buffer_views.push(json!({ "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963 }));
        let acc_idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv_idx, "componentType": 5125, "count": idx_data.len(), "type": "SCALAR"
        }));

        let c = sm.material.base_color;
        let alpha_mode = if c.a < 0.999 { "BLEND" } else { "OPAQUE" };
        let mat_id = self.materials.len();
        self.materials.push(json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [c.r, c.g, c.b, c.a],
                "metallicFactor": 0.05,
                "roughnessFactor": (1.0 - sm.material.specular).clamp(0.15, 0.95)
            },
            "alphaMode": alpha_mode,
            "doubleSided": true
        }));

        let gltf_mesh_id = self.meshes.len();
        self.meshes.push(json!({
            "name": format!("mesh_{}", mesh_idx),
            "primitives": [{
                "attributes": { "POSITION": acc_pos, "NORMAL": acc_nrm },
                "indices": acc_idx,
                "material": mat_id
            }]
        }));
        self.nodes.push(json!({ "mesh": gltf_mesh_id }));
    }

    fn finish(mut self) -> Vec<u8> {
        pad4(&mut self.bin, 0);
        let node_indices: Vec<usize> = (0..self.nodes.len()).collect();
        let root = json!({
            "asset": { "version": "2.0", "generator": "MathDraw Phase 3" },
            "scene": 0,
            "scenes": [{ "nodes": node_indices }],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "accessors": self.accessors,
            "bufferViews": self.buffer_views,
            "buffers": [{ "byteLength": self.bin.len() }]
        });
        let mut json_bytes = serde_json::to_vec(&root).unwrap_or_default();
        pad4(&mut json_bytes, b' ');

        let total_len = 12 + 8 + json_bytes.len() + 8 + self.bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(&0x46546C67u32.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&self.bin);
        glb
    }
}

/// Exports a 3D scene as a standalone binary glTF 2.0 (.glb) file with positions,
/// smooth normals, triangle indices, and PBR baseColor / alphaMode materials.
pub fn write_scene_glb(scene: &Scene3D) -> Vec<u8> {
    let mut builder = GlbBuilder::new();
    for (mesh_idx, sm) in scene.meshes.iter().enumerate() {
        builder.append_mesh(mesh_idx, sm);
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use mathdraw_core::{CameraSpec, ColorRgba, LightingSpec, MaterialSpec, SceneMesh, ShadingMode, SphereSpec, TransparencyMode, TriMesh3D};

    #[test]
    fn glb_export_has_valid_header_and_json_chunk() {
        let sph = TriMesh3D::sphere(SphereSpec {
            center: DVec3::ZERO,
            radius: 1.0,
            u_segs: 12,
            v_segs: 8,
        });
        let scene = Scene3D {
            meshes: vec![SceneMesh {
                mesh: sph,
                material: MaterialSpec {
                    base_color: ColorRgba::rgb(0.4, 0.6, 0.8),
                    specular: 0.25,
                    shininess: 24.0,
                    crease_angle_deg: 32.0,
                    cel_bands: None,
                    mesh_edge: None,
                    transparency: TransparencyMode::PerSheetGroup,
                    shading: ShadingMode::Gouraud,
                },
                silhouette_stroke: None,
                hidden_silhouette_stroke: None,
            }],
            curves: Vec::new(),
            wrapped_polys: Vec::new(),
            wrapped_rasters: Vec::new(),
            labels: Vec::new(),
            markers_3d: Vec::new(),
            overlays_2d: Vec::new(),
            lighting: LightingSpec::default(),
            camera: CameraSpec::perspective(DVec3::new(3.0, 3.0, 3.0), DVec3::ZERO, 35.0),
            tuning: mathdraw_core::TuningSpec::default(),
        };
        let bytes = write_scene_glb(&scene);
        assert_eq!(&bytes[0..4], b"glTF");
        assert!(bytes.len() > 200);
    }
}
