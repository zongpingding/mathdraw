pub mod glb;
pub mod pdf;
pub mod svg;

pub use glb::write_scene_glb;
pub use pdf::write_vector_pdf;
pub use svg::write_vector_svg;

use mathdraw_core::scene::RenderedScene2D;

/// Placement of a rendered viewport on a PDF or SVG page, in points.
pub struct ViewportPanel<'a> {
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scene: &'a RenderedScene2D,
}
