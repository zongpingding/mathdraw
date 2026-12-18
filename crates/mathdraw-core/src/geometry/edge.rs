use std::collections::BTreeMap;

use crate::geometry::surface::SurfaceId;
use crate::geometry::topology::undirected_edge;

/// Mesh-local canonical undirected edge key over topological vertex IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeKey(pub u32, pub u32);

impl EdgeKey {
    #[inline]
    pub fn new(a: u32, b: u32) -> Self {
        let (u, v) = undirected_edge(a, b);
        Self(u, v)
    }
}

/// Semantic geometric role of a topological edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeRole {
    Interior,
    OpenBoundary,
    HardCrease,
    Intersection,
}

/// Mathematical constraint carried by an edge (independent of open/closed role).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeConstraint {
    None,
    SurfacePair { supports: [SurfaceId; 2], interface_id: Option<u64> },
}

/// Reconstruction verification status of a constrained edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeReconstruction {
    Discrete(&'static str),
    Verified,
    Locked(&'static str),
}

/// Provenance of a projected/clipped edge in view space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewEdgeOrigin {
    Original { edge: EdgeKey, t_range: [f64; 2] },
    ViewClip,
    Triangulation,
}

/// Explicit geometric record for a topological edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeRecord {
    pub role: EdgeRole,
    pub constraint: EdgeConstraint,
    pub reconstruction: EdgeReconstruction,
}

impl EdgeRecord {
    pub fn is_verified_smooth_intersection(&self) -> bool {
        matches!(self.role, EdgeRole::Intersection | EdgeRole::OpenBoundary)
            && matches!(self.constraint, EdgeConstraint::SurfacePair { .. })
            && matches!(self.reconstruction, EdgeReconstruction::Verified)
    }
}

/// Sparse deterministic table of explicit edge semantics attached to a `TriMesh3D`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeTable {
    pub records: BTreeMap<EdgeKey, EdgeRecord>,
    pub view_origins: BTreeMap<EdgeKey, ViewEdgeOrigin>,
}

impl EdgeTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.view_origins.is_empty()
    }

    pub fn insert(&mut self, key: EdgeKey, record: EdgeRecord) {
        self.records.insert(key, record);
    }

    pub fn get(&self, key: EdgeKey) -> Option<&EdgeRecord> {
        self.records.get(&key)
    }

    pub fn insert_view_origin(&mut self, key: EdgeKey, origin: ViewEdgeOrigin) {
        self.view_origins.insert(key, origin);
    }

    pub fn view_origin(&self, key: EdgeKey) -> Option<ViewEdgeOrigin> {
        self.view_origins.get(&key).copied()
    }

    /// Returns true if this edge is a view-only clipping seam or fan diagonal (never a physical edge).
    pub fn is_view_artifact(&self, key: EdgeKey) -> bool {
        matches!(self.view_origins.get(&key), Some(ViewEdgeOrigin::ViewClip | ViewEdgeOrigin::Triangulation))
    }

    /// Remaps topological vertex IDs (e.g., when instancing or merging) and support IDs.
    pub fn remap(
        &self,
        topo_offset: u32,
        support_map: &std::collections::HashMap<SurfaceId, SurfaceId>,
    ) -> Option<Self> {
        let mut records = BTreeMap::new();
        for (&EdgeKey(a, b), &rec) in &self.records {
            let na = a.checked_add(topo_offset)?;
            let nb = b.checked_add(topo_offset)?;
            let constraint = match rec.constraint {
                EdgeConstraint::None => EdgeConstraint::None,
                EdgeConstraint::SurfacePair { supports: [s0, s1], interface_id } => EdgeConstraint::SurfacePair {
                    supports: [
                        support_map.get(&s0).copied().unwrap_or(s0),
                        support_map.get(&s1).copied().unwrap_or(s1),
                    ],
                    interface_id: interface_id.map(|i| support_map.get(&SurfaceId(i)).map_or(i, |id| id.0)),
                },
            };
            records.insert(EdgeKey::new(na, nb), EdgeRecord { constraint, ..rec });
        }
        Some(Self { records, view_origins: BTreeMap::new() })
    }

    pub fn estimated_bytes(&self) -> usize {
        self.records.len() * (std::mem::size_of::<EdgeKey>() + std::mem::size_of::<EdgeRecord>() + 24)
            + self.view_origins.len() * (std::mem::size_of::<EdgeKey>() + std::mem::size_of::<ViewEdgeOrigin>() + 24)
    }
}
