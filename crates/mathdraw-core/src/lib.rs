pub mod geometry;
pub mod mapping;
pub mod operations;
pub mod primitives;
pub mod process;
pub mod scene;
pub mod visibility;

// Re-export module aliases so internal and downstream paths remain 100% compatible.
pub use geometry::{mesh, mesh_io, surface, tolerance, types};
pub use mapping::{asset, formula, raster_proj, text, wrap};
pub use operations::{boolean, lightcut, project, region2, sdf3, split, ssi};
pub use primitives::{expr, field3, markers, path2d, solids, sweep};
pub use visibility::{camera, clip_contour, context, hlr, newell, silhouette};

pub use asset::{
    extract_pdf_page, group_rings_with_holes, load_asset_auto, load_pdf_doc, load_raster_image, load_svg_bytes,
    load_svg_bytes_with, load_svg_file, PdfDocData,
};
pub use boolean::{boolean_meshes, boolean_meshes_checked, boolean_meshes_with, is_watertight_mesh, BoolOp, BoolSpec};
pub use camera::{CameraSpec, Projection};
pub use context::VisibilityContext;
pub use expr::{
    BinaryOp, EvalError, Expr, Jet3, MathConstant, Number, NumericFunction, NumericWorkspace, ScalarFunction, UnaryOp,
};
pub use field3::{
    mesh_from_field3, mesh_from_field3_par, mesh_from_implicit_par, validate_field3_spec, Field3Error, Field3Spec,
    FieldBoundaryMode, MAX_FIELD3_BYTES, MAX_FIELD3_SAMPLES, MAX_FIELD3_TRIS,
};
pub use formula::{CompiledFormula, DvisvgmProvider, FormulaBackend, FormulaProvider, TypstProvider, VectorLayout2D};
pub use geometry::edge::{
    EdgeConstraint, EdgeKey, EdgeReconstruction, EdgeRecord, EdgeRole, EdgeTable, ViewEdgeOrigin,
};
pub use geometry::topology::{validate_mesh, MeshValidationError, TopologyMap};
pub use hlr::{
    clip_curve_hlr, clip_curve_hlr_colored, clip_curve_hlr_colored_with_tuning, clip_curve_hlr_with_ctx,
    CurveSegment2D, HlrCurveResult,
};
pub use markers::{
    eval_polyline_point_tangent, project_screen_marker, CurveMarker, Marker3D, MarkerKind, ScreenMarkerSpec,
};
pub use mesh::{intersect_curve_surface, CylinderSpec, MeshVertex, ParamSurfaceGrid, SphereSpec, TriMesh3D};
pub use mesh_io::{load_mesh_file, parse_obj_bytes, parse_stl_bytes, MeshImportSpec};
pub use newell::{sort_newell_scc, tarjan_scc, NewellTri};
pub use operations::unwrap::{unwrap_items, UVItem, UVView};
pub use path2d::{
    build_path2d_asset, flatten_cmd_to_pdf_ops, parse_svg_path_asset, parse_svg_path_asset_with, path_cmds_to_svg_d,
    Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, StampContent, StampedAsset2D,
};
pub use primitives::region::{ExtrudeSpec, ProfileRegion};
pub use project::{project_curve_onto_plane, project_mesh_onto_plane};
pub use raster_proj::{project_label_3d, Label3D, ProjectedRaster2D};
pub use region2::{
    mesh_from_region, region_bool, region_from_asset, region_from_field, region_from_path, region_sign,
    region_signed_distance, Field2Spec, FillRule, PointClass, Region2Data, RegionOp,
};
pub use scene::{
    Curve3D, Ink, LightingSpec, Paint, ProjectedCurve2D, ProjectedPoly2D, ProjectedTri2D, RenderedScene2D, Scene3D,
    SceneMesh,
};
pub use sdf3::{
    mesh_signed_distance3_grid_par, mesh_signed_distance3_points_par, MeshSdfAccel, SdfError, SdfSignMode,
    MAX_SDF_QUERY_POINTS,
};
pub use silhouette::{
    extract_crease_edges_hlr, extract_crease_edges_hlr_with_tuning, extract_smooth_silhouettes,
    extract_smooth_silhouettes_hlr, extract_smooth_silhouettes_hlr_with_tuning, CubicBezier2D,
};
pub use solids::{
    build_cone, build_instanced_mesh, build_loft, build_polyhedron, build_revolve, build_revolve_with, eval_colormap,
    Colormap, ConeSpec,
};
pub use split::{split_mesh, Cutter, ImplicitCutSpec, PlaneCutSpec, SplitError, SplitResult, SplitSpec};
pub use ssi::{
    gauss_newton_project, intersect_implicit_exprs, intersect_implicit_surfaces, validate_ssi_singularity_candidates,
    SsiSpec,
};
pub use surface::{
    normalize_implicit_eval, AffinePlacement, ChartDomain, ChartError, FaceSource, GridSurface, ImplicitEval,
    ImplicitSurface, RetainedDomain, SurfaceGeometry, SurfaceId, SurfaceInstance, SurfaceKind, TransformError,
};
pub use sweep::{sweep_profile, sweep_profile_with_tangents, Profile2D, SweepSpec};
pub use tolerance::{ScreenTolerancePt, WorldTolerance};
pub use types::{
    Asset2D, AssetFlattenSpec, ColorRgba, GeomHandle, GeomInput, GeometrySolver, LineCap, LineJoin, MaterialSpec,
    MeshEdge, PeriodicRange, PrimitiveSpec, RasterImage2D, RevolveSpec, ShadingMode, StrokeStyle, TransparencyMode,
    TuningSpec, UVRect, VectorShape2D,
};
pub use visibility::FogSpec;
pub use visibility::{LineVisibility, Opacity, RenderSpec};
pub use wrap::{
    wrap_asset_onto_host, wrap_onto_host, wrap_raster_onto_host, wrap_region_onto_host, Decal, Polygon2D, WrapSpec,
    WrapStyle, WrappedAsset3D, WrappedPolygon3D, WrappedRaster3D,
};

pub use crate::operations::extrude::mesh_extrude;
