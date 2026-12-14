use super::*;
use crate::geometry::clip::mix;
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
    for ids in &sm.mesh.indices {
        let pts = ids.map(|i| sm.mesh.vertices[i].pos);
        cam.clip_triangle(pts, |weights| append(&mut mesh, &sm.mesh, *ids, weights));
    }
    mesh.host = sm.mesh.host.clone();
    Cow::Owned(SceneMesh {
        mesh,
        material: sm.material.clone(),
        silhouette_stroke: sm.silhouette_stroke.clone(),
        hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
    })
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
