use std::fmt;

use glam::DVec3;

use crate::geometry::mesh::{MeshVertex, TriMesh3D};
use crate::tolerance::WorldTolerance;

/// Explicit mapping from attribute vertices (`0..vertices.len()`) to dense topological vertex IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TopologyMap {
    /// Every attribute vertex index is its own distinct topological vertex ID.
    #[default]
    Identity,
    /// Explicit dense topological vertex ID per attribute vertex (`len == vertices.len()`).
    Indexed(Vec<u32>),
}

impl TopologyMap {
    /// Compact generator IDs in ascending original order so fully-used polyhedra preserve `0..n` indices.
    pub(crate) fn compact(mut ids: Vec<u32>) -> Self {
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        let dense: std::collections::HashMap<u32, u32> =
            unique.into_iter().enumerate().map(|(dense_id, orig)| (orig, dense_id as u32)).collect();
        for id in &mut ids {
            *id = dense[id];
        }
        Self::Indexed(ids)
    }

    pub fn topo_of(&self, vertex: usize) -> Option<u32> {
        match self {
            Self::Identity => u32::try_from(vertex).ok(),
            Self::Indexed(ids) => ids.get(vertex).copied(),
        }
    }

    pub fn topo_count(&self, vertex_count: usize) -> usize {
        match self {
            Self::Identity => vertex_count,
            Self::Indexed(ids) => ids.iter().copied().max().map_or(0, |m| m as usize + 1),
        }
    }

    pub fn is_indexed(&self) -> bool {
        matches!(self, Self::Indexed(_))
    }

    pub fn as_slice(&self) -> Option<&[u32]> {
        match self {
            Self::Identity => None,
            Self::Indexed(ids) => Some(ids),
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::Identity => 0,
            Self::Indexed(ids) => ids.capacity() * std::mem::size_of::<u32>(),
        }
    }
}

/// Canonical undirected edge key over topological vertex IDs.
#[inline]
pub fn undirected_edge(a: u32, b: u32) -> (u32, u32) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Structural validation failure for a `TriMesh3D`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeshValidationError {
    NonFiniteVertex(usize),
    VertexIndexOutOfBounds { face: usize, vertex: usize, len: usize },
    DuplicateTriangleVertex { face: usize },
    AttributeLengthMismatch { field: &'static str, expected: usize, actual: usize },
    DegenerateTriangle(usize),
    SparseTopology,
    TopologyOverflow(usize),
    TopologyPositionMismatch { topo_id: u32, vertex: usize },
    InvalidFaceSource { face: usize, surface: u32, len: usize },
}

impl fmt::Display for MeshValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteVertex(v) => write!(f, "vertex {v} has non-finite position or normal"),
            Self::VertexIndexOutOfBounds { face, vertex, len } => {
                write!(f, "face {face} references vertex {vertex} out of bounds ({len})")
            }
            Self::DuplicateTriangleVertex { face } => write!(f, "face {face} has duplicate topological vertices"),
            Self::AttributeLengthMismatch { field, expected, actual } => {
                write!(f, "{field} length {actual} does not match expected {expected}")
            }
            Self::DegenerateTriangle(face) => write!(f, "face {face} has zero or invalid area"),
            Self::SparseTopology => write!(f, "topological IDs must be dense and start at zero"),
            Self::TopologyOverflow(n) => write!(f, "topological vertex count {n} exceeds u32::MAX"),
            Self::TopologyPositionMismatch { topo_id, vertex } => {
                write!(f, "vertex {vertex} position disagrees with topological vertex {topo_id}")
            }
            Self::InvalidFaceSource { face, surface, len } => {
                write!(f, "face {face} references surface {surface} out of bounds ({len})")
            }
        }
    }
}

impl std::error::Error for MeshValidationError {}

fn validate_lengths(mesh: &TriMesh3D) -> Result<(), MeshValidationError> {
    let vlen = mesh.vertices.len();
    let flen = mesh.indices.len();
    if let Some(cols) = &mesh.vertex_colors {
        if cols.len() != vlen {
            return Err(MeshValidationError::AttributeLengthMismatch {
                field: "vertex_colors",
                expected: vlen,
                actual: cols.len(),
            });
        }
    }
    if let Some(mask) = &mesh.grid_edges {
        if mask.len() != flen {
            return Err(MeshValidationError::AttributeLengthMismatch {
                field: "grid_edges",
                expected: flen,
                actual: mask.len(),
            });
        }
    }
    if let Some(provs) = &mesh.face_sources {
        if provs.len() != flen {
            return Err(MeshValidationError::AttributeLengthMismatch {
                field: "face_sources",
                expected: flen,
                actual: provs.len(),
            });
        }
        for (fi, fs) in provs.iter().enumerate() {
            if (fs.surface as usize) >= mesh.surfaces.len() {
                return Err(MeshValidationError::InvalidFaceSource {
                    face: fi,
                    surface: fs.surface,
                    len: mesh.surfaces.len(),
                });
            }
        }
    }
    Ok(())
}

fn validate_topology(mesh: &TriMesh3D) -> Result<usize, MeshValidationError> {
    let vlen = mesh.vertices.len();
    if u32::try_from(vlen).is_err() {
        return Err(MeshValidationError::TopologyOverflow(vlen));
    }
    let Some(ids) = mesh.topology.as_slice() else {
        return Ok(vlen);
    };
    if ids.len() != vlen {
        return Err(MeshValidationError::AttributeLengthMismatch {
            field: "topology",
            expected: vlen,
            actual: ids.len(),
        });
    }
    if ids.iter().any(|&tid| tid as usize >= vlen) {
        return Err(MeshValidationError::SparseTopology);
    }
    let topo_count = mesh.topology.topo_count(vlen);
    let mut ref_pos: Vec<Option<DVec3>> = vec![None; topo_count];
    let scale = mesh_extent(&mesh.vertices);
    let pos_eps = WorldTolerance::from_scale(scale, &crate::TuningSpec::default()).weld_eps;
    let pos_eps_sq = pos_eps * pos_eps;
    for (vi, (&tid, v)) in ids.iter().zip(mesh.vertices.iter()).enumerate() {
        let slot = &mut ref_pos[tid as usize];
        if let Some(p0) = *slot {
            if p0.distance_squared(v.pos) > pos_eps_sq {
                return Err(MeshValidationError::TopologyPositionMismatch { topo_id: tid, vertex: vi });
            }
        } else {
            *slot = Some(v.pos);
        }
    }
    if ref_pos.iter().any(Option::is_none) {
        return Err(MeshValidationError::SparseTopology);
    }
    Ok(topo_count)
}

fn mesh_extent(vertices: &[MeshVertex]) -> f64 {
    if vertices.is_empty() {
        return 1.0;
    }
    let mut mn = DVec3::splat(f64::INFINITY);
    let mut mx = DVec3::splat(f64::NEG_INFINITY);
    for v in vertices {
        mn = mn.min(v.pos);
        mx = mx.max(v.pos);
    }
    (mx - mn).length().max(WorldTolerance::SCALE_FLOOR)
}

/// Validates structural, attribute, and topological invariants of a `TriMesh3D`.
/// Returns the topological vertex count on success.
pub fn validate_mesh(mesh: &TriMesh3D) -> Result<usize, MeshValidationError> {
    validate_lengths(mesh)?;
    for (vi, v) in mesh.vertices.iter().enumerate() {
        if !v.pos.is_finite() || !v.normal.is_finite() || !v.uv.is_finite() {
            return Err(MeshValidationError::NonFiniteVertex(vi));
        }
    }
    let topo_count = validate_topology(mesh)?;
    let vlen = mesh.vertices.len();
    for (fi, &[a, b, c]) in mesh.indices.iter().enumerate() {
        for v in [a, b, c] {
            if v >= vlen {
                return Err(MeshValidationError::VertexIndexOutOfBounds { face: fi, vertex: v, len: vlen });
            }
        }
        let (ta, tb, tc) = (mesh.topology_id(a), mesh.topology_id(b), mesh.topology_id(c));
        if ta == tb || tb == tc || tc == ta {
            return Err(MeshValidationError::DuplicateTriangleVertex { face: fi });
        }
        let [p, q, r] = [a, b, c].map(|i| mesh.vertices[i].pos);
        let u = q - p;
        let v = r - p;
        let normal = (u / u.abs().max_element()).cross(v / v.abs().max_element());
        if !normal.is_finite() || normal == DVec3::ZERO {
            return Err(MeshValidationError::DegenerateTriangle(fi));
        }
    }
    Ok(topo_count)
}

/// Resolves dense topological positions (one canonical position per topological vertex ID).
pub fn topo_positions(mesh: &TriMesh3D) -> Result<Vec<DVec3>, MeshValidationError> {
    let count = mesh.validate()?;
    let mut out = vec![DVec3::ZERO; count];
    let mut seen = vec![false; count];
    for (vi, v) in mesh.vertices.iter().enumerate() {
        let tid = mesh.topology_id(vi) as usize;
        if tid < count && !seen[tid] {
            out[tid] = v.pos;
            seen[tid] = true;
        }
    }
    Ok(out)
}
