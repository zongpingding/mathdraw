use crate::protocol::Diagram2DRef;

/// Resolved physical-pt placement of a single cached RenderedScene2D panel.
#[derive(Clone, Copy, Debug)]
pub struct PlacedPanel {
    pub id: u64,
    pub x_pt: f32,
    pub y_pt: f32,
}

/// Computes the physical (width_pt, height_pt) bounding box of a Diagram2DRef tree.
pub fn measure_diagram(node: &Diagram2DRef) -> (f64, f64) {
    match node {
        Diagram2DRef::Panel {
            width_pt,
            height_pt,
            ..
        } => (*width_pt, *height_pt),
        Diagram2DRef::StrutX { width_pt } => (*width_pt, 0.0),
        Diagram2DRef::StrutY { height_pt } => (0.0, *height_pt),
        Diagram2DRef::HCat { items } => measure_hcat(items),
        Diagram2DRef::VCat { items } => measure_vcat(items),
    }
}

fn measure_hcat(items: &[Diagram2DRef]) -> (f64, f64) {
    let mut w = 0.0;
    let mut h = 0.0_f64;
    for item in items {
        let (iw, ih) = measure_diagram(item);
        w += iw;
        h = h.max(ih);
    }
    (w, h)
}

fn measure_vcat(items: &[Diagram2DRef]) -> (f64, f64) {
    let mut w = 0.0_f64;
    let mut h = 0.0;
    for item in items {
        let (iw, ih) = measure_diagram(item);
        w = w.max(iw);
        h += ih;
    }
    (w, h)
}

/// Collects placed panels in PDF bottom-left coordinates (pt) inside a box anchored at (ox, oy).
pub fn layout_diagram(node: &Diagram2DRef, ox: f64, oy: f64, out: &mut Vec<PlacedPanel>) {
    match node {
        Diagram2DRef::Panel { id, .. } => out.push(PlacedPanel {
            id: *id,
            x_pt: ox as f32,
            y_pt: oy as f32,
        }),
        Diagram2DRef::StrutX { .. } | Diagram2DRef::StrutY { .. } => {}
        Diagram2DRef::HCat { items } => layout_hcat(items, ox, oy, out),
        Diagram2DRef::VCat { items } => layout_vcat(items, ox, oy, out),
    }
}

fn layout_hcat(items: &[Diagram2DRef], ox: f64, oy: f64, out: &mut Vec<PlacedPanel>) {
    let (_, total_h) = measure_hcat(items);
    let mut cursor_x = ox;
    for item in items {
        let (iw, ih) = measure_diagram(item);
        let centered_y = oy + 0.5 * (total_h - ih);
        layout_diagram(item, cursor_x, centered_y, out);
        cursor_x += iw;
    }
}

fn layout_vcat(items: &[Diagram2DRef], ox: f64, oy: f64, out: &mut Vec<PlacedPanel>) {
    let (total_w, total_h) = measure_vcat(items);
    // VCat stacks items top-to-bottom visually; PDF Y grows upward.
    let mut cursor_top = oy + total_h;
    for item in items {
        let (iw, ih) = measure_diagram(item);
        cursor_top -= ih;
        let centered_x = ox + 0.5 * (total_w - iw);
        layout_diagram(item, centered_x, cursor_top, out);
    }
}
