use super::*;
use crate::geometry::clip::mix;
use crate::geometry::edge::{EdgeKey, EdgeTable, ViewEdgeOrigin};
use crate::geometry::topology::TopologyMap;
use crate::mesh::MeshVertex;
use std::borrow::Cow;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ViewPoint {
    Vertex(u32),
    Cut(EdgeKey, bool),
}

fn view_point(src: &TriMesh3D, ids: [usize; 3], w: DVec3, cam: &CameraSpec) -> ViewPoint {
    let topo = ids.map(|i| src.topology_id(i));
    if let Some(k) = (0..3).find(|&k| w[k] == 1.0) {
        return ViewPoint::Vertex(topo[k]);
    }
    let k = (0..3).find(|&k| w[(k + 2) % 3] == 0.).expect("parallel clip planes intersect only source edges");
    let z = w.dot(DVec3::from_array(ids.map(|i| cam.camera_depth(src.vertices[i].pos))));
    ViewPoint::Cut(EdgeKey::new(topo[k], topo[(k + 1) % 3]), (z - cam.near_plane()).abs() < (z - cam.far_plane()).abs())
}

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
    let mut points = HashMap::new();
    let mut topology = Vec::new();
    let mut canonical = Vec::new();
    let mut edge_table = EdgeTable::new();
    for (index, ids) in sm.mesh.indices.iter().enumerate() {
        let pts = ids.map(|i| sm.mesh.vertices[i].pos);
        let mut fan = HashMap::new();
        cam.clip_triangle(pts, |weights| {
            let keys = weights.map(|w| view_point(&sm.mesh, *ids, w, cam));
            if keys[0] == keys[1] || keys[0] == keys[2] || keys[1] == keys[2] {
                return;
            }
            let mapped = keys.map(|key| {
                let next = points.len() as u32;
                *points.entry(key).or_insert(next)
            });

            let face = [0, 1, 2].map(|k| {
                *fan.entry(mapped[k]).or_insert_with(|| {
                    let tid = mapped[k] as usize;
                    let index = append(&mut mesh, &sm.mesh, *ids, weights[k]);
                    if tid == canonical.len() {
                        canonical.push(mesh.vertices[index].pos);
                    }
                    mesh.vertices[index].pos = canonical[tid];
                    topology.push(mapped[k]);
                    index
                })
            });
            mesh.indices.push(face);
            record_clipped_edges(&mut edge_table, &sm.mesh, *ids, mapped, keys, weights);
            if let (Some(dst), Some(src)) = (&mut mesh.grid_edges, &sm.mesh.grid_edges) {
                dst.push(clipped_mask(weights, src[index]));
            }
            if let (Some(dst), Some(src)) = (&mut mesh.face_sources, &sm.mesh.face_sources) {
                dst.push(src[index]);
            }
        });
    }
    mesh.topology = TopologyMap::Indexed(topology);
    mesh.edges = Some(edge_table);
    Cow::Owned(SceneMesh {
        mesh,
        material: sm.material.clone(),
        silhouette_stroke: sm.silhouette_stroke.clone(),
        hidden_silhouette_stroke: sm.hidden_silhouette_stroke.clone(),
    })
}

fn record_clipped_edges(
    dst: &mut EdgeTable,
    src: &TriMesh3D,
    ids: [usize; 3],
    mapped: [u32; 3],
    points: [ViewPoint; 3],
    w: [DVec3; 3],
) {
    for i in 0..3 {
        let key = EdgeKey::new(mapped[i], mapped[(i + 1) % 3]);
        let orig_k = (0..3).find(|&k| w[i][(k + 2) % 3] == 0.0 && w[(i + 1) % 3][(k + 2) % 3] == 0.0);
        if let Some(k) = orig_k {
            let orig_key = EdgeKey::new(src.topology_id(ids[k]), src.topology_id(ids[(k + 1) % 3]));
            let end = if src.topology_id(ids[k]) == orig_key.0 { (k + 1) % 3 } else { k };
            let t0 = w[i][end];
            let t1 = w[(i + 1) % 3][end];
            dst.insert_view_origin(key, ViewEdgeOrigin::Original { edge: orig_key, t_range: [t0.min(t1), t0.max(t1)] });
            if let Some(rec) = src.edges.as_ref().and_then(|t| t.get(orig_key)) {
                dst.insert(key, *rec);
            }
        } else {
            let origin = match (points[i], points[(i + 1) % 3]) {
                (ViewPoint::Cut(_, a), ViewPoint::Cut(_, b)) if a == b => ViewEdgeOrigin::ViewClip,
                _ => ViewEdgeOrigin::Triangulation,
            };
            dst.insert_view_origin(key, origin);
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

fn append(out: &mut TriMesh3D, src: &TriMesh3D, ids: [usize; 3], w: DVec3) -> usize {
    let v = ids.map(|i| src.vertices[i]);
    let base = out.vertices.len();

    out.vertices.push(MeshVertex {
        pos: mix(v.map(|v| v.pos), w),
        normal: mix(v.map(|v| v.normal), w).normalize_or_zero(),
        uv: v[0].uv * w.x + v[1].uv * w.y + v[2].uv * w.z,
    });
    if let (Some(cs), Some(colors)) = (&src.vertex_colors, &mut out.vertex_colors) {
        let rgb = ids.map(|i| DVec3::from_array(cs[i].map(f64::from)));
        colors.push(mix(rgb, w).as_vec3().to_array());
    }
    base
}

#[test]
fn unrelated_near_clip_preserves_square_adjacency() {
    let mesh = crate::parse_obj_bytes(
        b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 2 0 0\nv 3 0 0\nv 2 1 0\nf 1 2 3\nf 1 3 4\nf 5 6 7\n",
        Default::default(),
    )
    .unwrap();
    let mut sm = SceneMesh {
        mesh,
        material: MaterialSpec {
            base_color: ColorRgba::new(1., 1., 1., 1.),
            back_color: None,
            specular: 0.,
            shininess: 1.,
            crease_angle_deg: 32.,
            cel_bands: None,
            mesh_edge: None,
            transparency: crate::TransparencyMode::PerSheetGroup,
            shading: ShadingMode::Faceted,
        },
        silhouette_stroke: None,
        hidden_silhouette_stroke: None,
    };
    let cam = CameraSpec::orthographic_with_clip(DVec3::Z * 3., DVec3::ZERO, 5., 1., 10.);
    for z in [0., 2.5] {
        sm.mesh.vertices[6].pos.z = z;
        let view = clipped(&sm, &cam);
        let m = &view.mesh;
        let a = m.indices[0].map(|v| m.topology_id(v));
        let b = m.indices[1].map(|v| m.topology_id(v));
        assert_eq!(a.iter().filter(|id| b.contains(id)).count(), 2);
        assert!(m.validate().is_ok());
    }
}
