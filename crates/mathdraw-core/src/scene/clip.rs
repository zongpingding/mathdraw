use super::*;
use crate::geometry::clip::mix;
use crate::geometry::edge::{EdgeKey, EdgeTable, ViewEdgeOrigin};
use crate::mesh::MeshVertex;
use std::borrow::Cow;

/// Preserve shared geometry on the common path where the whole object is in range.
pub(crate) fn clipped<'a>(sm: &'a SceneMesh, cam: &CameraSpec) -> Cow<'a, SceneMesh> {
    let view = cam.view_matrix();
    let inside = |v: &MeshVertex| {
        let d = -view.transform_point3(v.pos).z;
        d >= cam.near_plane() && d <= cam.far_plane()
    };
    if sm.mesh.vertices.iter().all(inside) {
        return Cow::Borrowed(sm);
    }
    let mut mesh = TriMesh3D::new();
    mesh.vertex_colors = sm.mesh.vertex_colors.as_ref().map(|_| Vec::new());
    mesh.grid_edges = sm.mesh.grid_edges.as_ref().map(|_| Vec::new());
    mesh.surfaces = sm.mesh.surfaces.clone();
    mesh.face_sources = sm.mesh.face_sources.as_ref().map(|_| Vec::new());
    let mut edge_table = EdgeTable::new();
    for (index, ids) in sm.mesh.indices.iter().enumerate() {
        let pts = ids.map(|i| sm.mesh.vertices[i].pos);
        cam.clip_triangle(pts, |weights| {
            let base = mesh.vertices.len();
            append(&mut mesh, &sm.mesh, *ids, weights);
            record_clipped_edges(&mut edge_table, &sm.mesh, *ids, base, weights);
            if let (Some(dst), Some(src)) = (&mut mesh.grid_edges, &sm.mesh.grid_edges) {
                dst.push(clipped_mask(weights, src[index]));
            }
            if let (Some(dst), Some(src)) = (&mut mesh.face_sources, &sm.mesh.face_sources) {
                dst.push(src[index]);
            }
        });
    }
    mesh.edges = Some(edge_table);
    Cow::Owned(SceneMesh {
        mesh,
        material: sm.material.clone(),
        silhouette_stroke: sm.silhouette_stroke.clone(),
        hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
    })
}

fn record_clipped_edges(dst: &mut EdgeTable, src: &TriMesh3D, ids: [usize; 3], base: usize, w: [DVec3; 3]) {
    for i in 0..3 {
        let key = EdgeKey::new((base + i) as u32, (base + (i + 1) % 3) as u32);
        let orig_k = (0..3).find(|&k| w[i][(k + 2) % 3] == 0.0 && w[(i + 1) % 3][(k + 2) % 3] == 0.0);
        if let Some(k) = orig_k {
            let orig_key = EdgeKey::new(src.topo_of(ids[k]), src.topo_of(ids[(k + 1) % 3]));
            let t0 = w[i][(k + 1) % 3];
            let t1 = w[(i + 1) % 3][(k + 1) % 3];
            dst.insert_view_origin(key, ViewEdgeOrigin::Original { edge: orig_key, t_range: [t0.min(t1), t0.max(t1)] });
            if let Some(rec) = src.edges.as_ref().and_then(|t| t.get(orig_key)) {
                dst.insert(key, *rec);
            }
        } else {
            dst.insert_view_origin(key, ViewEdgeOrigin::ViewClip);
        }
    }
}

// On an original edge the barycentric weight of the opposite vertex is zero.
fn clipped_mask(w: [DVec3; 3], mask: u8) -> u8 {
    let mut result = 0;
    for i in 0..3 {
        for k in 0..3 {
            if mask & (1 << k) != 0 && w[i][(k + 2) % 3] == 0. && w[(i + 1) % 3][(k + 2) % 3] == 0. {
                result |= 1 << i;
            }
        }
    }
    result
}

#[test]
fn clipped_grid_rejects_clip_seam_and_fan_diagonal() {
    let mid = (DVec3::X + DVec3::Y) * 0.5;
    let cut = (DVec3::X + DVec3::Z) * 0.5;
    assert_eq!(clipped_mask([mid, DVec3::Y, DVec3::Z], 7), 3);
    assert_eq!(clipped_mask([mid, DVec3::Z, cut], 7), 2);
    assert_eq!(clipped_mask([mid, DVec3::Z, cut], 3), 0);
}

fn append(out: &mut TriMesh3D, src: &TriMesh3D, ids: [usize; 3], weights: [DVec3; 3]) {
    let v = ids.map(|i| src.vertices[i]);
    let base = out.vertices.len();
    for w in weights {
        out.vertices.push(MeshVertex {
            pos: mix(v.map(|v| v.pos), w),
            normal: mix(v.map(|v| v.normal), w).normalize_or_zero(),
            uv: v[0].uv * w.x + v[1].uv * w.y + v[2].uv * w.z,
        });
        if let (Some(cs), Some(colors)) = (&src.vertex_colors, &mut out.vertex_colors) {
            let rgb = ids.map(|i| DVec3::from_array(cs[i].map(f64::from)));
            colors.push(mix(rgb, w).as_vec3().to_array());
        }
    }
    out.indices.push([base, base + 1, base + 2]);
}
