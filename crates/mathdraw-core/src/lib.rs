pub mod camera;
pub mod hlr;
pub mod lightcut;
pub mod mesh;
pub mod scene;
pub mod types;
pub mod wrap;

pub use camera::{CameraSpec, Projection};
pub use hlr::{clip_curve_hlr, CurveSegment2D, HlrCurveResult};
pub use lightcut::{cut_by_plane, CutOptions, CutResult};
pub use mesh::{CylinderSpec, MeshVertex, TriMesh3D};
pub use scene::{
    Curve3D, LightingSpec, ProjectedCurve2D, ProjectedPoly2D, ProjectedTri2D, RenderedScene2D,
    Scene3D, SceneMesh, SceneWrappedPoly,
};
pub use types::{
    ColorRgba, GeomHandle, GeomInput, GeometrySolver, MaterialSpec, ParametricHost, PeriodicRange,
    PrimitiveSpec, ShadingMode, StrokeStyle, TransparencyMode, UVRect,
};
pub use wrap::{wrap_onto_cylinder, Polygon2D, WrapOptions, WrappedPolygon3D};
