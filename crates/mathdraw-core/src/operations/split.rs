//! Unified mesh split API across plane, solid mesh, and implicit surface cutters.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::boolean::{self, BoolSpec};
use crate::lightcut;
use crate::mesh::TriMesh3D;
use crate::tolerance::WorldTolerance;
use crate::types::GeometrySolver;

/// Structured error returned by [`split_mesh`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitError {
    pub code: &'static str,
    pub message: String,
}

impl SplitError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for SplitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SplitError {}

/// Options specific to planar cutting.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlaneCutSpec {
    pub cut_cap: bool,
    pub plane_eps: f64,
}

impl PlaneCutSpec {
    pub fn validate(&self) -> Result<(), SplitError> {
        if !self.plane_eps.is_finite() || self.plane_eps <= 0.0 {
            return Err(SplitError::new("INVALID_TOLERANCE", "plane_eps must be finite and positive"));
        }
        Ok(())
    }
}

impl Default for PlaneCutSpec {
    fn default() -> Self {
        Self { cut_cap: true, plane_eps: WorldTolerance::LIGHTCUT_PLANE_EPS }
    }
}

/// Options specific to implicit isosurface cutting.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImplicitCutSpec {
    /// Grid spacing for Manifold `level_set` discretization. `None` chooses ~bbox_diag / 32.
    pub edge_length: Option<f64>,
    /// Isosurface level `c` in `f(x, y, z) = c`. Defaults to `0.0`.
    pub level: f64,
    /// Optional simplification tolerance for `level_set`.
    pub tolerance: Option<f64>,
}

impl Default for ImplicitCutSpec {
    fn default() -> Self {
        Self { edge_length: None, level: 0.0, tolerance: None }
    }
}

/// Typed geometric cutter for [`split_mesh`].
#[derive(Clone, Copy, Debug)]
pub enum Cutter<'a> {
    /// Plane `ax + by + cz + d = 0`. `negative` is `<= 0`, `positive` is `>= 0`.
    Plane { plane: [f64; 4], spec: PlaneCutSpec },
    /// Closed solid mesh cutter. `negative` is outside cutter, `positive` is inside cutter.
    Mesh(&'a TriMesh3D),
    /// Implicit surface `eq(x, y, z) = level`. `negative` is `<= level`, `positive` is `>= level`.
    Implicit { eq: &'a str, spec: ImplicitCutSpec },
}

/// Shared execution policy for [`split_mesh`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitSpec {
    pub solver: GeometrySolver,
    pub crease_angle_deg: f64,
}

impl Default for SplitSpec {
    fn default() -> Self {
        Self { solver: GeometrySolver::Auto, crease_angle_deg: 32.0 }
    }
}

/// Paired result of splitting a target mesh with a [`Cutter`].
#[derive(Clone, Debug)]
pub struct SplitResult {
    /// Negative half-space / outside cutter / `f <= level`.
    pub negative: TriMesh3D,
    /// Positive half-space / inside cutter / `f >= level`.
    pub positive: TriMesh3D,
}

/// Splits `target` along `cutter` under the unified `spec` policy.
pub fn split_mesh(target: &TriMesh3D, cutter: Cutter<'_>, spec: SplitSpec) -> Result<SplitResult, SplitError> {
    prepare_split(target, cutter, spec)?.execute()
}

/// Immutable validated request, shared between operator caching and execution.
pub struct SplitPlan<'a> {
    target: &'a TriMesh3D,
    cutter: Cutter<'a>,
    options: SplitSpec,
    implicit: Option<crate::Expr>,
    closed: bool,
}

pub fn prepare_split<'a>(
    target: &'a TriMesh3D,
    mut cutter: Cutter<'a>,
    mut options: SplitSpec,
) -> Result<SplitPlan<'a>, SplitError> {
    if !(0.0..=180.0).contains(&options.crease_angle_deg) {
        return Err(SplitError::new("INVALID_ANGLE", "expected crease_angle_deg in [0, 180]"));
    }
    let count = target.validate().map_err(|e| SplitError::new("INVALID_MESH", format!("split input: {e}")))?;
    let mut implicit = None;
    let closed = boolean::closed_links(target, count);
    if options.solver == GeometrySolver::Auto {
        options.solver =
            if matches!(cutter, Cutter::Plane { .. }) { GeometrySolver::LightCut } else { GeometrySolver::Manifold };
    }
    if options.solver == GeometrySolver::Manifold && !closed {
        return Err(SplitError::new("SOLVER_INCOMPATIBLE", "Manifold requires a watertight target"));
    }
    match &mut cutter {
        Cutter::Plane { plane, spec } => {
            spec.validate()?;
            *plane = crate::geometry::clip::normalized_plane(*plane)
                .ok_or_else(|| SplitError::new("INVALID_PLANE", "expected finite nonzero plane normal"))?;
            if options.solver == GeometrySolver::Manifold && *spec != PlaneCutSpec::default() {
                return Err(SplitError::new("SOLVER_INCOMPATIBLE", "Manifold cannot apply LightCut overrides"));
            }
        }
        _ if options.solver == GeometrySolver::LightCut => {
            return Err(SplitError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts"))
        }
        Cutter::Mesh(m) => {
            if !boolean::is_watertight_mesh(m) {
                return Err(SplitError::new("SOLVER_INCOMPATIBLE", "Manifold requires a watertight cutter"));
            }
        }
        Cutter::Implicit { eq, spec } => {
            boolean::validate_implicit_spec(*spec, options.crease_angle_deg)?;
            implicit = Some(crate::Expr::parse_implicit(eq).map_err(|e| SplitError::new("INVALID_IMPLICIT_SPLIT", e))?);
            let (min, max) = boolean::mesh_aabb(target)?;
            let (_, _, edge, tol) = boolean::implicit_grid(min, max, *spec)?;
            spec.edge_length = Some(edge);
            spec.tolerance = Some(tol);
        }
    }
    Ok(SplitPlan { target, cutter, options, implicit, closed })
}

impl<'a> SplitPlan<'a> {
    pub fn parameters(&self) -> (Cutter<'a>, SplitSpec) {
        (self.cutter, self.options)
    }
    pub fn execute(self) -> Result<SplitResult, SplitError> {
        let Self { target, cutter, options: spec, implicit, closed } = self;
        let result = match cutter {
            Cutter::Plane { plane, .. } if spec.solver == GeometrySolver::Manifold => {
                boolean::split_by_plane_manifold(target, plane, spec.crease_angle_deg)
            }
            Cutter::Plane { plane, spec } => lightcut::cut_by_plane(target, plane, spec),
            Cutter::Mesh(m) => boolean::split_by_mesh_with(
                BoolSpec { solver: spec.solver, crease_angle_deg: spec.crease_angle_deg },
                target,
                m,
            ),
            Cutter::Implicit { eq, spec: cut } => boolean::split_by_implicit_with(
                cut,
                eq,
                implicit.ok_or_else(|| SplitError::new("INVALID_IMPLICIT_SPLIT", "missing compiled expression"))?,
                spec.crease_angle_deg,
                target,
            ),
        }?;
        let require_closed = closed && !matches!(cutter,Cutter::Plane{spec,..} if !spec.cut_cap);
        for (side, m) in [("negative", &result.negative), ("positive", &result.positive)] {
            let count =
                m.validate().map_err(|e| SplitError::new("INVALID_SPLIT_OUTPUT", format!("publish {side}: {e}")))?;
            if require_closed && !m.indices.is_empty() && !boolean::closed_links(m, count) {
                return Err(SplitError::new("INVALID_SPLIT_OUTPUT", format!("publish {side}: open or nonmanifold")));
            }
        }
        Ok(result)
    }
}
