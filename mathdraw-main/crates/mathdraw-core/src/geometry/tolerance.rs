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
    // Mesh scale, planarity and surface evaluation.
    pub(crate) const SCALE_FLOOR: f64 = 1e-14;
    /// Maximum deviation of a rigid frame pose from an orthonormal basis.
    pub const RIGID_POSE_EPS: f64 = 1e-9;
    pub(crate) const AFFINE_ROW_EPS: f64 = 1e-12;
    pub(crate) const REL_POSITION_EPS: f64 = 1e-9;
    pub(crate) const REL_WELD_EPS: f64 = 1e-8;
    pub(crate) const PLANE_COPLANAR_EPS: f64 = 1e-6;
    pub(crate) const GRID_INVERSE_REL_EPS: f64 = 1e-10;
    pub(crate) const FACE_DOUBLE_AREA_MIN: f64 = 1e-12;
    pub(crate) const WEIGHTED_NORMAL_LEN_SQ_MIN: f64 = 1e-12;
    pub(crate) const MESH_EXTENT_MIN: f64 = 1e-12;
    pub(crate) const POLE_RADIUS_RATIO: f64 = 1e-12;
    pub(crate) const RADIAL_LEN_MIN: f64 = 1e-12;

    // Cutting, construction and curve sampling.
    pub(crate) const LIGHTCUT_PLANE_EPS: f64 = 1e-8;
    pub(crate) const LIGHTCUT_MIN_RATIO: f64 = 1e-4;
    pub(crate) const LIGHTCUT_MAX_RATIO: f64 = 10.;
    pub(crate) const IMPLICIT_SPLIT_DIAG_MIN: f64 = 1e-6;
    pub(crate) const IMPLICIT_SPLIT_TOL_RATIO: f64 = 1e-4;
    pub(crate) const IMPLICIT_WALL_EPS_RATIO: f64 = 1e-3;
    pub(crate) const IMPLICIT_WALL_EPS_MIN: f64 = 1e-6;
    pub(crate) const IMPLICIT_WALL_ZERO_EPS: f64 = 1e-5;
    pub(crate) const FIELD3_DEGEN_CROSS_SQ_MIN: f64 = 1e-28;
    pub(crate) const FIELD3_GRAD_LEN_SQ_MIN: f64 = 1e-24;
    pub(crate) const FIELD3_NORMAL_LEN_SQ_MIN: f64 = 1e-12;
    pub const FIELD3_PROJ_AREA_SQ_RATIO_MIN: f64 = 1.0e-24;
    pub(crate) const SDF3_SURFACE_REL_EPS: f64 = 1e-11;
    pub(crate) const SDF3_SURFACE_MIN_EPS: f64 = 1e-12;
    pub(crate) const SDF3_DIPOLE_DIST_MIN: f64 = 1e-12;
    pub(crate) const SDF3_CORNER_EDGE_MIN: f64 = 1e-20;
    pub(crate) const SDF3_AREA_SUM_MIN: f64 = 1e-24;
    pub(crate) const EXTRUDE_HEIGHT_MIN: f64 = 1e-6;
    pub(crate) const SSI_AXIS_STEP_MIN: f64 = 1e-12;
    pub(crate) const ARC_LENGTH_MIN: f64 = 1e-12;
    pub(crate) const PROFILE_CLOSURE_EPS: f64 = 1e-9;
    pub(crate) const PROFILE_TANGENT_LEN_MIN: f64 = 1e-12;
    pub(crate) const SWEEP_CLOSURE_EPS: f64 = 1e-4;
    pub(crate) const SWEEP_CLOSURE_MIN: f64 = 1e-9;
    pub(crate) const SWEEP_POLE_REL_EPS: f64 = 1e-10;
    pub(crate) const RMF_CHORD_LEN_SQ_MIN: f64 = 1e-12;
    pub(crate) const MARKER_TANGENT_STEP: f64 = 0.05;
    pub(crate) const MARKER_LENGTH_MIN: f64 = 1e-9;
    pub(crate) const TRIM_ENDPOINT_EPS: f64 = 1e-9;
    pub(crate) const TRIM_REMAINDER_MIN: f64 = 1e-6;

    // Camera clipping and depth ordering.
    pub const NEAR_PLANE_MIN: f64 = 1e-6;
    pub(crate) const CLIP_SPAN_MIN: f64 = 1e-3;
    pub(crate) const ORTHO_HALF_HEIGHT_MIN: f64 = 1e-3;
    pub(crate) const CLIP_DEPTH_DELTA_MIN: f64 = 1e-12;
    pub const PROJECTION_W_MIN: f64 = 1e-12;
    pub(crate) const PERSPECTIVE_DEPTH_MIN: f64 = 1e-12;
    pub(crate) const NEWELL_PLANE_EPS: f64 = 1e-5;
    pub(crate) const RASTER_DEPTH_EPS: f64 = 1e-8;
    pub(crate) const DEPTH_TIE_REL_EPS: f64 = 1e-10;
    pub(crate) const DEPTH_OCCLUDE_REL_EPS: f64 = 1e-8;
    pub(crate) const DECAL_DEPTH_REL_EPS: f64 = 1e-7;

    // Hidden lines and silhouettes.
    pub(crate) const HLR_PIERCE_DEFAULT: f64 = 1e-4;
    pub(crate) const HLR_SEGMENT_MIN: f64 = 1e-9;
    pub(crate) const HLR_RAY_MIN: f64 = 1e-6;
    pub(crate) const SIL_SEG_RATIO_SQ: f64 = 1e-4;
    pub(crate) const SIL_HIT_DISTANCE_SQ_MIN: f64 = 1e-12;

    // Installation and CAS self-checks.
    pub const BOUNDS_CHECK_EPS: f64 = 1e-8;
    pub const CAS_POINT_CHECK_EPS: f64 = 1e-7;

    pub fn for_mesh(mesh: &crate::TriMesh3D) -> Self {
        let (lo, hi) = mesh.bounding_box();
        let scale = glam::DVec3::from_array(lo).distance(glam::DVec3::from_array(hi));
        Self::from_scale(scale, &TuningSpec::default())
    }

    pub fn from_scale(scale: f64, tuning: &TuningSpec) -> Self {
        let s = scale.abs().max(Self::SCALE_FLOOR);
        let position_eps = Self::REL_POSITION_EPS * s;
        let weld_eps = Self::REL_WELD_EPS * s;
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

    pub(crate) fn depth_order_eps(max_z: f64) -> f64 {
        max_z.abs().max(1.0) * Self::DEPTH_TIE_REL_EPS
    }
}

/// Directions, normal comparisons and angles in radians.
pub(crate) mod angular {
    pub(crate) const PLANAR_NORMAL_COS_MIN: f64 = 0.9999;
    pub(crate) const MARKER_ANTIPARALLEL_COS: f64 = -0.9999;
    pub(crate) const CONTOUR_STRAIGHT_COS: f64 = 0.999994;
    pub(crate) const CONTOUR_MITER_COS_MIN: f64 = 0.45;
    pub(crate) const CREASE_TANGENT_COS_MIN: f64 = 0.5;
    pub(crate) const CREASE_NORMAL_COS: f64 = 0.90;
    pub(crate) const PARALLEL_DOT_EPS: f64 = 1e-9;
    pub(crate) const SAFE_UP_COS_MAX: f64 = 0.995;
    pub(crate) const NORMAL_DIFF_SQ_EPS: f64 = 1e-20;
    pub(crate) const VIEW_DOT_EPS: f64 = 1e-6;
    pub(crate) const FULL_TURN_SNAP_RAD: f64 = 1e-4;
    pub(crate) const TWIST_ZERO_RAD: f64 = 1e-6;
    pub(crate) const SIL_VIEW_BIAS: f64 = 1e-7;
    pub(crate) const SIL_ZERO_CLAMP: f64 = 1e-11;
    pub(crate) const JACOBIAN_REL_DET_EPS: f64 = 1e-12;
    pub(crate) const DIRECTION_LEN_SQ_MIN: f64 = 1e-12;
    pub(crate) const DIRECTION_LEN_MIN: f64 = 1e-12;
    pub(crate) const REVOLVE_SPAN_MIN_RAD: f64 = 1e-12;
    pub(crate) const RMF_REFLECTION_LEN_SQ_MIN: f64 = 1e-12;
    pub(crate) const MITER_BISECTOR_LEN_MIN: f64 = 1e-6;
    pub(crate) const SIL_DOT_DELTA_MIN: f64 = 1e-12;
}

/// Curve parameters, barycentric coordinates and UV domains.
pub(crate) mod parametric {
    pub(crate) const UV_CELL_SPAN_SQ_MIN: f32 = 1e-18;
    pub(crate) const MARKER_ENDPOINT_EPS: f64 = 0.001;
    pub(crate) const SPAN_EPS: f64 = 1e-12;
    pub(crate) const T_DEDUP_EPS: f64 = 1e-10;
    pub(crate) const T_SEG_MIN: f64 = 1e-10;
    pub(crate) const UV_SEAM_EPS: f64 = 1e-6;
    pub(crate) const NEWTON_STEP_SQ_EPS: f64 = 1e-24;
    pub(crate) const BARY_EPS: f64 = 1e-9;
    pub(crate) const BARY_LOOSE_EPS: f64 = 1e-4;
    pub(crate) const WRAP_DEDUP_SQ_EPS: f64 = 1e-14;
    pub(crate) const WRAP_MIN_SUBDIV: f64 = 1e-3;
    pub(crate) const CHART_SPAN_MIN: f64 = 1e-14;
    pub(crate) const CELL_OVERLAP_EPS: f64 = 1e-6;
}

/// Scalar fields, equation residuals and derivatives in function units.
pub mod scalar {
    pub(crate) const SSI_DEFAULT_TOL: f64 = 1e-10;
    /// Minimum cosine of the angle between consecutive SSI tangents (about 14 degrees).
    pub(crate) const SSI_TURN_COS_MIN: f64 = 0.97;
    /// Maximum projection correction as a fraction of the predictor step.
    pub(crate) const SSI_CORRECTION_RATIO: f64 = 0.25;
    /// Resolve each step above the position uncertainty from nearly parallel normals.
    pub(crate) const SSI_RESOLUTION_FACTOR: f64 = 8.0;
    pub(crate) const SSI_STEP_HALVINGS: usize = 24;
    pub(crate) const SSI_CLOSE_RATIO: f64 = 0.85;
    pub(crate) const SSI_ANCHOR_RATIO: f64 = 0.9;
    pub const CAS_DEFAULT_RESIDUAL: f64 = 1e-9;
    pub const CAS_CHECK_RESIDUAL: f64 = 1e-8;
    pub(crate) const COLORMAP_RANGE_MIN: f64 = 1e-12;
    pub(crate) const SSI_GRAM_DET_MIN: f64 = 1e-14;
}

/// Asset coordinates before normalization and placement in physical points.
pub(crate) mod asset {
    pub(crate) const FORMULA_DEDUP: f64 = 1e-7;
    pub(crate) const STROKE_MITER_DEFAULT: f64 = 4.0;
    pub(crate) const RING_DEDUP_SQ: f64 = 1e-10;
    pub(crate) const CONTOUR_CLOSE: f64 = 1e-6;
    pub(crate) const EXTENT_MIN: f64 = 1e-6;
}

/// 2D mathematical region regularization, curve flattening, and field extraction tolerances.
pub(crate) mod region2 {
    pub(crate) const CURVE_CHORD_REL_TOL: f64 = 1e-4;
    pub(crate) const CURVE_CHORD_MIN_TOL: f64 = 1e-9;
    pub(crate) const POINT_DEDUP_REL_EPS: f64 = 1e-10;
    pub(crate) const RING_DOUBLE_AREA_REL_MIN: f64 = 1e-12;
    pub(crate) const BOUNDARY_REL_EPS: f64 = 1e-7;
    pub(crate) const FIELD_CHAIN_QUANT_REL_EPS: f64 = 1e-9;
    pub(crate) const ARC_MIN_LEN: f64 = 1e-12;
    pub(crate) const ARC_DENOM_MIN: f64 = 1e-18;
}

/// 2D physical print-space tolerances (PostScript pt).
pub struct ScreenTolerancePt;

impl ScreenTolerancePt {
    /// Bound explicitly expanded colored intervals per panel. Native dashes stay compact.
    pub const MAX_COLOR_DASH_INTERVALS: usize = 2_000_000;
    pub(crate) const CONTOUR_DEDUP_PT: f64 = 0.03;
    pub(crate) const CONTOUR_DOUBLE_AREA_MIN_PT2: f64 = 0.05;
    pub(crate) const CONTOUR_PROBE_RATIO: f64 = 0.05;
    pub(crate) const CONTOUR_PROBE_MIN_PT: f64 = 0.02;
    pub(crate) const CONTOUR_PROBE_MAX_PT: f64 = 0.25;
    pub(crate) const GOURAUD_BLEED_PT: f64 = 0.50;
    pub(crate) const CONTOUR_SNAP_PT: f64 = 1e-5;
    pub(crate) const SPIKE_PRUNE_PT: f64 = 1e-4;
    pub(crate) const OVERLAP_AREA_PT2: f64 = 1e-10;
    pub(crate) const TRI_AREA_MIN_PT2: f64 = 1e-8;
    pub(crate) const GRID_SPAN_MIN_PT: f64 = 1e-8;
    pub(crate) const SIMPLIFY_KEEP_END_PT: f64 = 1e-3;
    pub(crate) const EDGE_LEN_MIN_PT: f64 = 1e-6;
    pub(crate) const SAMPLE_SNAP_SQ_PT2: f64 = 1e-4;
    pub(crate) const SEG_LEN_SQ_MIN_PT2: f64 = 1e-10;
    pub const PDF_RASTER_MIN_PT: f32 = 1e-4;
    pub const PDF_SHADING_MIN_PT: f32 = 1e-3;
    pub(crate) const RASTER_SPAN_MIN_PT: f64 = 1e-6;
    pub(crate) const TRI_DOUBLE_AREA_MIN_PT2: f64 = 1e-12;
    pub(crate) const ARC_LENGTH_MIN_PT: f64 = 1e-9;
    pub(crate) const ARC_DENOMINATOR_MIN_PT4: f64 = 1e-12;
    pub(crate) const WRAPPED_DOUBLE_AREA_MIN_PT2: f64 = 1e-10;
    pub(crate) const CONTAINMENT_DET_MIN_PT2: f64 = 1e-10;
    pub(crate) const NORMALIZE_LEN_MIN_PT: f64 = 1e-9;
    pub(crate) const INTERSECTION_DET_MIN_PT2: f64 = 1e-10;
    pub(crate) const NEWELL_SEPARATION_PT: f64 = 1e-4;
    pub(crate) const CREASE_FIT_ERR_PT: f64 = 0.1;
    pub(crate) const CREASE_FIT_HANDLE_MIN_RATIO: f64 = 1e-4;
    pub(crate) const CREASE_FIT_HANDLE_MAX_RATIO: f64 = 0.75;
    pub(crate) const CREASE_COLLINEAR_DIST_SQ_PT2: f64 = 1e-4;
}

pub(crate) mod seam {
    pub const DISPLACEMENT_RATIO: f64 = 0.08;
    pub(crate) const COLOR_SEAM_EPS: f32 = 1e-4;
    /// Minimum squared area ratio relative to max 1-ring triangle area below which a facet is treated as a sliver.
    pub const ONE_RING_SLIVER_AREA_SQ_RATIO: f64 = 1.0e-2;
    /// Absolute floor for 1-ring sliver squared area.
    pub const ONE_RING_SLIVER_AREA_SQ_FLOOR: f64 = 1.0e-20;
    /// Minimum retained squared area ratio after seam reprojection.
    pub const ONE_RING_MIN_AREA_SQ_RATIO: f64 = 1.0e-10;
    /// Minimum squared radius ratio for non-tangent sphere-plane circle intersection.
    pub const SPHERE_PLANE_MIN_RADIUS_SQ_RATIO: f64 = 1.0e-8;
    /// Floor for normalized SSI residual tolerance.
    pub const SSI_RESIDUAL_TOL_FLOOR: f64 = 1.0e-12;
    pub(crate) const ANALYTIC_RADIUS_MIN: f64 = 1e-12;
    pub(crate) const ANALYTIC_CONVERGE_EPS: f64 = 1e-10;
    pub(crate) const MEDIAN_EDGE_MIN: f64 = 1e-9;
    pub(crate) const SIL_CROSS_PARAM_PAD: f64 = 1e-4;
}

/// Display-list vectorization, PCA channel projection, and RDO curve fitting tolerances.
pub mod transform {
    pub const RGB_CHROMA_MIN: f64 = 1e-8;
    pub const RGB_CHANNEL_TIE_EPS: f64 = 1e-12;
    pub const PCA_TRACE_MIN: f64 = 1e-8;
    pub const PCA_NORM_MIN: f64 = 1e-15;
    pub const SCALAR_SPAN_MIN: f64 = 1e-9;
    pub const ISO_WEIGHT_MIN: f64 = 1e-8;
    pub const ISO_STEP_EPS: f64 = 1e-12;
    pub const ISO_BOUNDARY_EPS: f64 = 1e-6;
    pub const VIEWPORT_MATCH_EPS: f64 = 1e-4;
    pub const RDO_CHORD_LEN_SQ_MIN: f64 = 1e-12;
    pub const RDO_TANGENT_LEN_MIN: f64 = 1e-6;
    pub const RDO_FIT_DET_MIN: f64 = 1e-12;
    pub const VIS2D_MIN_AREA_PT2: f64 = 1e-4;
    pub const VIS2D_EDGE_EPS: f64 = 1e-9;
}
