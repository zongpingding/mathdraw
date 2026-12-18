use crate::geometry::edge::{EdgeConstraint, EdgeKey, EdgeReconstruction, EdgeRecord, EdgeRole, EdgeTable};
use crate::geometry::topology::TopologyMap;
use crate::surface::{FaceSource, SurfaceGeometry, SurfaceInstance};
use crate::tolerance::WorldTolerance;
use crate::types::RingAxis;
use crate::{CylinderSpec, MeshVertex, TriMesh3D};
use glam::{DVec2, DVec3};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

fn build_frustum_topo(n: usize, m: usize, r_bot: f64, r_top: f64) -> (Vec<u32>, u32, Vec<u32>, Vec<u32>) {
    let mut topo = vec![0u32; (n + 1) * (m + 1)];
    let mut next_id = 0u32;
    let mut bottom_ring_ids = Vec::with_capacity(n);
    let mut top_ring_ids = Vec::with_capacity(n);
    for j in 0..=m {
        let t = j as f64 / m as f64;
        let r = r_bot * (1. - t) + r_top * t;
        let row_off = j * (n + 1);
        if r <= WorldTolerance::SCALE_FLOOR {
            let pole_id = next_id;
            next_id += 1;
            topo[row_off..=row_off + n].fill(pole_id);
            continue;
        }
        let row_start = next_id;
        for i in 0..n {
            topo[row_off + i] = next_id;
            next_id += 1;
        }
        topo[row_off + n] = row_start;
        if j == 0 {
            bottom_ring_ids.extend_from_slice(&topo[row_off..row_off + n]);
        }
        if j == m {
            top_ring_ids.extend_from_slice(&topo[row_off..row_off + n]);
        }
    }
    (topo, next_id, bottom_ring_ids, top_ring_ids)
}

/// One angular grid per wall, with coincident pole positions but distinct limiting normals.
pub(crate) fn frustum(spec: CylinderSpec, top: f64) -> TriMesh3D {
    let n = spec.u_segs.max(8);
    let m = spec.v_segs.max(1);
    let h = spec.z_max - spec.z_min;
    let dr = spec.radius - top;
    let mut vertices = Vec::with_capacity((n + 1) * (m + 1));
    for j in 0..=m {
        let t = j as f64 / m as f64;
        let r = spec.radius * (1. - t) + top * t;
        let z = spec.z_min + t * h;
        for i in 0..=n {
            let u = -PI + TAU * i as f64 / n as f64;
            let (s, c) = u.sin_cos();
            vertices.push(MeshVertex {
                pos: spec.center + DVec3::new(r * c, r * s, z),
                normal: DVec3::new(h * c, h * s, dr).normalize_or_zero(),
                uv: DVec2::new(u, z),
            });
        }
    }
    let indices = super::mesh::triangulate_param_grid(n + 1, m + 1, &vertices);
    let wall = SurfaceInstance::frustum(spec.center, spec.radius, top, (spec.z_min, spec.z_max));
    let mut surfaces: Vec<Arc<SurfaceInstance>> = vec![wall];
    let mut face_sources = vec![FaceSource { surface: 0, flipped: false }; indices.len()];
    let mut grid_edges = super::mesh::grid_masks(&indices, n + 1);
    let (mut topo, mut next_id, bottom_ring_ids, top_ring_ids) = build_frustum_topo(n, m, spec.radius, top);
    let mut mesh = TriMesh3D {
        grid_edges: Some(grid_edges.clone()),
        vertices,
        indices,
        vertex_colors: None,
        surfaces: Vec::new(),
        face_sources: None,
        topology: TopologyMap::Identity,
        edges: None,
    };
    if spec.capped {
        for (r, z, is_top, ring_ids) in
            [(spec.radius, spec.z_min, false, &bottom_ring_ids), (top, spec.z_max, true, &top_ring_ids)]
        {
            if r <= 0. || ring_ids.len() != n {
                continue;
            }
            super::mesh::append_cap(
                &mut mesh.vertices,
                &mut mesh.indices,
                CylinderSpec { radius: r, ..spec },
                n,
                z,
                is_top,
            );
            topo.push(next_id);
            next_id += 1;
            topo.extend_from_slice(ring_ids);
            let normal = if is_top { DVec3::Z } else { -DVec3::Z };
            let z_world = spec.center.z + z;
            let d = if is_top { -z_world } else { z_world };
            let cap_idx = surfaces.len() as u32;
            surfaces.push(SurfaceInstance::plane(normal, d));
            let table = mesh.edges.get_or_insert_with(EdgeTable::new);
            let supports = [surfaces[0].support_id, surfaces[cap_idx as usize].support_id];
            for i in 0..n {
                table.insert(
                    EdgeKey::new(ring_ids[i], ring_ids[(i + 1) % n]),
                    EdgeRecord {
                        role: EdgeRole::Intersection,
                        constraint: EdgeConstraint::SurfacePair { supports, interface_id: None },
                        reconstruction: EdgeReconstruction::Verified,
                    },
                );
            }
            face_sources.resize(mesh.indices.len(), FaceSource { surface: cap_idx, flipped: false });
        }
    }
    grid_edges.resize(mesh.indices.len(), 0);
    mesh.grid_edges = Some(grid_edges);
    mesh.surfaces = surfaces;
    mesh.face_sources = Some(face_sources);
    mesh.topology = TopologyMap::Indexed(topo);
    mesh
}

/// A ring surface with constant normals along its generators has a straight
/// horizon. At a pole there is no single vertex normal to interpolate.
pub(crate) fn straight_generators(mesh: &TriMesh3D) -> bool {
    let Ok(surf) = mesh.primary_chart_raw() else { return false };
    // Cylinders already have exact analytical smooth normals; frustums with a pole/cone
    // or straight-generator grids need the constant-generator path.
    if let SurfaceGeometry::Frustum { r_bottom, r_top, .. } = surf.geometry.as_ref() {
        return (r_bottom - r_top).abs() > WorldTolerance::SCALE_FLOOR;
    }
    surf.straight_generators()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum EdgeKind {
    Smooth,
    Crease,
    Boundary,
    Unknown,
}

/// Profile turns run along a ring. Sector joins and diagonals are smooth,
/// including the two copies of a periodic seam and pole corner attributes.
pub(crate) fn edge_kind_for_surface(surf: Option<&SurfaceInstance>, a: MeshVertex, b: MeshVertex) -> EdgeKind {
    let Some(surf) = surf else { return EdgeKind::Unknown };
    if matches!(surf.geometry.as_ref(), SurfaceGeometry::Sphere { .. }) {
        return EdgeKind::Smooth;
    }
    let longitudinal = match surf.chart.as_ref().and_then(|c| c.ring_axis) {
        Some(RingAxis::U) => a.uv.y != b.uv.y,
        Some(RingAxis::V) => a.uv.x != b.uv.x,
        None => return EdgeKind::Unknown,
    };
    if longitudinal {
        EdgeKind::Smooth
    } else {
        EdgeKind::Unknown
    }
}

pub(crate) fn classify(kind: EdgeKind, count: usize, dot: f64, limit: f64, normal_jump: bool) -> EdgeKind {
    if count == 1 {
        return EdgeKind::Boundary;
    }
    if normal_jump && dot < 0.96 {
        return EdgeKind::Crease;
    }
    if kind == EdgeKind::Smooth {
        return kind;
    }
    if dot < limit {
        EdgeKind::Crease
    } else {
        EdgeKind::Smooth
    }
}

// Only infer circular sampling on uniformly spaced, coplanar rings.
// Sparse polygonal sections and irregular profiles retain their creases.
pub(crate) fn circular(samples: &[DVec3]) -> bool {
    if samples.len() < 8 {
        return false;
    }
    let chord = samples[0].distance(samples[1]);
    let duplicate = samples[0].distance(*samples.last().unwrap()) <= WorldTolerance::REL_WELD_EPS * chord;
    let n = samples.len() - usize::from(duplicate);
    if n < 8 || chord <= 0. {
        return false;
    }
    let pts = &samples[..n];
    let center = pts[0] + pts.iter().map(|p| *p - pts[0]).sum::<DVec3>() / n as f64;
    let axis = (pts[0] - center).cross(pts[n / 4] - center).normalize_or_zero();
    let radius = pts[0].distance(center);
    let step = 2. * radius * (PI / n as f64).sin();
    let eps = WorldTolerance::REL_WELD_EPS * radius;
    axis.length_squared() > 0.5
        && pts.iter().enumerate().all(|(i, p)| {
            let r = *p - center;
            let next = pts[(i + 1) % n] - center;
            (r.length() - radius).abs() <= eps
                && r.dot(axis).abs() <= eps
                && (r.distance(next) - step).abs() <= eps
                && r.cross(next).dot(axis) > 0.
        })
}
