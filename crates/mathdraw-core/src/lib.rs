pub mod boolean;
pub mod camera;
pub mod expr;
pub mod formula;
pub mod hlr;
pub mod lightcut;
pub mod mesh;
pub mod newell;
pub mod project;
pub mod scene;
pub mod silhouette;
pub mod ssi;
pub mod sweep;
pub mod types;
pub mod wrap;

pub use boolean::{boolean_meshes, is_watertight_mesh, split_by_plane_manifold, BoolOp};
pub use camera::{CameraSpec, Projection};
pub use expr::{Expr, Jet3};
pub use formula::{DvisvgmProvider, FormulaProvider, VectorLayout2D};
pub use hlr::{clip_curve_hlr, CurveSegment2D, HlrCurveResult};
pub use lightcut::{cut_by_plane, CutOptions, CutResult};
pub use mesh::{CylinderSpec, MeshVertex, SphereSpec, TriMesh3D};
pub use newell::{sort_newell_scc, tarjan_scc, NewellTri};
pub use project::{project_curve_onto_plane, project_mesh_onto_plane, unwrap_uv_scene};
pub use scene::{
    Curve3D, LightingSpec, ProjectedCurve2D, ProjectedPoly2D, ProjectedTri2D, RenderedScene2D,
    Scene3D, SceneMesh, SceneWrappedPoly,
};
pub use silhouette::{
    extract_crease_edges_hlr, extract_smooth_silhouettes, extract_smooth_silhouettes_hlr, CubicBezier2D,
};
pub use ssi::{gauss_newton_project, intersect_implicit_surfaces, SsiConfig};
pub use sweep::{sweep_profile, Profile2D, SweepOptions};
pub use types::{
    ColorRgba, GeomHandle, GeomInput, GeometrySolver, MaterialSpec, ParametricHost, PeriodicRange,
    PrimitiveSpec, ShadingMode, StrokeStyle, TransparencyMode, UVRect,
};
pub use wrap::{wrap_onto_cylinder, Polygon2D, WrapOptions, WrappedPolygon3D};
