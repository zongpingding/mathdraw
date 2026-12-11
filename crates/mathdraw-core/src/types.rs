use serde::{Deserialize, Serialize};

/// 驻留 Rust 守护进程内存的轻量几何句柄（M0b 协议复用）
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeomHandle(pub u64);

/// 几何原语内联描述（用于前端纯值向后端协议的无缝衔接）
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PrimitiveSpec {
    Cylinder {
        center: [f64; 3],
        radius: f64,
        z_min: f64,
        z_max: f64,
        u_segs: usize,
        v_segs: usize,
    },
}

/// 几何算子输入：既支持已驻留引擎的句柄，也支持前端纯值原语首次内联传入
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GeomInput {
    Handle(GeomHandle),
    Inline(PrimitiveSpec),
}

/// 周期性参数域标记（用于 unwrapUV 自动切缝与 wrapOnto 边界处理）
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PeriodicRange {
    pub min: f64,
    pub max: f64,
}

/// 参数曲面经切分/布尔后保留的宿主元数据
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParametricHost {
    pub host_id: u64,
    pub center: [f64; 3],
    pub radius: f64,
    pub z_range: (f64, f64),
    pub u_periodic: Option<PeriodicRange>,
    pub v_periodic: Option<PeriodicRange>,
    /// 附加裁剪半空间：ax + by + cz + d >= 0
    pub clip_planes: Vec<[f64; 4]>,
}

/// 公开给用户的几何求解器选项（默认 Auto，支持透明覆盖）
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum GeometrySolver {
    Auto,
    LightCut,
    Manifold,
    Cgal,
}

/// 三种半透明渲染语义（严格对应架构文档第 4.4 节）
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TransparencyMode {
    /// 逐片透明叠色，适合配合共享边去重 meshEdge 透视后壁
    PerFacet,
    /// 前/后表面分入独立 PDF Isolated Transparency Group（组内不透明 + 0.12pt Bevel 防白缝，组外统一 alpha）
    PerSheetGroup,
    /// 整物体单一 Transparency Group（实心装配体不透视后壁）
    WholeObjectGroup,
}

/// 末端着色输出模式
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ShadingMode {
    Faceted,
    Gouraud,
}

/// RGBA 颜色（0.0..=1.0）
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

/// 矢量描边样式（所有线宽与虚线周期单位统一为印刷 pt）
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: ColorRgba,
    pub width_pt: f32,
    pub dash_pt: Vec<f32>,
}

impl StrokeStyle {
    pub fn solid(color: ColorRgba, width_pt: f32) -> Self {
        Self {
            color,
            width_pt,
            dash_pt: Vec::new(),
        }
    }

    pub fn dashed(color: ColorRgba, width_pt: f32, on_pt: f32, off_pt: f32) -> Self {
        Self {
            color,
            width_pt,
            dash_pt: vec![on_pt, off_pt],
        }
    }
}

/// 材质规格（独立于几何，与 Lighting 共同决定纯矢量着色）
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialSpec {
    pub base_color: ColorRgba,
    pub specular: f32,
    pub cel_bands: Option<u8>,
    pub mesh_edge: Option<StrokeStyle>,
    pub transparency: TransparencyMode,
    pub shading: ShadingMode,
}

/// 参数域矩形（用于 wrapOnto）
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct UVRect {
    pub u_min: f64,
    pub u_max: f64,
    pub v_min: f64,
    pub v_max: f64,
}
