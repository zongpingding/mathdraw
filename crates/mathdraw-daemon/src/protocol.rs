use mathdraw_core::{
    BoolOp, ColorRgba, GeometrySolver, MaterialSpec, PrimitiveSpec, Profile2D, StrokeStyle,
    SweepOptions, UVRect,
};
use mathdraw_core::{GeomHandle, GeomInput};
use serde::{Deserialize, Serialize};

/// Error payload returned by mathdraw-daemon on failed RPC execution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineError {
    pub code: String,
    pub message: String,
}

impl EngineError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// Wire options for plane cutting.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RpcCutOptions {
    pub cut_cap: bool,
}

/// Wire options for 2D-to-3D surface wrapping.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RpcWrapOptions {
    pub wrap_lift: f64,
    pub max_subdiv_step: f64,
}

/// Wire specification for a single mesh entry in Scene3DRef.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneMeshRef {
    pub target: GeomInput,
    pub translate: [f64; 3],
    pub material: MaterialSpec,
    pub silhouette_stroke: Option<StrokeStyle>,
    #[serde(default)]
    pub hidden_silhouette_stroke: Option<StrokeStyle>,
}

/// Wire specification for a 3D polyline curve.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Curve3DRef {
    pub points: Vec<[f64; 3]>,
    pub visible_stroke: StrokeStyle,
    pub hidden_stroke: Option<StrokeStyle>,
}

/// Wire lighting specification.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct LightingRef {
    pub dir: [f64; 3],
    pub ambient: f32,
    pub diffuse: f32,
}

/// Wire camera specification (supports both perspective and orthographic modes).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CameraRef {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub fov_y_deg: f64,
    #[serde(default)]
    pub ortho_half_height: Option<f64>,
}

/// Wire 3D scene description sent to Render2D or ExportGltf.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scene3DRef {
    pub meshes: Vec<SceneMeshRef>,
    pub curves: Vec<Curve3DRef>,
    pub wrapped_polys: Vec<GeomHandle>,
    pub lighting: LightingRef,
    pub camera: CameraRef,
}

/// Composable 2D physical-pt layout tree referencing rendered panels in daemon memory.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Diagram2DRef {
    Panel {
        id: u64,
        width_pt: f64,
        height_pt: f64,
    },
    HCat {
        items: Vec<Diagram2DRef>,
    },
    VCat {
        items: Vec<Diagram2DRef>,
    },
    StrutX {
        width_pt: f64,
    },
    StrutY {
        height_pt: f64,
    },
}

/// Immediate Unix Domain Socket RPC request (MessagePack).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum RpcRequest {
    RegisterPrimitive {
        spec: PrimitiveSpec,
    },
    CutByPlane {
        target: GeomInput,
        plane: [f64; 4],
        solver: GeometrySolver,
        opts: RpcCutOptions,
    },
    BoolOp {
        bool_op: BoolOp,
        a: GeomInput,
        b: GeomInput,
        solver: GeometrySolver,
    },
    ProjectMesh {
        target: GeomInput,
        plane: [f64; 4],
        #[serde(default)]
        dir: Option<[f64; 3]>,
    },
    UnwrapUv {
        host: GeomInput,
        curves: Vec<Curve3DRef>,
        viewport_pt: [f64; 2],
    },
    TexLayout {
        source: String,
    },
    WrapOnto {
        host: GeomInput,
        rect: UVRect,
        opts: RpcWrapOptions,
        path: Vec<[f64; 2]>,
        fill_visible: ColorRgba,
        fill_hidden: Option<ColorRgba>,
    },
    Sweep {
        spine: Vec<[f64; 3]>,
        profile: Profile2D,
        opts: SweepOptions,
    },
    IntersectSurfaces {
        eq1: String,
        eq2: String,
        bbox_min: [f64; 3],
        bbox_max: [f64; 3],
        grid_res: usize,
        #[serde(default)]
        timeout_ms: Option<u64>,
    },
    Render2D {
        viewport_pt: [f64; 2],
        scene: Scene3DRef,
    },
    ExportPdf {
        path: String,
        diagram: Diagram2DRef,
        emit_pdf_tex: bool,
    },
    ExportSvg {
        path: String,
        diagram: Diagram2DRef,
    },
    ExportGltf {
        path: String,
        scene: Scene3DRef,
    },
    EndSession,
}

/// Immediate Unix Domain Socket RPC response (MessagePack).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum RpcResponse {
    Handle {
        handle: GeomHandle,
    },
    CutHandles {
        lower: GeomHandle,
        upper: GeomHandle,
    },
    CurveBranches {
        branches: Vec<Vec<[f64; 3]>>,
        singularities: Vec<[f64; 3]>,
    },
    FormulaLayout {
        width_pt: f64,
        height_pt: f64,
        paths: Vec<Vec<[f64; 2]>>,
    },
    Diagram {
        diagram: Diagram2DRef,
    },
    Ok,
    Err {
        error: EngineError,
    },
}
