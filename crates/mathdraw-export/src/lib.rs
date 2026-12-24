mod colored;
pub mod display_list;
pub mod glb;
pub mod html_anim;
pub mod mdva;
pub mod pdf;
pub mod svg;
pub mod transform;

pub use glb::write_scene_glb;
pub use html_anim::{write_self_contained_html, write_self_contained_html_from_reader};
pub use mdva::{
    AnimReport, CoordMode, DecodedFrame, DecodedMdva, DecodedOp, ExportPolicy, FrameIndexEntry, MdvaError,
    MdvaFileWriter, MdvaFooter, MdvaHeader, MdvaLimits, MdvaReader, MdvaSpec, MdvaWriter, PlaybackMode, RasterEntry,
    StyleEntry,
};
pub use pdf::{
    write_vector_pdf, write_vector_pdf_with_options, CoordBits, PdfError, PdfExportOptions, PdfReport, PdfTextMode,
};
pub use svg::write_vector_svg;
pub use transform::{
    stack_scenes, transform_scene, transform_scene_with_threads, BoxTransformSpec, ContourSpec, IsoBandSpec,
    RasterPolicy, RdoProfile, ScalarChannel, TriVectorizeMode,
};

use mathdraw_core::scene::RenderedScene2D;

/// Placement of a rendered viewport on a PDF or SVG page, in points.
pub struct ViewportPanel<'a> {
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scene: &'a RenderedScene2D,
}

// A borrowed panel is immutable for the whole export. Only reuse that exact
// drawing, never infer equivalence from a mesh handle or similar projections.
fn repeated_panels(panels: &[ViewportPanel<'_>]) -> Vec<Option<usize>> {
    let mut first = std::collections::HashMap::new();
    let mut reuse = vec![None; panels.len()];
    for (index, panel) in panels.iter().enumerate() {
        let source = *first.entry(std::ptr::from_ref(panel.scene)).or_insert(index);
        if source != index {
            reuse[source] = Some(source);
            reuse[index] = Some(source);
        }
    }
    reuse
}
