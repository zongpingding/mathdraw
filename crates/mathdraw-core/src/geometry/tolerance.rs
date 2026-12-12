use crate::types::TuningSpec;

/// Scale-aware tolerances derived from scene/mesh characteristic length `scale`.
#[derive(Debug, Clone, Copy)]
pub struct WorldTolerance {
    pub position_eps: f64,
    pub weld_eps: f64,
    pub degen_area_eps: f64,
    pub hlr_ray_bias: f64,
    pub hlr_pierce_eps: f64,
    pub sil_open_bias: f64,
    pub sil_smooth_norm: f64,
    pub sil_smooth_view: f64,
}

impl WorldTolerance {
    pub fn for_mesh(mesh: &crate::TriMesh3D) -> Self {
        let (lo, hi) = mesh.bounding_box();
        let scale = glam::DVec3::from_array(lo).distance(glam::DVec3::from_array(hi));
        Self::from_scale(scale, &TuningSpec::default())
    }
    pub fn from_scale(scale: f64, tuning: &TuningSpec) -> Self {
        let s = scale.abs().max(1e-14);
        let position_eps = 1e-9 * s;
        let weld_eps = 1e-8 * s;
        Self {
            position_eps,
            weld_eps,
            degen_area_eps: position_eps * position_eps,
            hlr_ray_bias: (tuning.hlr_ray_bias * s).max(tuning.hlr_ray_bias_min),
            hlr_pierce_eps: tuning.hlr_pierce_eps,
            sil_open_bias: tuning.sil_open_ray_bias * s,
            sil_smooth_norm: tuning.sil_smooth_normal_bias * s,
            sil_smooth_view: tuning.sil_smooth_view_bias * s,
        }
    }
}

/// Dimensionless angular and unit-vector tolerances.
pub mod angular {
    pub const UNIT_VEC_LEN_EPS: f64 = 1e-12;
    pub const PARALLEL_DOT_EPS: f64 = 1e-9;
    pub const SAFE_UP_COS_MAX: f64 = 0.995;
}

/// Parametric [0, 1] and UV domain tolerances.
pub mod parametric {
    pub const SPAN_EPS: f64 = 1e-12;
    pub const T_DEDUP_EPS: f64 = 1e-10;
    pub const T_SEG_MIN: f64 = 1e-10;
    pub const UV_SEAM_EPS: f64 = 1e-6;
    pub const RESIDUAL_EPS: f64 = 1e-9;
}

/// 2D physical print-space tolerances (PostScript pt).
#[derive(Debug, Clone, Copy)]
pub struct ScreenTolerancePt {
    pub simplify_pt: f64,
    pub anti_seam_bevel_pt: f64,
    pub gouraud_bleed_pt: f64,
    pub contour_snap_pt: f64,
}

impl ScreenTolerancePt {
    pub const GOURAUD_BLEED_PT: f64 = 0.50;
    pub const CONTOUR_SNAP_PT: f64 = 1e-5;
    pub fn from_tuning(tuning: &TuningSpec) -> Self {
        Self {
            simplify_pt: tuning.sil_simplify_pt,
            anti_seam_bevel_pt: tuning.anti_seam_bevel_pt as f64,
            gouraud_bleed_pt: 0.50,
            contour_snap_pt: 1e-5,
        }
    }
}

/// Quantize in a local frame so large world translations do not saturate the keys.
pub(crate) struct PositionGrid {
    origin: glam::DVec3,
    step: f64,
}

impl PositionGrid {
    pub(crate) fn new(points: impl Iterator<Item = glam::DVec3>) -> Self {
        let inf = glam::DVec3::splat(f64::INFINITY);
        let (lo, hi) = points.fold((inf, -inf), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let tol = WorldTolerance::from_scale(hi.distance(lo), &TuningSpec::default());
        Self { origin: lo, step: tol.weld_eps }
    }

    pub(crate) fn key(&self, p: glam::DVec3) -> (i64, i64, i64) {
        let q = ((p - self.origin) / self.step).round();
        (q.x as i64, q.y as i64, q.z as i64)
    }
}
