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
#[serde(default)]
pub struct PlaneCutSpec {
    pub cut_cap: bool,
    pub plane_eps: f64,
    pub cap_weld_eps: f64,
}

impl PlaneCutSpec {
    pub fn validate(&self) -> Result<(), SplitError> {
        if !self.plane_eps.is_finite() || self.plane_eps <= 0.0 {
            return Err(SplitError::new("INVALID_TOLERANCE", "plane_eps must be finite and positive"));
        }
        if !self.cap_weld_eps.is_finite() || self.cap_weld_eps <= 0.0 {
            return Err(SplitError::new("INVALID_TOLERANCE", "cap_weld_eps must be finite and positive"));
        }
        Ok(())
    }
}

impl Default for PlaneCutSpec {
    fn default() -> Self {
        Self {
            cut_cap: true,
            plane_eps: WorldTolerance::LIGHTCUT_PLANE_EPS,
            cap_weld_eps: WorldTolerance::LIGHTCUT_WELD_EPS,
        }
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
    if !(0.0..=180.0).contains(&spec.crease_angle_deg) {
        return Err(SplitError::new("INVALID_ANGLE", "expected crease_angle_deg in [0, 180]"));
    }
    match cutter {
        Cutter::Plane { plane, spec: cut_spec } => split_plane(target, plane, cut_spec, spec),
        Cutter::Mesh(cutter_mesh) => {
            if spec.solver == GeometrySolver::LightCut {
                return Err(SplitError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts"));
            }
            boolean::split_by_mesh_with(
                BoolSpec { solver: spec.solver, crease_angle_deg: spec.crease_angle_deg },
                target,
                cutter_mesh,
            )
        }
        Cutter::Implicit { eq, spec: cut_spec } => {
            if spec.solver == GeometrySolver::LightCut {
                return Err(SplitError::new("SOLVER_INCOMPATIBLE", "LightCut only supports plane cuts"));
            }
            boolean::split_by_implicit_with(cut_spec, eq, spec.crease_angle_deg, target)
        }
    }
}

fn split_plane(
    target: &TriMesh3D,
    plane: [f64; 4],
    cut_spec: PlaneCutSpec,
    spec: SplitSpec,
) -> Result<SplitResult, SplitError> {
    cut_spec.validate()?;
    let Some(norm_plane) = crate::geometry::clip::normalized_plane(plane) else {
        return Err(SplitError::new("INVALID_PLANE", "expected finite nonzero plane normal"));
    };
    if spec.solver == GeometrySolver::Manifold {
        let defaults = PlaneCutSpec::default();
        if !cut_spec.cut_cap
            || cut_spec.plane_eps != defaults.plane_eps
            || cut_spec.cap_weld_eps != defaults.cap_weld_eps
        {
            return Err(SplitError::new(
                "SOLVER_INCOMPATIBLE",
                "Manifold cannot apply LightCut cap or tolerance overrides",
            ));
        }
        return boolean::split_by_plane_manifold(target, norm_plane, spec.crease_angle_deg);
    }
    Ok(lightcut::cut_by_plane(target, norm_plane, cut_spec))
}
