pub mod camera;
pub mod expr;
pub mod hlr;
pub mod lightcut;
pub mod mesh;
pub mod scene;
pub mod silhouette;
pub mod ssi;
pub mod sweep;
pub mod types;
pub mod wrap;

pub use camera::{CameraSpec, Projection};
pub use expr::{Expr, Jet3};
pub use hlr::{clip_curve_hlr, CurveSegment2D, HlrCurveResult};
pub use lightcut::{cut_by_plane, CutOptions, CutResult};
pub use mesh::{CylinderSpec, MeshVertex, SphereSpec, TriMesh3D};
pub use scene::{
    Curve3D, LightingSpec, ProjectedCurve2D, ProjectedPoly2D, ProjectedTri2D, RenderedScene2D,
    Scene3D, SceneMesh, SceneWrappedPoly,
};
pub use silhouette::{extract_smooth_silhouettes, CubicBezier2D};
pub use ssi::{gauss_newton_project, intersect_implicit_surfaces, SsiConfig};
pub use sweep::{sweep_profile, Profile2D, SweepOptions};
pub use types::{
    ColorRgba, GeomHandle, GeomInput, GeometrySolver, MaterialSpec, ParametricHost, PeriodicRange,
    PrimitiveSpec, ShadingMode, StrokeStyle, TransparencyMode, UVRect,
};
pub use wrap::{wrap_onto_cylinder, Polygon2D, WrapOptions, WrappedPolygon3D};
