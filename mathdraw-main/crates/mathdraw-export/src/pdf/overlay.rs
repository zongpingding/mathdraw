use super::drawing::PdfPanelFrame;
use super::PdfRenderCtx;
use mathdraw_core::{
    flatten_cmd_to_pdf_ops, FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, ProjectedTri2D, StampContent,
    StampedAsset2D,
};
use pdf_writer::{Content, Name};

pub(super) fn emit_pdf_path_cmds(content: &mut Content, cmds: &[PathCmd], ox: f32, oy: f32) {
    let flat = flatten_cmd_to_pdf_ops(cmds);
    for cmd in flat {
        match cmd {
            PathCmd::MoveTo { x, y } => {
                content.move_to(ox + x as f32, oy + y as f32);
            }
            PathCmd::LineTo { x, y } => {
                content.line_to(ox + x as f32, oy + y as f32);
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                content.cubic_to(
                    ox + x1 as f32,
                    oy + y1 as f32,
                    ox + x2 as f32,
                    oy + y2 as f32,
                    ox + x as f32,
                    oy + y as f32,
                );
            }
            PathCmd::Close => {
                content.close_path();
            }
            PathCmd::QuadTo { .. } | PathCmd::ArcTo { .. } => {}
        }
    }
}

fn set_alpha(content: &mut Content, ctx: &mut PdfRenderCtx, opacity: f32) {
    let name = ctx.gs_name_for(opacity);
    content.set_parameters(Name(name.as_bytes()));
}

fn apply_clip(content: &mut Content, cmds: &[PathCmd], rule: FillRule, ox: f32, oy: f32) {
    emit_pdf_path_cmds(content, cmds, ox, oy);
    match rule {
        FillRule::NonZero => content.clip_nonzero(),
        FillRule::EvenOdd => content.clip_even_odd(),
    };
    content.end_path();
}

pub(super) fn emit_layer(
    content: &mut Content,
    layer: &Overlay2DLayer,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    if layer.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) || layer.opacity <= 0.0 {
        return;
    }
    if layer.opacity < 1.0 {
        ctx.begin_group();
        let mut group = Content::new();
        emit_layer_body(&mut group, layer, 0.0, 0.0, vp, ctx);
        super::composite(content, group, layer.opacity, ox, oy, vp, ctx);
        return;
    }
    emit_layer_body(content, layer, ox, oy, vp, ctx);
}

fn emit_layer_body(
    content: &mut Content,
    layer: &Overlay2DLayer,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    content.save_state();
    if let Some(ref clip_cmds) = layer.clip_cmds {
        if !clip_cmds.is_empty() {
            apply_clip(content, clip_cmds, layer.clip_rule, ox, oy);
        }
    }
    for node in &layer.nodes {
        emit_node(content, node, layer.clip_cmds.as_deref(), ox, oy, vp, ctx);
        if ctx.failure.is_some() {
            break;
        }
    }
    content.restore_state();
}

fn emit_node(
    content: &mut Content,
    node: &OverlayNode,
    parent_clip: Option<&[PathCmd]>,
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    match node {
        OverlayNode::Path(item) => emit_path_item(content, item, ox, oy, ctx),
        OverlayNode::Stamp(stamp) => emit_stamp(content, stamp, parent_clip, ox, oy, ctx),
        OverlayNode::TriBatch(tris) => emit_tri_batch(content, tris, ox, oy, vp, ctx),
        OverlayNode::Group(child) => emit_layer(content, child, ox, oy, vp, ctx),
    }
}

fn emit_path_item(content: &mut Content, item: &Path2DItem, ox: f32, oy: f32, ctx: &mut PdfRenderCtx) {
    if item.cmds.is_empty() {
        return;
    }
    content.save_state();
    let fa = item.fill.map(|c| c.a).unwrap_or(1.0);
    let sa = item.stroke.as_ref().map(|s| s.color.a).unwrap_or(1.0);
    content.set_parameters(Name(ctx.paint_state(fa, sa).as_bytes()));
    if let Some(fill) = item.fill {
        content.set_fill_rgb(fill.r, fill.g, fill.b);
    }
    if let Some(ref st) = item.stroke {
        super::drawing::apply_pen(content, st);
        if !st.dash_pt.is_empty() && item.dash_offset_pt != 0.0 {
            content.set_dash_pattern(st.dash_pt.iter().copied(), st.dash_phase(f64::from(item.dash_offset_pt)));
        }
    }
    emit_pdf_path_cmds(content, &item.cmds, ox, oy);
    match (item.fill.is_some(), item.stroke.is_some(), item.fill_rule) {
        (true, true, FillRule::NonZero) => {
            content.fill_nonzero_and_stroke();
        }
        (true, true, FillRule::EvenOdd) => {
            content.fill_even_odd_and_stroke();
        }
        (true, false, FillRule::NonZero) => {
            content.fill_nonzero();
        }
        (true, false, FillRule::EvenOdd) => {
            content.fill_even_odd();
        }
        (false, true, _) => {
            content.stroke();
        }
        (false, false, _) => {
            content.end_path();
        }
    }
    content.restore_state();
}

fn emit_stamp(
    content: &mut Content,
    stamp: &StampedAsset2D,
    parent_clip: Option<&[PathCmd]>,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    match &stamp.content {
        StampContent::Vector(shapes) => emit_shapes(content, shapes, stamp.rect, ox, oy, ctx),
        StampContent::Raster(r) => {
            content.save_state();
            if let Some(path) = parent_clip {
                apply_clip(content, path, FillRule::EvenOdd, ox, oy);
            }
            super::draw_wrapped_raster_stream(content, r, ox, oy, ctx);
            content.restore_state();
        }
        StampContent::Text(text) => {
            if let Err(err) = super::text::draw(content, stamp, text, ox, oy, ctx) {
                ctx.failure = Some(err);
            }
        }
    }
}

fn emit_tri_batch(
    content: &mut Content,
    tris: &[ProjectedTri2D],
    ox: f32,
    oy: f32,
    vp: (f32, f32),
    ctx: &mut PdfRenderCtx,
) {
    if tris.is_empty() {
        return;
    }
    let frame = PdfPanelFrame { ox, oy, vp };
    for batch in tris.chunk_by(|a, b| a.vertex_colors[0].a == b.vertex_colors[0].a) {
        let alpha = batch[0].vertex_colors[0].a;
        if alpha < 1.0 {
            super::drawing::emit_facet_layers(content, batch, alpha, frame, ctx);
        } else {
            super::drawing::emit_gouraud_sheet(content, batch, &[], alpha, frame, ctx);
        }
    }
}

fn emit_shapes(
    content: &mut Content,
    shapes: &[mathdraw_core::VectorShape2D],
    rect: [f64; 4],
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) {
    for shape in shapes {
        if shape.exterior.len() < 3 {
            continue;
        }
        let Some(fill) = shape.fill else {
            continue;
        };
        content.save_state();
        set_alpha(content, ctx, fill.a);
        content.set_fill_rgb(fill.r, fill.g, fill.b);
        let rect = rect.into();
        emit_stamped_ring(content, &shape.exterior, (ox, oy), rect);
        for hole in &shape.holes {
            emit_stamped_ring(content, hole, (ox, oy), rect);
        }
        content.fill_even_odd();
        content.restore_state();
    }
}

fn emit_stamped_ring(content: &mut Content, ring: &[[f64; 2]], origin: (f32, f32), rect: (f64, f64, f64, f64)) {
    let (ox, oy) = origin;
    let (x_pt, y_pt, w_pt, h_pt) = rect;
    if ring.len() < 3 {
        return;
    }
    for (i, p) in ring.iter().enumerate() {
        let px = ox + (x_pt + p[0] * w_pt) as f32;
        let py = oy + (y_pt + p[1] * h_pt) as f32;
        if i == 0 {
            content.move_to(px, py);
        } else {
            content.line_to(px, py);
        }
    }
    content.close_path();
}
