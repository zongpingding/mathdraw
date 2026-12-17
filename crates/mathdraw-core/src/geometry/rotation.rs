use crate::tolerance::{angular, WorldTolerance};
use crate::types::RingAxis;
use crate::mesh::{fresh_source_id, FaceProvenance, SurfaceKind};
use crate::{CylinderSpec, MeshVertex, ParamSurfaceGrid, ParametricHost, TriMesh3D};
use glam::{DVec2, DVec3};
use std::f64::consts::{PI, TAU};

/// One angular grid per wall, with coincident pole positions but distinct limiting normals.
pub(crate) fn frustum(spec: CylinderSpec, top: f64, cylinder_id: Option<u64>) -> TriMesh3D {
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
    let mut mesh = if let Some(id) = cylinder_id {
        let host = ParametricHost::cylinder(id, spec.center.to_array(), spec.radius, (spec.z_min, spec.z_max));
        let indices = super::mesh::triangulate_param_grid(n + 1, m + 1, &vertices);
        TriMesh3D {
            grid_edges: Some(super::mesh::grid_masks(&indices, n + 1)),
            vertices,
            indices,
            host: Some(host),
            vertex_colors: None,
            face_provenance: None,
        }
    } else {
        let grid = ParamSurfaceGrid {
            u_count: n + 1,
            v_count: m + 1,
            u_range: (-PI, PI),
            v_range: (spec.z_min, spec.z_max),
            points: vertices.iter().map(|v| v.pos.to_array()).collect(),
            normals: vertices.iter().map(|v| v.normal.to_array()).collect(),
            u_periodic: true,
            v_periodic: false,
        };
        let mut mesh = TriMesh3D::from_param_grid(grid, crate::types::fresh_host_id());
        mesh.host.as_mut().unwrap().ring_axis = Some(RingAxis::U);
        mesh
    };
    let mut prov = vec![
        FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::SmoothCurved };
        mesh.indices.len()
    ];
    if spec.capped {
        for (r, z, is_top) in [(spec.radius, spec.z_min, false), (top, spec.z_max, true)] {
            if r > 0. {
                let before = mesh.indices.len();
                super::mesh::append_cap(
                    &mut mesh.vertices,
                    &mut mesh.indices,
                    CylinderSpec { radius: r, ..spec },
                    n,
                    z,
                    is_top,
                );
                let cap_prov = FaceProvenance { source_id: fresh_source_id(), kind: SurfaceKind::Planar };
                prov.resize(mesh.indices.len(), cap_prov);
                let _ = before;
            }
        }
    }
    mesh.face_provenance = Some(prov);
    if let Some(bits) = &mut mesh.grid_edges {
        bits.resize(mesh.indices.len(), 0);
    }
    mesh
}

/// A ring surface with constant normals along its generators has a straight
/// horizon. At a pole there is no single vertex normal to interpolate.
pub(crate) fn straight_generators(mesh: &TriMesh3D) -> bool {
    let Some(host) = &mesh.host else { return false };
    let crate::HostKind::ParamGrid { u_count, v_count, normals, .. } = &host.kind else { return false };
    let (n, m) = (*u_count, *v_count);
    if n < 2 || m < 2 || n.checked_mul(m) != Some(normals.len()) {
        return false;
    }
    let stride = match host.ring_axis {
        Some(RingAxis::U) => n,
        Some(RingAxis::V) => 1,
        None => return false,
    };
    (stride..normals.len()).all(|i| {
        (stride == 1 && i % n == 0)
            || DVec3::from_array(normals[i]).distance_squared(DVec3::from_array(normals[i - stride]))
                < angular::NORMAL_DIFF_SQ_EPS
    })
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
pub(crate) fn edge_kind(mesh: &TriMesh3D, a: MeshVertex, b: MeshVertex) -> EdgeKind {
    if mesh.host.as_ref().is_some_and(|h| matches!(h.kind, crate::HostKind::Sphere { .. })) {
        return EdgeKind::Smooth;
    }
    let longitudinal = match mesh.host.as_ref().and_then(|h| h.ring_axis) {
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
