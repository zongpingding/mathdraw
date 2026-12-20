use std::f64::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use glam::{DMat3, DMat4, DVec2, DVec3, DVec4};

use crate::expr::{Expr, NumericFunction, ScalarFunction};
use crate::geometry::grid::{CurveGrid, GridIndex};
use crate::tolerance::{angular, parametric, seam, WorldTolerance};
use crate::types::{PeriodicRange, RingAxis};

/// Unique runtime identity for a spatial surface instance or retained cut patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(pub u64);

pub fn fresh_surface_id() -> SurfaceId {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    SurfaceId(NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Derived geometric category for shading, crease classification, and fast paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceKind {
    Discrete,
    Planar,
    SmoothCurved,
}

/// Structured failure returned when validating or composing a 3D affine transform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransformError {
    InvalidMesh(crate::geometry::topology::MeshValidationError),
    NonFinite,
    NonAffineBottomRow,
    SingularOrIllConditioned,
    CompositionIllConditioned,
    InstanceFailed { index: usize, reason: Box<TransformError> },
    TopologyOverflow,
    ColorDashOverflow,
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMesh(e) => write!(f, "invalid mesh structure: {e}"),
            Self::NonFinite => write!(f, "transform matrix contains non-finite values"),
            Self::NonAffineBottomRow => write!(f, "transform matrix bottom row must be [0, 0, 0, 1]"),
            Self::SingularOrIllConditioned => write!(f, "transform matrix is singular or ill-conditioned"),
            Self::CompositionIllConditioned => write!(f, "composed transform is singular or ill-conditioned"),
            Self::InstanceFailed { index, reason } => write!(f, "instance {index} transform failed: {reason}"),
            Self::ColorDashOverflow => write!(f, "colored stroke exceeds dash expansion budget"),
            Self::TopologyOverflow => write!(f, "instanced mesh topological vertex count overflows u32"),
        }
    }
}

impl std::error::Error for TransformError {}

/// Retained parameter-domain status of a surface instance after cutting or booleans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RetainedDomain {
    Full,
    PlanarHalfSpaces,
    VerifiedLocalCoverage,
    UnresolvedTrim,
}

/// Structured chart selection error for wrap, unwrap, and self-occlusion queries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartError {
    NoSurfaceChart,
    AmbiguousSurfaceChart,
    UnresolvedTrimDomain,
    InvalidMesh(&'static str),
}

impl ChartError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoSurfaceChart => "NO_SURFACE_CHART",
            Self::AmbiguousSurfaceChart => "AMBIGUOUS_SURFACE_CHART",
            Self::UnresolvedTrimDomain => "UNRESOLVED_TRIM_DOMAIN",
            Self::InvalidMesh(_) => "INVALID_MESH",
        }
    }
}

impl std::fmt::Display for ChartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSurfaceChart => write!(f, "target mesh has no parametric surface chart"),
            Self::AmbiguousSurfaceChart => write!(f, "target mesh has multiple active surface charts"),
            Self::UnresolvedTrimDomain => {
                write!(f, "target surface has an unresolved non-planar trim domain")
            }
            Self::InvalidMesh(msg) => write!(f, "target mesh is invalid: {msg}"),
        }
    }
}

impl std::error::Error for ChartError {}

/// Validated invertible 3D affine placement (`p_world = mat * p_local`).
#[derive(Clone, Copy, Debug)]
pub struct AffinePlacement {
    pub mat: DMat4,
    pub inv: DMat4,
    pub inv_t: DMat4,
    pub det: f64,
}

impl AffinePlacement {
    pub fn identity() -> Self {
        Self { mat: DMat4::IDENTITY, inv: DMat4::IDENTITY, inv_t: DMat4::IDENTITY, det: 1.0 }
    }

    pub fn from_mat4(mat: DMat4) -> Result<Self, TransformError> {
        if !mat.is_finite() {
            return Err(TransformError::NonFinite);
        }
        let r3 = mat.row(3);
        let row_err = r3.x.abs().max(r3.y.abs()).max(r3.z.abs()).max((r3.w - 1.0).abs());
        if !row_err.is_finite() || row_err > WorldTolerance::AFFINE_ROW_EPS {
            return Err(TransformError::NonAffineBottomRow);
        }
        // Normalize accepted bottom row to exact [0, 0, 0, 1] before inversion.
        let mut clean = mat;
        clean.x_axis.w = 0.0;
        clean.y_axis.w = 0.0;
        clean.z_axis.w = 0.0;
        clean.w_axis.w = 1.0;

        let lin = DMat3::from_mat4(clean);
        let max_s = lin.x_axis.length().max(lin.y_axis.length()).max(lin.z_axis.length());
        if !max_s.is_finite() || max_s <= f64::MIN_POSITIVE {
            return Err(TransformError::SingularOrIllConditioned);
        }
        let nlin = DMat3::from_cols(lin.x_axis / max_s, lin.y_axis / max_s, lin.z_axis / max_s);
        let ndet = nlin.determinant();
        if !ndet.is_finite() || ndet.abs() <= WorldTolerance::SCALE_FLOOR {
            return Err(TransformError::SingularOrIllConditioned);
        }
        let det = lin.determinant();
        let inv = clean.inverse();
        if !inv.is_finite() || !det.is_finite() {
            return Err(TransformError::SingularOrIllConditioned);
        }
        Ok(Self { mat: clean, inv, inv_t: inv.transpose(), det })
    }

    pub fn compose(&self, world_mat: DMat4) -> Result<Self, TransformError> {
        let step = Self::from_mat4(world_mat)?;
        Self::from_mat4(step.mat * self.mat).map_err(|_| TransformError::CompositionIllConditioned)
    }

    pub fn is_identity(&self) -> bool {
        self.mat == DMat4::IDENTITY
    }

    pub fn is_mirrored(&self) -> bool {
        self.det < 0.0
    }

    pub fn to_world_point(&self, q: DVec3) -> DVec3 {
        self.mat.transform_point3(q)
    }

    pub fn to_local_point(&self, p: DVec3) -> DVec3 {
        self.inv.transform_point3(p)
    }

    pub fn to_world_normal(&self, n_local: DVec3) -> DVec3 {
        self.inv_t.transform_vector3(n_local).normalize_or_zero()
    }

    pub fn max_scale(&self) -> f64 {
        let lin = DMat3::from_mat4(self.mat);
        lin.x_axis.length().max(lin.y_axis.length()).max(lin.z_axis.length())
    }
}

/// Immutable sampled parametric grid data shared across instances and cuts.
#[derive(Debug)]
pub struct GridSurface {
    pub u_count: usize,
    pub v_count: usize,
    pub u_range: (f64, f64),
    pub v_range: (f64, f64),
    pub points: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub is_planar: bool,
    index: OnceLock<Arc<GridIndex>>,
}

impl GridSurface {
    pub fn new(
        u_count: usize,
        v_count: usize,
        u_range: (f64, f64),
        v_range: (f64, f64),
        points: Vec<[f64; 3]>,
        normals: Vec<[f64; 3]>,
        is_planar: bool,
    ) -> Self {
        Self { u_count, v_count, u_range, v_range, points, normals, is_planar, index: OnceLock::new() }
    }

    pub fn grid_index(&self) -> Arc<GridIndex> {
        self.index.get_or_init(|| Arc::new(GridIndex::build(&self.points, self.u_count))).clone()
    }

    pub fn eval_bilinear(&self, u: f64, v: f64) -> Option<(DVec3, DVec3)> {
        if self.u_count < 2
            || self.v_count < 2
            || self.u_count.checked_mul(self.v_count) != Some(self.points.len())
            || self.normals.len() != self.points.len()
        {
            return None;
        }
        let u_span = self.u_range.1 - self.u_range.0;
        let v_span = self.v_range.1 - self.v_range.0;
        let tu =
            if u_span.abs() <= parametric::SPAN_EPS { 0.0 } else { ((u - self.u_range.0) / u_span).clamp(0.0, 1.0) };
        let tv =
            if v_span.abs() <= parametric::SPAN_EPS { 0.0 } else { ((v - self.v_range.0) / v_span).clamp(0.0, 1.0) };
        let fu = tu * (self.u_count - 1) as f64;
        let fv = tv * (self.v_count - 1) as f64;
        let iu0 = (fu.floor() as usize).min(self.u_count - 2);
        let iv0 = (fv.floor() as usize).min(self.v_count - 2);
        let (iu1, iv1) = (iu0 + 1, iv0 + 1);
        let (du, dv) = ((fu - iu0 as f64).clamp(0.0, 1.0), (fv - iv0 as f64).clamp(0.0, 1.0));
        let idx = |iv: usize, iu: usize| iv * self.u_count + iu;
        let p = |iv: usize, iu: usize| DVec3::from_array(self.points[idx(iv, iu)]);
        let n = |iv: usize, iu: usize| DVec3::from_array(self.normals[idx(iv, iu)]);
        let pos = p(iv0, iu0).lerp(p(iv0, iu1), du).lerp(p(iv1, iu0).lerp(p(iv1, iu1), du), dv);
        let nrm = n(iv0, iu0).lerp(n(iv0, iu1), du).lerp(n(iv1, iu0).lerp(n(iv1, iu1), du), dv).normalize_or_zero();
        Some((pos, nrm))
    }

    /// Evaluates piecewise bilinear position and exact local partials `(pos, dP/du, dP/dv)` on the cell.
    pub fn eval_bilinear_partials(&self, u: f64, v: f64) -> Option<(DVec3, DVec3, DVec3)> {
        if self.u_count < 2 || self.v_count < 2 {
            return None;
        }
        let u_span = self.u_range.1 - self.u_range.0;
        let v_span = self.v_range.1 - self.v_range.0;
        if u_span == 0.0 || v_span == 0.0 || !u.is_finite() || !v.is_finite() {
            return None;
        }
        let tu = ((u - self.u_range.0) / u_span).clamp(0.0, 1.0) * (self.u_count - 1) as f64;
        let tv = ((v - self.v_range.0) / v_span).clamp(0.0, 1.0) * (self.v_count - 1) as f64;
        let iu0 = (tu.floor() as usize).min(self.u_count - 2);
        let iv0 = (tv.floor() as usize).min(self.v_count - 2);
        self.cell_partials((iu0, tu - iu0 as f64), (iv0, tv - iv0 as f64))
    }

    // The two one-sided derivatives on a grid line need not agree.
    pub(crate) fn cell_partials(
        &self,
        (iu0, s): (usize, f64),
        (iv0, t): (usize, f64),
    ) -> Option<(DVec3, DVec3, DVec3)> {
        let u_span = self.u_range.1 - self.u_range.0;
        let v_span = self.v_range.1 - self.v_range.0;
        if self.u_count.checked_mul(self.v_count) != Some(self.points.len())
            || iu0 + 1 >= self.u_count
            || iv0 + 1 >= self.v_count
            || u_span == 0.
            || v_span == 0.
        {
            return None;
        }
        let idx = |iv: usize, iu: usize| iv * self.u_count + iu;
        let p = |iv: usize, iu: usize| DVec3::from_array(self.points[idx(iv, iu)]);
        let (p00, p10, p01, p11) = (p(iv0, iu0), p(iv0, iu0 + 1), p(iv0 + 1, iu0), p(iv0 + 1, iu0 + 1));
        let pos = p00.lerp(p10, s).lerp(p01.lerp(p11, s), t);
        let ds = (1.0 - t) * (p10 - p00) + t * (p11 - p01);
        let dt = (1.0 - s) * (p01 - p00) + s * (p11 - p10);
        let du_step = u_span / (self.u_count - 1) as f64;
        let dv_step = v_span / (self.v_count - 1) as f64;
        Some((pos, ds / du_step, dt / dv_step))
    }

    pub fn estimated_bytes(&self) -> usize {
        let base = (self.points.len() + self.normals.len()) * std::mem::size_of::<[f64; 3]>();
        // The median split gives at least four cells per leaf except at the root.
        // A full binary tree has 2L-1 nodes and stores every cell ID once.
        let cells = self.u_count.saturating_sub(1).saturating_mul(self.v_count.saturating_sub(1));
        let leaves = (cells / 4).max(1);
        let idx_bytes = (2 * leaves - 1) * std::mem::size_of::<GridIndex>() + cells * std::mem::size_of::<usize>();
        base + idx_bytes
    }
}

/// Scale-robust regularization for `r = F(p) - level` and world gradient `g = A^(-T) grad F`.
/// Computes `m = max(|g_i|)`, `h = g / m`, `n = h / ||h||`, `d = (r / m) / ||h||` without squaring extreme magnitudes.
pub fn normalize_implicit_eval(r: f64, g: DVec3) -> Option<ImplicitEval> {
    if !r.is_finite() || !g.is_finite() {
        return None;
    }
    let m = g.x.abs().max(g.y.abs()).max(g.z.abs());
    if !m.is_finite() || m == 0.0 {
        return None;
    }
    let h = g / m;
    let h_norm = h.length();
    if !h_norm.is_finite() || h_norm == 0.0 {
        return None;
    }
    let n = h / h_norm;
    let d = (r / m) / h_norm;
    let grad_norm = m * h_norm;
    if !d.is_finite() || !n.is_finite() || !grad_norm.is_finite() {
        return None;
    }
    Some(ImplicitEval { f_world: d, grad_world: n, grad_norm })
}

/// Implicit mathematical surface `expr(x, y, z) = level`.
#[derive(Clone, Debug)]
pub struct ImplicitSurface {
    pub expr: Arc<Expr>,
    pub compiled: Option<Arc<NumericFunction>>,
    pub source: String,
    pub level: f64,
}

impl ImplicitSurface {
    pub fn eval_local(&self, q: DVec3) -> Option<(f64, DVec3)> {
        let j = match &self.compiled {
            Some(func) => func.eval_jet3(q).ok()?,
            None => self.expr.try_eval_jet(q).ok()?,
        };
        let f = j.val - self.level;
        let g = j.grad;
        if !f.is_finite() || !g.is_finite() {
            return None;
        }
        Some((f, g))
    }
}

/// Single immutable mathematical surface definition.
#[derive(Debug)]
pub enum SurfaceGeometry {
    /// Plane `normal . q + d = 0` with unit `normal`.
    Plane {
        normal: DVec3,
        d: f64,
    },
    Sphere {
        center: DVec3,
        radius: f64,
    },
    /// Rotational frustum along local Z: cylinder when `r_bottom == r_top`, cone when one radius is 0.
    Frustum {
        center: DVec3,
        r_bottom: f64,
        r_top: f64,
        z_range: (f64, f64),
    },
    Implicit(ImplicitSurface),
    SampledGrid(Arc<GridSurface>),
    Discrete,
}

impl SurfaceGeometry {
    pub fn kind(&self) -> SurfaceKind {
        match self {
            Self::Plane { .. } => SurfaceKind::Planar,
            Self::Sphere { .. } | Self::Frustum { .. } | Self::Implicit(_) => SurfaceKind::SmoothCurved,
            Self::SampledGrid(g) if g.is_planar => SurfaceKind::Planar,
            Self::SampledGrid(_) => SurfaceKind::SmoothCurved,
            Self::Discrete => SurfaceKind::Discrete,
        }
    }

    pub fn is_planar(&self) -> bool {
        self.kind() == SurfaceKind::Planar
    }

    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::SampledGrid(g) => g.estimated_bytes(),
            Self::Implicit(imp) => {
                imp.source.capacity()
                    + imp.expr.estimated_bytes()
                    + imp.compiled.as_ref().map_or(0, |f| f.estimated_bytes())
            }
            _ => std::mem::size_of::<Self>(),
        }
    }
}

/// Optional UV chart domain metadata attached only to mappable surface instances.
#[derive(Clone, Debug)]
pub struct ChartDomain {
    pub ring_axis: Option<RingAxis>,
    pub u_periodic: Option<PeriodicRange>,
    pub v_periodic: Option<PeriodicRange>,
    /// World-space clipping half-spaces `a*x + b*y + c*z + d >= 0` restricting the retained patch.
    pub clip_planes: Vec<[f64; 4]>,
    /// True if this patch was trimmed by a non-planar boolean/mesh/implicit cut.
    pub has_nonplanar_cut: bool,
}

/// Normalized first-order implicit evaluation in world space.
#[derive(Clone, Copy, Debug)]
pub struct ImplicitEval {
    /// First-order signed world distance `(F(p) - level) / ||grad_world F(p)||`.
    pub f_world: f64,
    /// Unit world-space gradient `grad_world F(p) / ||grad_world F(p)||`.
    pub grad_world: DVec3,
    /// Raw world gradient magnitude `||grad_world F(p)||`.
    pub grad_norm: f64,
}

/// Placed mathematical surface instance with optional UV chart capability.
#[derive(Clone, Debug)]
pub struct SurfaceInstance {
    pub id: SurfaceId,
    /// Shared identity of the underlying placed mathematical surface across cut patches.
    pub support_id: SurfaceId,
    pub geometry: Arc<SurfaceGeometry>,
    pub placement: AffinePlacement,
    pub chart: Option<ChartDomain>,
}

/// Compact per-face provenance reference indexing `TriMesh3D::surfaces`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceSource {
    pub surface: u32,
    pub flipped: bool,
}

fn wrap_periodic(x: f64, range: Option<PeriodicRange>) -> f64 {
    range.map_or(x, |r| {
        let span = r.max - r.min;
        if span == 0.0 {
            return x;
        }
        r.min + ((x - r.min) / span).rem_euclid(1.0) * span
    })
}

fn frustum_radius(r_bottom: f64, r_top: f64, z_range: (f64, f64), z: f64) -> f64 {
    let h = z_range.1 - z_range.0;
    if h.abs() <= parametric::SPAN_EPS {
        return r_bottom;
    }
    let t = (z - z_range.0) / h;
    r_bottom + (r_top - r_bottom) * t
}

fn eval_local_implicit(geom: &SurfaceGeometry, q: DVec3) -> Option<(f64, DVec3)> {
    match geom {
        SurfaceGeometry::Plane { normal, d } => Some((normal.dot(q) + *d, *normal)),
        SurfaceGeometry::Sphere { center, radius } => {
            if *radius <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let d = q - *center;
            let len = d.length();
            if len <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            Some((len - *radius, d / len))
        }
        SurfaceGeometry::Frustum { center, r_bottom, r_top, z_range } => {
            let h = z_range.1 - z_range.0;
            if h.abs() <= seam::ANALYTIC_RADIUS_MIN || r_bottom.max(*r_top) <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let rel = q - *center;
            let r = rel.x.hypot(rel.y);
            if r <= seam::ANALYTIC_RADIUS_MIN {
                return None;
            }
            let r_z = frustum_radius(*r_bottom, *r_top, *z_range, rel.z);
            let slope = (*r_top - *r_bottom) / h;
            let g_local = DVec3::new(rel.x / r, rel.y / r, -slope);
            Some((r - r_z, g_local))
        }
        SurfaceGeometry::Implicit(imp) => imp.eval_local(q),
        SurfaceGeometry::SampledGrid(_) | SurfaceGeometry::Discrete => None,
    }
}

impl SurfaceInstance {
    pub fn plane(normal: DVec3, d: f64) -> Arc<Self> {
        let len = normal.length();
        let (n, dist) = if len > angular::DIRECTION_LEN_MIN { (normal / len, d / len) } else { (DVec3::Z, d) };
        let id = fresh_surface_id();
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::Plane { normal: n, d: dist }),
            placement: AffinePlacement::identity(),
            chart: None,
        })
    }

    pub fn sphere(center: DVec3, radius: f64) -> Arc<Self> {
        let id = fresh_surface_id();
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::Sphere { center, radius }),
            placement: AffinePlacement::identity(),
            chart: Some(ChartDomain {
                ring_axis: Some(RingAxis::U),
                u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
                v_periodic: None,
                clip_planes: Vec::new(),
                has_nonplanar_cut: false,
            }),
        })
    }

    pub fn cylinder(center: DVec3, radius: f64, z_range: (f64, f64)) -> Arc<Self> {
        Self::frustum(center, radius, radius, z_range)
    }

    pub fn frustum(center: DVec3, r_bottom: f64, r_top: f64, z_range: (f64, f64)) -> Arc<Self> {
        let id = fresh_surface_id();
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::Frustum { center, r_bottom, r_top, z_range }),
            placement: AffinePlacement::identity(),
            chart: Some(ChartDomain {
                ring_axis: Some(RingAxis::U),
                u_periodic: Some(PeriodicRange { min: -PI, max: PI }),
                v_periodic: None,
                clip_planes: Vec::new(),
                has_nonplanar_cut: false,
            }),
        })
    }

    pub fn implicit(expr: Arc<Expr>, source: String, level: f64) -> Arc<Self> {
        let id = fresh_surface_id();
        let compiled = ScalarFunction::new(vec!["x".into(), "y".into(), "z".into()], (*expr).clone())
            .ok()
            .and_then(|sf| sf.compile().ok())
            .map(Arc::new);
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::Implicit(ImplicitSurface { expr, compiled, source, level })),
            placement: AffinePlacement::identity(),
            chart: None,
        })
    }

    pub fn sampled_grid(grid: Arc<GridSurface>, chart: ChartDomain) -> Arc<Self> {
        let id = fresh_surface_id();
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::SampledGrid(grid)),
            placement: AffinePlacement::identity(),
            chart: Some(chart),
        })
    }

    pub fn discrete() -> Arc<Self> {
        let id = fresh_surface_id();
        Arc::new(Self {
            id,
            support_id: id,
            geometry: Arc::new(SurfaceGeometry::Discrete),
            placement: AffinePlacement::identity(),
            chart: None,
        })
    }

    pub fn kind(&self) -> SurfaceKind {
        self.geometry.kind()
    }

    pub fn is_planar(&self) -> bool {
        self.geometry.is_planar()
    }

    pub fn has_chart(&self) -> bool {
        self.chart.is_some()
    }

    pub fn has_implicit_eval(&self) -> bool {
        matches!(
            self.geometry.as_ref(),
            SurfaceGeometry::Plane { .. }
                | SurfaceGeometry::Sphere { .. }
                | SurfaceGeometry::Frustum { .. }
                | SurfaceGeometry::Implicit(_)
        )
    }

    pub fn uv_bounds(&self) -> Option<((f64, f64), (f64, f64))> {
        self.chart.as_ref()?;
        match self.geometry.as_ref() {
            SurfaceGeometry::Frustum { z_range, .. } => Some(((-PI, PI), *z_range)),
            SurfaceGeometry::Sphere { .. } => Some(((-PI, PI), (0.0, PI))),
            SurfaceGeometry::SampledGrid(g) => Some((g.u_range, g.v_range)),
            _ => None,
        }
    }

    /// Evaluates world-space `(position, unit_normal)` at chart parameter `(u, v)`.
    pub fn eval_uv(&self, u: f64, v: f64) -> Option<(DVec3, DVec3)> {
        let chart = self.chart.as_ref()?;
        let (local_pos, local_n) = match self.geometry.as_ref() {
            SurfaceGeometry::Frustum { center, r_bottom, r_top, z_range } => {
                let (su, cu) = u.sin_cos();
                let r = frustum_radius(*r_bottom, *r_top, *z_range, v);
                let h = z_range.1 - z_range.0;
                let dr = r_bottom - r_top;
                let pos = *center + DVec3::new(r * cu, r * su, v);
                let n = DVec3::new(h * cu, h * su, dr).normalize_or_zero();
                (pos, n)
            }
            SurfaceGeometry::Sphere { center, radius } => {
                let (st, ct) = u.sin_cos();
                let (sp, cp) = v.sin_cos();
                let n = DVec3::new(sp * ct, sp * st, cp);
                (*center + n * *radius, n)
            }
            SurfaceGeometry::SampledGrid(g) => {
                let uu = wrap_periodic(u, chart.u_periodic);
                let vv = wrap_periodic(v, chart.v_periodic);
                g.eval_bilinear(uu, vv)?
            }
            _ => return None,
        };
        let world_pos = self.placement.to_world_point(local_pos);
        let world_n = self.placement.to_world_normal(local_n);
        Some((world_pos, world_n))
    }

    /// Maps a world-space point back into `(u, v)` chart coordinates.
    pub fn inverse_uv(&self, world_p: DVec3) -> Option<DVec2> {
        self.recover_uv(world_p, None, false).ok()
    }

    pub(crate) fn curve_uv(&self, world_p: DVec3, hint: Option<DVec2>) -> Result<DVec2, &'static str> {
        self.recover_uv(world_p, hint, true)
    }

    fn recover_uv(&self, world_p: DVec3, hint: Option<DVec2>, check_unique: bool) -> Result<DVec2, &'static str> {
        let chart = self.chart.as_ref().ok_or("MISSING_UV")?;
        let p = self.placement.to_local_point(world_p);
        if !p.is_finite() {
            return Err("MISSING_UV");
        }
        match self.geometry.as_ref() {
            SurfaceGeometry::Sphere { center, radius } => {
                let d = p - *center;
                if check_unique && d.truncate().length() <= radius.abs() * WorldTolerance::POLE_RADIUS_RATIO {
                    return Err("AMBIGUOUS_UV");
                }
                let v = (d.z / d.length().max(WorldTolerance::RADIAL_LEN_MIN)).clamp(-1.0, 1.0).acos();
                Ok(DVec2::new(d.y.atan2(d.x), v))
            }
            SurfaceGeometry::Frustum { center, r_bottom, r_top, .. } => {
                let d = p - *center;
                let max_r = r_bottom.abs().max(r_top.abs());
                if check_unique && d.truncate().length() <= max_r * WorldTolerance::POLE_RADIUS_RATIO {
                    return Err("AMBIGUOUS_UV");
                }
                Ok(DVec2::new(d.y.atan2(d.x), d.z))
            }
            SurfaceGeometry::SampledGrid(g) => {
                let (n, m) = (g.u_count, g.v_count);
                if n < 2 || m < 2 || n.checked_mul(m) != Some(g.points.len()) {
                    return Err("MISSING_UV");
                }
                let tree = g.grid_index();
                let origin = DVec2::new(g.u_range.0, g.v_range.0);
                let extent = DVec2::new(g.u_range.1 - g.u_range.0, g.v_range.1 - g.v_range.0);
                let size = DVec2::new((n - 1) as f64, (m - 1) as f64);
                let best = tree.nearest(&g.points, n, p, hint.map(|uv| (uv - origin) * size / extent));
                let cell = if check_unique {
                    let periodic = [chart.u_periodic.is_some(), chart.v_periodic.is_some()];
                    CurveGrid { points: &g.points, normals: &g.normals, n, periodic }.resolve(&tree, p, best)?
                } else {
                    best.1
                };
                Ok(origin + cell * extent / size)
            }
            _ => Err("MISSING_UV"),
        }
    }

    /// Evaluates normalized first-order signed distance and unit world gradient.
    pub fn eval_implicit_world(&self, world_p: DVec3) -> Option<ImplicitEval> {
        let q = self.placement.to_local_point(world_p);
        if !q.is_finite() {
            return None;
        }
        let (f_local, g_local) = eval_local_implicit(&self.geometry, q)?;
        let g_world = self.placement.inv_t.transform_vector3(g_local);
        normalize_implicit_eval(f_local, g_world)
    }

    /// Returns a characteristic world length scale for step/displacement budgets.
    pub fn characteristic_scale(&self) -> Option<f64> {
        let s = self.placement.max_scale();
        match self.geometry.as_ref() {
            SurfaceGeometry::Sphere { radius, .. } if *radius > seam::ANALYTIC_RADIUS_MIN => Some(*radius * s),
            SurfaceGeometry::Frustum { r_bottom, r_top, .. } if r_bottom.max(*r_top) > seam::ANALYTIC_RADIUS_MIN => {
                Some(r_bottom.max(*r_top) * s)
            }
            _ => None,
        }
    }

    /// Returns true if generators along the non-ring parameter have constant normals.
    pub fn straight_generators(&self) -> bool {
        match self.geometry.as_ref() {
            SurfaceGeometry::Frustum { .. } => true,
            SurfaceGeometry::SampledGrid(g) => {
                let Some(axis) = self.chart.as_ref().and_then(|c| c.ring_axis) else { return false };
                let (n, m) = (g.u_count, g.v_count);
                if n < 2 || m < 2 || n.checked_mul(m) != Some(g.normals.len()) {
                    return false;
                }
                let stride = match axis {
                    RingAxis::U => n,
                    RingAxis::V => 1,
                };
                (stride..g.normals.len()).all(|i| {
                    (stride == 1 && i % n == 0)
                        || DVec3::from_array(g.normals[i]).distance_squared(DVec3::from_array(g.normals[i - stride]))
                            < angular::NORMAL_DIFF_SQ_EPS
                })
            }
            _ => false,
        }
    }

    pub fn retained_domain(&self) -> RetainedDomain {
        let Some(c) = self.chart.as_ref() else {
            return RetainedDomain::UnresolvedTrim;
        };
        if c.has_nonplanar_cut {
            RetainedDomain::UnresolvedTrim
        } else if !c.clip_planes.is_empty() {
            RetainedDomain::PlanarHalfSpaces
        } else {
            RetainedDomain::Full
        }
    }

    /// Produces a new spatially distinct instance with composed affine transform.
    pub fn with_transform(&self, world_mat: DMat4) -> Result<Arc<Self>, TransformError> {
        self.with_transform_with_support(world_mat, fresh_surface_id())
    }

    /// Produces a transformed surface instance while assigning an explicit shared `support_id`.
    pub fn with_transform_with_support(
        &self,
        world_mat: DMat4,
        support_id: SurfaceId,
    ) -> Result<Arc<Self>, TransformError> {
        let step = AffinePlacement::from_mat4(world_mat)?;
        let placement = self.placement.compose(step.mat)?;
        let chart = self.chart.as_ref().map(|c| {
            let clip_planes = c
                .clip_planes
                .iter()
                .map(|&plane| {
                    let v = step.inv_t * DVec4::from_array(plane);
                    let n_len = DVec3::new(v.x, v.y, v.z).length().max(angular::DIRECTION_LEN_MIN);
                    [v.x / n_len, v.y / n_len, v.z / n_len, v.w / n_len]
                })
                .collect();
            ChartDomain { clip_planes, ..*c }
        });
        Ok(Arc::new(Self {
            id: fresh_surface_id(),
            support_id,
            geometry: Arc::clone(&self.geometry),
            placement,
            chart,
        }))
    }

    /// Produces a new patch instance with an additional world-space clipping half-space.
    pub fn with_clip_plane(&self, plane: [f64; 4]) -> Arc<Self> {
        let chart = self.chart.as_ref().map(|c| {
            let mut next = c.clone();
            next.clip_planes.push(plane);
            next
        });
        Arc::new(Self {
            id: fresh_surface_id(),
            support_id: self.support_id,
            geometry: Arc::clone(&self.geometry),
            placement: self.placement,
            chart,
        })
    }

    /// Produces a retained patch instance marked as trimmed by a non-planar cut.
    pub fn with_nonplanar_cut(&self) -> Arc<Self> {
        let chart = self.chart.as_ref().map(|c| {
            let mut next = c.clone();
            next.has_nonplanar_cut = true;
            next
        });
        Arc::new(Self {
            id: fresh_surface_id(),
            support_id: self.support_id,
            geometry: Arc::clone(&self.geometry),
            placement: self.placement,
            chart,
        })
    }

    pub fn estimated_bytes(&self) -> usize {
        let clip_bytes = self.chart.as_ref().map_or(0, |c| c.clip_planes.len() * std::mem::size_of::<[f64; 4]>());
        std::mem::size_of::<Self>() + clip_bytes + self.geometry.estimated_bytes()
    }
}
