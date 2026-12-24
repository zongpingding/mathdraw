use mathdraw_core::text::{FontSpec, PositionedGlyph, PositionedRunSpec, TextMetrics, TextSpec};
use mathdraw_core::{
    AssetFlattenSpec, BoolOp, ColorRgba, FillRule, GeometrySolver, MaterialSpec, MeshImportSpec, Path2DItem, PathCmd,
    PrimitiveSpec, Profile2D, ProfileRegion, RegionOp, RevolveSpec, StrokeStyle, SweepSpec, TuningSpec, UVRect,
};
use mathdraw_core::{GeomHandle, GeomInput};
use serde::{Deserialize, Serialize};

pub use mathdraw_daemon::CORE_RPC_VERSION;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum RpcSolver {
    #[default]
    Auto,
    LightCut,
    Manifold,
    Cgal,
}

impl RpcSolver {
    pub fn resolve(self) -> Result<GeometrySolver, EngineError> {
        match self {
            Self::Auto => Ok(GeometrySolver::Auto),
            Self::LightCut => Ok(GeometrySolver::LightCut),
            Self::Manifold => Ok(GeometrySolver::Manifold),
            Self::Cgal => Err(EngineError::new("SOLVER_UNAVAILABLE", "CGAL is not installed")),
        }
    }
}

#[test]
fn unavailable_solver_cannot_route_to_auto() {
    let encoded = rmp_serde::to_vec("Cgal").unwrap();
    let solver: RpcSolver = rmp_serde::from_slice(&encoded).unwrap();
    assert_eq!(solver.resolve().unwrap_err().code, "SOLVER_UNAVAILABLE");
    assert_eq!(RpcSolver::Auto.resolve().unwrap(), GeometrySolver::Auto);
}

/// Error payload returned by mathdraw-daemon on failed RPC execution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineError {
    pub code: String,
    pub message: String,
}

impl EngineError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into() }
    }
}

fn default_split_crease_angle() -> f64 {
    mathdraw_core::SplitSpec::default().crease_angle_deg
}

/// Wire cutter specification for unified mesh splitting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum RpcCutter {
    Plane {
        plane: [f64; 4],
        #[serde(default)]
        spec: mathdraw_core::PlaneCutSpec,
    },
    Mesh {
        cutter: GeomInput,
    },
    Implicit {
        eq: String,
        #[serde(default)]
        spec: mathdraw_core::ImplicitCutSpec,
    },
}

/// Wire policy for unified mesh splitting.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RpcSplitSpec {
    #[serde(default)]
    pub solver: RpcSolver,
    #[serde(default = "default_split_crease_angle")]
    pub crease_angle_deg: f64,
}

impl Default for RpcSplitSpec {
    fn default() -> Self {
        Self { solver: RpcSolver::Auto, crease_angle_deg: default_split_crease_angle() }
    }
}

/// Wire options for 2D-to-3D surface wrapping.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RpcWrapSpec {
    pub wrap_lift: f64,
    pub max_subdiv_step: f64,
}

/// Wire specification for a single mesh entry in Scene3DRef.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneMeshRef {
    pub target: GeomInput,
    pub transform: [f64; 16],
    pub material: MaterialSpec,
    pub silhouette_stroke: Option<StrokeStyle>,
    #[serde(default)]
    pub hidden_silhouette_stroke: Option<StrokeStyle>,
}

/// Wire alignment option for 3D cone arrowheads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConeAlignRef {
    #[default]
    Chord,
    BaseTangent,
}

/// Wire specification for a 3D polyline curve marker.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum MarkerKindRef {
    ScreenAsset {
        #[serde(default)]
        tip: bool,
        asset: GeomHandle,
        width_pt: f64,
        height_pt: f64,
        #[serde(default)]
        color: Option<ColorRgba>,
    },
    Cone3D {
        radius: f64,
        length: f64,
        color: ColorRgba,
        #[serde(default)]
        align: ConeAlignRef,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurveMarkerRef {
    pub position: f64,
    pub kind: MarkerKindRef,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Marker3DRef {
    pub position: [f64; 3],
    pub asset: GeomHandle,
    pub width_pt: f64,
    pub height_pt: f64,
    #[serde(default)]
    pub color: Option<ColorRgba>,
    #[serde(default = "default_true")]
    pub depth_test: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StampedAssetRef {
    pub x_pt: f64,
    pub y_pt: f64,
    pub width_pt: f64,
    pub height_pt: f64,
    pub asset: GeomHandle,
    #[serde(default)]
    pub color_override: Option<ColorRgba>,
}

fn default_opacity() -> f32 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum OverlayNodeRef {
    Path { item: Path2DItem },
    Stamp { stamp: StampedAssetRef },
    Group { layer: Overlay2DLayerRef },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Overlay2DLayerRef {
    #[serde(default)]
    pub clip_cmds: Option<Vec<PathCmd>>,
    #[serde(default)]
    pub clip_rule: FillRule,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub nodes: Vec<OverlayNodeRef>,
}

impl Default for Overlay2DLayerRef {
    fn default() -> Self {
        Self { clip_cmds: None, clip_rule: FillRule::NonZero, opacity: 1.0, nodes: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Curve3DRef {
    pub points: Vec<[f64; 3]>,
    pub visible_stroke: StrokeStyle,
    pub hidden_stroke: Option<StrokeStyle>,
    pub engineering_lines: bool,
    #[serde(default)]
    pub vertex_colors: Option<Vec<ColorRgba>>,
    #[serde(default)]
    pub markers: Vec<CurveMarkerRef>,
}

/// Wire specification for a 3D-anchored billboard label.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Label3DRef {
    pub anchor: [f64; 3],
    pub offset_pt: [f64; 2],
    pub asset: GeomHandle,
    pub width_pt: f64,
    pub height_pt: f64,
    #[serde(default)]
    pub color_override: Option<ColorRgba>,
}

/// Asset import dispatch mode for `assetImport`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum AssetImportKind {
    Auto,
    Svg,
    Image,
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
    #[serde(default)]
    pub near: Option<f64>,
    #[serde(default)]
    pub far: Option<f64>,
}

/// Wire view specification decoupled from Scene3DRef.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ViewSpecRef {
    pub camera: CameraRef,
    pub lighting: LightingRef,
    pub render: mathdraw_core::RenderSpec,
    #[serde(default)]
    pub tuning: Option<TuningSpec>,
}

/// Pure 3D scene node list sent to RenderWith, UnwrapItems, or ExportGlb.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scene3DRef {
    pub meshes: Vec<SceneMeshRef>,
    pub curves: Vec<Curve3DRef>,
    pub decals: Vec<GeomHandle>,
    #[serde(default)]
    pub labels: Vec<Label3DRef>,
    #[serde(default)]
    pub markers_3d: Vec<Marker3DRef>,
    #[serde(default)]
    pub overlays_2d: Vec<Overlay2DLayerRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeUpdateRef {
    pub node: u64,
    pub transform: Option<[f64; 16]>,
    pub material: Option<MaterialSpec>,
}

/// Composable 2D physical-pt layout tree referencing rendered panels in daemon memory.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Diagram2DRef {
    Panel { id: u64, width_pt: f64, height_pt: f64 },
    HCat { items: Vec<Diagram2DRef> },
    VCat { items: Vec<Diagram2DRef> },
    StrutX { width_pt: f64 },
    StrutY { height_pt: f64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SurfaceIntersection {
    pub eq1: String,
    pub eq2: String,
    pub bbox_min: [f64; 3],
    pub bbox_max: [f64; 3],
    pub grid_res: usize,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_newton_iters: Option<usize>,
    #[serde(default)]
    pub tol: Option<f64>,
    #[serde(default)]
    pub max_trace_steps: Option<usize>,
    #[serde(default)]
    pub require_symbolic: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WrapSource {
    Polygon { points: Vec<[f64; 2]>, color: ColorRgba },
    Asset { asset: GeomHandle },
    Region { region: GeomHandle, color: ColorRgba },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum UVItemRef {
    Curve { curve: Curve3DRef },
    Decal { decal: GeomHandle },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UVViewRef {
    pub scene: Scene3DRef,
    pub view: ViewSpecRef,
    pub viewport_pt: [f64; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PixelAssetRequest {
    pub width: u32,
    pub height: u32,
    pub rgba: bool,
    pub interpolate: bool,
    #[serde(with = "binary")]
    pub pixels: Vec<u8>,
}

mod binary {
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        // Use MessagePack bin, never an array of numeric nodes.
        struct Bytes;
        impl<'de> serde::de::Visitor<'de> for Bytes {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("binary pixels")
            }
            fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
                Ok(bytes.to_vec())
            }
            fn visit_byte_buf<E>(self, bytes: Vec<u8>) -> Result<Vec<u8>, E> {
                Ok(bytes)
            }
        }
        d.deserialize_byte_buf(Bytes)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TexLabel {
    pub panel: usize,
    pub baseline: [f64; 2],
    pub latex: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PdfSpec {
    pub text_mode: mathdraw_export::PdfTextMode,
    pub tex_labels: Option<Vec<TexLabel>>,
}

/// Wire coordinate encoding mode for MDVA v1.1 animations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RpcCoordMode {
    F32Planar,
    #[default]
    I32PlanarDelta,
}

impl From<RpcCoordMode> for mathdraw_export::CoordMode {
    fn from(m: RpcCoordMode) -> Self {
        match m {
            RpcCoordMode::F32Planar => Self::F32Planar,
            RpcCoordMode::I32PlanarDelta => Self::I32PlanarDelta,
        }
    }
}

impl From<mathdraw_export::CoordMode> for RpcCoordMode {
    fn from(m: mathdraw_export::CoordMode) -> Self {
        match m {
            mathdraw_export::CoordMode::F32Planar => Self::F32Planar,
            mathdraw_export::CoordMode::I32PlanarDelta => Self::I32PlanarDelta,
        }
    }
}

/// Wire playback loop mode for MDVA v1.1 animations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RpcPlaybackMode {
    Once,
    #[default]
    Loop,
    PingPong,
}

impl From<RpcPlaybackMode> for mathdraw_export::PlaybackMode {
    fn from(m: RpcPlaybackMode) -> Self {
        match m {
            RpcPlaybackMode::Once => Self::Once,
            RpcPlaybackMode::Loop => Self::Loop,
            RpcPlaybackMode::PingPong => Self::PingPong,
        }
    }
}

impl From<mathdraw_export::PlaybackMode> for RpcPlaybackMode {
    fn from(m: mathdraw_export::PlaybackMode) -> Self {
        match m {
            mathdraw_export::PlaybackMode::Once => Self::Once,
            mathdraw_export::PlaybackMode::Loop => Self::Loop,
            mathdraw_export::PlaybackMode::PingPong => Self::PingPong,
        }
    }
}

/// Wire export policy for visible rasters in MDVA v1.1 animations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RpcExportPolicy {
    #[default]
    VectorOnly,
    PreserveAssets,
}

impl From<RpcExportPolicy> for mathdraw_export::ExportPolicy {
    fn from(p: RpcExportPolicy) -> Self {
        match p {
            RpcExportPolicy::VectorOnly => Self::VectorOnly,
            RpcExportPolicy::PreserveAssets => Self::PreserveAssets,
        }
    }
}

impl From<mathdraw_export::ExportPolicy> for RpcExportPolicy {
    fn from(p: mathdraw_export::ExportPolicy) -> Self {
        match p {
            mathdraw_export::ExportPolicy::VectorOnly => Self::VectorOnly,
            mathdraw_export::ExportPolicy::PreserveAssets => Self::PreserveAssets,
        }
    }
}

/// Summary report returned on successful `FinishAnim`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RpcAnimReport {
    pub width_pt: f64,
    pub height_pt: f64,
    pub frame_count: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub coord_mode: RpcCoordMode,
    pub coord_scale: f64,
    pub playback_mode: RpcPlaybackMode,
    pub export_policy: RpcExportPolicy,
    pub total_compressed_frame_bytes: u64,
    pub total_raw_frame_bytes: u64,
    pub total_file_bytes: u64,
    pub heaviest_frame_idx: u32,
    pub heaviest_frame_comp_bytes: u32,
    pub unique_styles: u32,
    pub unique_rasters: u32,
    pub raster_sources: Vec<String>,
    pub warnings: Vec<String>,
}

impl From<mathdraw_export::AnimReport> for RpcAnimReport {
    fn from(r: mathdraw_export::AnimReport) -> Self {
        Self {
            width_pt: r.width_pt as f64,
            height_pt: r.height_pt as f64,
            frame_count: r.frame_count,
            fps_num: r.fps_num,
            fps_den: r.fps_den,
            coord_mode: r.coord_mode.into(),
            coord_scale: r.coord_scale as f64,
            playback_mode: r.playback_mode.into(),
            export_policy: r.export_policy.into(),
            total_compressed_frame_bytes: r.total_compressed_frame_bytes,
            total_raw_frame_bytes: r.total_raw_frame_bytes,
            total_file_bytes: r.total_file_bytes,
            heaviest_frame_idx: r.heaviest_frame_idx,
            heaviest_frame_comp_bytes: r.heaviest_frame_comp_bytes,
            unique_styles: r.unique_styles,
            unique_rasters: r.unique_rasters,
            raster_sources: r.raster_sources,
            warnings: r.warnings,
        }
    }
}

fn default_coord_scale() -> f32 {
    128.0
}

fn default_anim_background() -> ColorRgba {
    ColorRgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
}

/// Immediate Unix Domain Socket RPC request (MessagePack).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SdfQuery3D {
    Points {
        #[serde(with = "binary")]
        points_le: Vec<u8>,
    },
    Grid {
        spec: mathdraw_core::Field3Spec,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterRegionReq {
    pub region: GeomHandle,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterExtrudeReq {
    pub region: GeomHandle,
    pub extrusion: mathdraw_core::ExtrudeSpec,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum RpcRequest {
    RequireProtocol {
        version: u32,
    },
    BeginScope,
    EndScope {
        transfer: Vec<GeomHandle>,
    },
    RegisterPrimitive {
        spec: PrimitiveSpec,
    },
    RegisterParamSurface {
        u_count: usize,
        v_count: usize,
        u_range: (f64, f64),
        v_range: (f64, f64),
        points: Vec<[f64; 3]>,
        normals: Vec<[f64; 3]>,
        u_periodic: bool,
        v_periodic: bool,
    },
    TransformMesh {
        target: GeomInput,
        matrix: [f64; 16],
    },
    Split {
        target: GeomInput,
        cutter: RpcCutter,
        #[serde(default)]
        spec: RpcSplitSpec,
    },
    BoolOp {
        bool_op: BoolOp,
        a: GeomInput,
        b: GeomInput,
        solver: RpcSolver,
        #[serde(default)]
        crease_angle_deg: Option<f64>,
    },
    ProjectMesh {
        target: GeomInput,
        plane: [f64; 4],
        #[serde(default)]
        dir: Option<[f64; 3]>,
    },
    UnwrapItems {
        host: GeomInput,
        items: Vec<UVItemRef>,
        viewport_pt: [f64; 2],
        view: Option<Box<UVViewRef>>,
    },
    FormulaAsset {
        backend: mathdraw_core::FormulaBackend,
        source: String,
    },
    ShapeText {
        text_spec: TextSpec,
        text: String,
    },
    BuildPositionedGlyphRun {
        spec: PositionedRunSpec,
        items: Vec<PositionedGlyph>,
    },
    GetGlyphRunItems {
        run: GeomHandle,
    },
    BuildGlyphRunAsset {
        run: GeomHandle,
        color: ColorRgba,
    },
    GetGlyphOutline {
        font: FontSpec,
        gid: u16,
    },
    GetRunOutlines {
        run: GeomHandle,
    },
    ImportAsset {
        path: String,
        kind: AssetImportKind,
    },
    ImportPdfDoc {
        path: String,
    },
    ExtractPdfPage {
        doc: GeomHandle,
        page: usize,
    },
    WrapWith {
        host: GeomInput,
        rect: UVRect,
        opts: RpcWrapSpec,
        style: mathdraw_core::WrapStyle,
        source: WrapSource,
    },
    Sweep {
        spine: Vec<[f64; 3]>,
        #[serde(default)]
        tangents: Vec<[f64; 3]>,
        profile: Profile2D,
        opts: SweepSpec,
    },
    IntersectSurfaces(SurfaceIntersection),
    IntersectCurveSurface {
        curve: Vec<[f64; 3]>,
        target: GeomInput,
    },
    BuildPath2D {
        items: Vec<Path2DItem>,
    },
    ParseSvgPath {
        d: String,
        #[serde(default)]
        fill: Option<ColorRgba>,
        #[serde(default)]
        stroke: Option<StrokeStyle>,
        #[serde(default)]
        flatten_opts: Option<AssetFlattenSpec>,
    },
    BuildPixelAsset(PixelAssetRequest),
    RegisterLoft {
        sections: Vec<Vec<[f64; 3]>>,
        u_segs: usize,
        v_subdivs: usize,
        closed_u: bool,
        smooth_v: bool,
    },
    RegisterPolyhedron {
        vertices: Vec<[f64; 3]>,
        faces: Vec<Vec<usize>>,
    },
    RegisterRevolve {
        profile_rz: Vec<[f64; 2]>,
        angle_range: (f64, f64),
        u_segs: usize,
        #[serde(default)]
        opts: RevolveSpec,
    },
    RegionFromPath {
        fill_rule: FillRule,
        #[serde(default)]
        flatten: AssetFlattenSpec,
        cmds: Vec<PathCmd>,
    },
    RegionFromAsset {
        asset: GeomHandle,
        height_world: f64,
    },
    RegionFromField {
        cols: usize,
        rows: usize,
        min: [f64; 2],
        max: [f64; 2],
        level: f64,
        #[serde(with = "binary")]
        values_le: Vec<u8>,
    },
    RegionBool {
        region_op: RegionOp,
        a: GeomHandle,
        b: GeomHandle,
    },
    RegionComponents {
        region: GeomHandle,
    },
    RegionSign {
        region: GeomHandle,
        points: Vec<[f64; 2]>,
    },
    RegionSignedDistance {
        region: GeomHandle,
        points: Vec<[f64; 2]>,
    },
    RegisterRegion(RegisterRegionReq),
    RegisterExtrude(RegisterExtrudeReq),
    BuildInstancedMesh {
        target: GeomInput,
        instances: Vec<([f64; 16], Option<[f32; 3]>)>,
    },
    SetVertexColors {
        target: GeomInput,
        colors: Vec<[f32; 3]>,
    },
    UpdateMeshVertices {
        target: GeomInput,
        positions: Vec<[f64; 3]>,
        #[serde(default)]
        vertex_colors: Option<Vec<[f32; 3]>>,
    },
    MeshFromField3D {
        spec: mathdraw_core::Field3Spec,
        level: f64,
        boundary: mathdraw_core::FieldBoundaryMode,
        #[serde(with = "binary")]
        values_le: Vec<u8>,
    },
    MeshFromImplicit {
        eq: String,
        spec: mathdraw_core::Field3Spec,
        level: f64,
        boundary: mathdraw_core::FieldBoundaryMode,
        #[serde(default)]
        project_steps: u8,
    },
    MeshSignedDistance3D {
        target: GeomInput,
        sign_mode: mathdraw_core::SdfSignMode,
        query: SdfQuery3D,
    },
    ImportMesh3D {
        path: String,
        #[serde(default)]
        opts: MeshImportSpec,
    },
    BoundingBox {
        target: GeomInput,
    },
    ProjectPoint {
        camera: CameraRef,
        viewport_pt: [f64; 2],
        point: [f64; 3],
    },
    MeasureScene {
        camera: CameraRef,
        viewport_pt: [f64; 2],
        scene: Scene3DRef,
    },
    PrepareScene {
        scene: Scene3DRef,
    },
    RenderPreparedFrame {
        prepared: GeomHandle,
        view: ViewSpecRef,
        viewport_pt: [f64; 2],
        updates: Vec<NodeUpdateRef>,
    },
    MeasurePreparedFrame {
        prepared: GeomHandle,
        camera: CameraRef,
        viewport_pt: [f64; 2],
        updates: Vec<NodeUpdateRef>,
    },
    Render2DOverlay {
        viewport_pt: [f64; 2],
        layer: Overlay2DLayerRef,
    },
    TransformBox {
        diagram: Diagram2DRef,
        spec: mathdraw_export::BoxTransformSpec,
    },
    StackBoxes {
        diagrams: Vec<Diagram2DRef>,
    },
    RenderWith {
        view: ViewSpecRef,
        viewport_pt: [f64; 2],
        scene: Scene3DRef,
    },
    ExportPdf {
        path: String,
        diagram: Diagram2DRef,
        pdf_spec: PdfSpec,
    },
    ExportSvg {
        path: String,
        diagram: Diagram2DRef,
    },
    ExportGlb {
        path: String,
        scene: Scene3DRef,
    },
    BeginAnim {
        path: String,
        frame_count: u32,
        fps_num: u32,
        fps_den: u32,
        #[serde(default)]
        coord_mode: RpcCoordMode,
        #[serde(default = "default_coord_scale")]
        coord_scale: f32,
        #[serde(default)]
        playback_mode: RpcPlaybackMode,
        #[serde(default)]
        export_policy: RpcExportPolicy,
        #[serde(default = "default_anim_background")]
        background: ColorRgba,
        #[serde(default)]
        gop_size: u32,
        #[serde(default)]
        predictive_paths: bool,
    },
    PushAnimFrame {
        anim_id: u64,
        frame_idx: u32,
        diagram: Diagram2DRef,
    },
    FinishAnim {
        anim_id: u64,
    },
    AbortAnim {
        anim_id: u64,
    },
    EndSession,
}

/// Immediate Unix Domain Socket RPC response (MessagePack).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum RpcResponse {
    PdfReport {
        report: mathdraw_export::PdfReport,
    },
    AnimSession {
        anim_id: u64,
    },
    AnimReport {
        report: RpcAnimReport,
    },
    Handle {
        handle: GeomHandle,
    },
    Prepared {
        handle: GeomHandle,
        nodes: Vec<u64>,
    },
    SplitHandles {
        negative: GeomHandle,
        positive: GeomHandle,
    },
    CurveBranches {
        branches: Vec<Vec<[f64; 3]>>,
        singularities: Vec<[f64; 3]>,
        #[serde(default)]
        backend: Option<String>,
        #[serde(default)]
        fallback_reason: Option<String>,
        #[serde(default)]
        completeness: Option<mathdraw_cas_worker::Completeness>,
    },
    Points3D {
        points: Vec<[f64; 3]>,
    },
    BBox {
        min: [f64; 3],
        max: [f64; 3],
    },
    ProjectedPt {
        point: Option<[f64; 2]>,
    },
    SceneMeasure {
        empty: bool,
        ink_min: [f64; 2],
        ink_max: [f64; 2],
        z_min: f64,
        z_max: f64,
        behind_camera: bool,
    },
    GlyphRunInfo {
        handle: GeomHandle,
        metrics: TextMetrics,
    },
    GlyphItems {
        items: Vec<PositionedGlyph>,
    },
    GlyphPaths {
        paths: Vec<Vec<PathCmd>>,
    },
    AssetInfo {
        handle: GeomHandle,
        width_pt: f64,
        height_pt: f64,
    },
    PdfDocInfo {
        handle: GeomHandle,
        page_count: usize,
    },
    RegionComponents {
        components: Vec<ProfileRegion>,
    },
    PointClasses {
        classes: Vec<u8>,
    },
    SignedDistances {
        #[serde(with = "binary")]
        distances_le: Vec<u8>,
    },
    Diagram {
        diagram: Diagram2DRef,
    },
    Ok,
    Err {
        error: EngineError,
    },
}

#[cfg(test)]
mod tests {
    use super::RpcRequest;
    use mathdraw_core::{MaterialSpec, RevolveSpec, SweepSpec, TuningSpec};
    use serde::Serialize;

    #[derive(Serialize)]
    struct EmptyMap {}

    #[derive(Serialize)]
    struct PartialTuning {
        panel_border_width_pt: f32,
        raster_max_px: u32,
    }

    #[derive(Serialize)]
    struct LegacySweep {
        sweep_cap: bool,
    }

    #[test]
    fn surface_intersection_accepts_flat_messagepack_fields() {
        #[derive(Serialize)]
        struct Request {
            op: &'static str,
            eq1: &'static str,
            eq2: &'static str,
            bbox_min: [f64; 3],
            bbox_max: [f64; 3],
            grid_res: usize,
        }
        let bytes = rmp_serde::to_vec_named(&Request {
            op: "IntersectSurfaces",
            eq1: "x*y==0",
            eq2: "z==0",
            bbox_min: [-1.; 3],
            bbox_max: [1.; 3],
            grid_res: 8,
        })
        .unwrap();
        let RpcRequest::IntersectSurfaces(params) = rmp_serde::from_slice(&bytes).unwrap() else {
            panic!("expected IntersectSurfaces");
        };
        assert_eq!(params.grid_res, 8);
        assert_eq!(params.timeout_ms, None);
        assert_eq!(params.tol, None);
        assert!(!params.require_symbolic);
    }

    #[test]
    fn surface_intersection_decodes_require_symbolic_true() {
        #[derive(Serialize)]
        struct Request {
            op: &'static str,
            eq1: &'static str,
            eq2: &'static str,
            bbox_min: [f64; 3],
            bbox_max: [f64; 3],
            grid_res: usize,
            require_symbolic: bool,
        }
        let bytes = rmp_serde::to_vec_named(&Request {
            op: "IntersectSurfaces",
            eq1: "x*y==0",
            eq2: "z==0",
            bbox_min: [-1.; 3],
            bbox_max: [1.; 3],
            grid_res: 8,
            require_symbolic: true,
        })
        .unwrap();
        let RpcRequest::IntersectSurfaces(params) = rmp_serde::from_slice(&bytes).unwrap() else {
            panic!("expected IntersectSurfaces");
        };
        assert!(params.require_symbolic);
    }

    #[test]
    fn curve_branches_roundtrip_symbolic_and_fallback() {
        use super::RpcResponse;
        for resp in [
            RpcResponse::CurveBranches {
                branches: vec![vec![[0., 0., 0.], [1., 0., 0.]]],
                singularities: vec![[0., 0., 0.]],
                backend: Some("giac 1.9.0".into()),
                fallback_reason: None,
                completeness: Some(mathdraw_cas_worker::Completeness::CandidatesOnly),
            },
            RpcResponse::CurveBranches {
                branches: vec![],
                singularities: vec![],
                backend: None,
                fallback_reason: Some("CAS response timed out".into()),
                completeness: None,
            },
        ] {
            let bytes = rmp_serde::to_vec_named(&resp).unwrap();
            let decoded: RpcResponse = rmp_serde::from_slice(&bytes).unwrap();
            match (resp, decoded) {
                (
                    RpcResponse::CurveBranches { backend: b1, fallback_reason: f1, .. },
                    RpcResponse::CurveBranches { backend: b2, fallback_reason: f2, .. },
                ) => {
                    assert_eq!(b1, b2);
                    assert_eq!(f1, f2);
                }
                _ => panic!("expected CurveBranches"),
            }
        }
    }

    #[test]
    fn tuning_and_sweep_rmp_defaults_preserve_backward_compat() {
        let empty_buf = rmp_serde::to_vec_named(&EmptyMap {}).unwrap();
        let t: TuningSpec = rmp_serde::from_slice(&empty_buf).expect("empty map deserializes");
        assert!((t.anti_seam_bevel_pt - 0.18).abs() < 1e-6);
        assert!((t.panel_border_width_pt - 0.5).abs() < 1e-6);
        assert_eq!(t.raster_max_px, 420);

        let part_buf =
            rmp_serde::to_vec_named(&PartialTuning { panel_border_width_pt: 0.0, raster_max_px: 800 }).unwrap();
        let pt: TuningSpec = rmp_serde::from_slice(&part_buf).expect("partial map deserializes");
        assert!((pt.panel_border_width_pt).abs() < 1e-6);
        assert_eq!(pt.raster_max_px, 800);
        assert!((pt.hlr_ray_bias - 0.0025).abs() < 1e-9);

        let sw_buf = rmp_serde::to_vec_named(&LegacySweep { sweep_cap: true }).unwrap();
        let sw: SweepSpec = rmp_serde::from_slice(&sw_buf).expect("legacy sweep deserializes");
        assert!(sw.sweep_cap);
        assert_eq!(sw.closed_spine, None);
        assert!((sw.closure_eps - 1e-4).abs() < 1e-9);

        let rev: RevolveSpec = rmp_serde::from_slice(&empty_buf).expect("default revolve");
        assert!(rev.clamp_full_turn);
        assert!(!rev.closed_v);
        assert!(!rev.cap_ends);

        #[derive(Serialize)]
        struct LegacyMat {
            base_color: mathdraw_core::ColorRgba,
            specular: f32,
            cel_bands: Option<u8>,
            mesh_edge: Option<mathdraw_core::StrokeStyle>,
            transparency: mathdraw_core::TransparencyMode,
            shading: mathdraw_core::ShadingMode,
        }
        let mat_buf = rmp_serde::to_vec_named(&LegacyMat {
            base_color: mathdraw_core::ColorRgba::rgb(0.5, 0.5, 0.5),
            specular: 0.2,
            cel_bands: None,
            mesh_edge: None,
            transparency: mathdraw_core::TransparencyMode::PerSheetGroup,
            shading: mathdraw_core::ShadingMode::Gouraud,
        })
        .unwrap();
        let mat: MaterialSpec = rmp_serde::from_slice(&mat_buf).expect("legacy material");
        assert!((mat.shininess - 24.0).abs() < 1e-5);
        assert!((mat.crease_angle_deg - 32.0).abs() < 1e-5);
    }

    #[test]
    fn v11_register_region_rejects_legacy_extrusion_and_extrude_requires_spec() {
        #[derive(Serialize)]
        struct LegacyNil {
            op: &'static str,
            region: u64,
            extrusion: Option<mathdraw_core::ExtrudeSpec>,
        }
        let nil_buf = rmp_serde::to_vec_named(&LegacyNil { op: "RegisterRegion", region: 1, extrusion: None }).unwrap();
        assert!(
            rmp_serde::from_slice::<RpcRequest>(&nil_buf).is_err(),
            "RegisterRegion with legacy extrusion: nil must be rejected"
        );
        let some_buf = rmp_serde::to_vec_named(&LegacyNil {
            op: "RegisterRegion",
            region: 1,
            extrusion: Some(mathdraw_core::ExtrudeSpec::default()),
        })
        .unwrap();
        assert!(
            rmp_serde::from_slice::<RpcRequest>(&some_buf).is_err(),
            "RegisterRegion with legacy extrusion payload must be rejected"
        );

        #[derive(Serialize)]
        struct CleanRegion {
            op: &'static str,
            region: u64,
        }
        let ok_reg = rmp_serde::to_vec_named(&CleanRegion { op: "RegisterRegion", region: 7 }).unwrap();
        assert!(
            matches!(rmp_serde::from_slice::<RpcRequest>(&ok_reg), Ok(RpcRequest::RegisterRegion(req)) if req.region == mathdraw_core::GeomHandle(7))
        );

        let missing_ext = rmp_serde::to_vec_named(&CleanRegion { op: "RegisterExtrude", region: 7 }).unwrap();
        assert!(
            rmp_serde::from_slice::<RpcRequest>(&missing_ext).is_err(),
            "RegisterExtrude without required extrusion field must be rejected"
        );

        #[derive(Serialize)]
        struct CleanExtrude {
            op: &'static str,
            region: u64,
            extrusion: mathdraw_core::ExtrudeSpec,
        }
        let ok_ext = rmp_serde::to_vec_named(&CleanExtrude {
            op: "RegisterExtrude",
            region: 7,
            extrusion: mathdraw_core::ExtrudeSpec { height: 2.0, v_segs: 3, capped: true },
        })
        .unwrap();
        assert!(matches!(
            rmp_serde::from_slice::<RpcRequest>(&ok_ext),
            Ok(RpcRequest::RegisterExtrude(req)) if req.region == mathdraw_core::GeomHandle(7) && req.extrusion.v_segs == 3 && req.extrusion.capped
        ));
    }
}
