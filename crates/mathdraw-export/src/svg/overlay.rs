use mathdraw_core::{
    flatten_cmd_to_pdf_ops, ColorRgba, FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd, ProjectedTri2D,
    StampContent, StampedAsset2D,
};
use std::fmt::Write;

fn svg_hex(c: ColorRgba) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn cmds_to_svg_d_flipped(cmds: &[PathCmd], ox: f32, oy: f32, page_h: f32) -> String {
    let flat = flatten_cmd_to_pdf_ops(cmds);
    let mut d = String::new();
    for cmd in flat {
        match cmd {
            PathCmd::MoveTo { x, y } => {
                let _ = write!(d, "M{:.4} {:.4} ", ox + x as f32, page_h - (oy + y as f32));
            }
            PathCmd::LineTo { x, y } => {
                let _ = write!(d, "L{:.4} {:.4} ", ox + x as f32, page_h - (oy + y as f32));
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                let _ = write!(
                    d,
                    "C{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} ",
                    ox + x1 as f32,
                    page_h - (oy + y1 as f32),
                    ox + x2 as f32,
                    page_h - (oy + y2 as f32),
                    ox + x as f32,
                    page_h - (oy + y as f32)
                );
            }
            PathCmd::Close => d.push_str("Z "),
            PathCmd::QuadTo { .. } | PathCmd::ArcTo { .. } => {}
        }
    }
    d
}

/// Emits pure-vector SVG `<clipPath>`, `<g opacity>`, and `<path>` elements for an Overlay2DLayer.
pub(super) fn emit_layer(
    out: &mut String,
    panel_idx: usize,
    layer_idx: usize,
    layer: &Overlay2DLayer,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    let prefix = format!("{panel_idx}_{layer_idx}");
    emit_layer_rec(out, &prefix, layer, ox, oy, page_h);
}

fn emit_layer_rec(out: &mut String, prefix: &str, layer: &Overlay2DLayer, ox: f32, oy: f32, page_h: f32) {
    if layer.clip_cmds.as_deref().is_some_and(|c| c.is_empty()) || layer.opacity <= 0.0 {
        return;
    }
    let has_opacity = layer.opacity < 1.0;
    if has_opacity {
        let _ = writeln!(out, "<g opacity=\"{:.4}\">", layer.opacity);
    }
    let has_clip = layer.clip_cmds.as_deref().is_some_and(|c| !c.is_empty());
    let parity = format!("ovr_{prefix}");
    if let Some(ref clip_cmds) = layer.clip_cmds {
        if !clip_cmds.is_empty() {
            let cid = format!("ovc_{prefix}");
            let cd = cmds_to_svg_d_flipped(clip_cmds, ox, oy, page_h);
            let rule_attr = match layer.clip_rule {
                FillRule::NonZero => "",
                FillRule::EvenOdd => " clip-rule=\"evenodd\"",
            };
            let _ = writeln!(out, "<clipPath id=\"{cid}\"><path d=\"{cd}\"{rule_attr}/></clipPath>");
            if layer
                .nodes
                .iter()
                .any(|n| matches!(n, OverlayNode::Stamp(s) if matches!(s.content, StampContent::Raster(_))))
            {
                let _ = writeln!(out, r#"<clipPath id="{parity}"><path d="{cd}" clip-rule="evenodd"/></clipPath>"#);
            }
            let _ = writeln!(out, "<g clip-path=\"url(#{cid})\">");
        }
    }

    for (ni, node) in layer.nodes.iter().enumerate() {
        let node_prefix = format!("{prefix}_{ni}");
        emit_node(out, &node_prefix, node, has_clip.then_some(parity.as_str()), ox, oy, page_h);
    }

    if has_clip {
        let _ = writeln!(out, "</g>");
    }
    if has_opacity {
        let _ = writeln!(out, "</g>");
    }
}

fn emit_node(
    out: &mut String,
    prefix: &str,
    node: &OverlayNode,
    raster_parity_clip: Option<&str>,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    match node {
        OverlayNode::Path(item) => emit_path_item(out, item, ox, oy, page_h),
        OverlayNode::Stamp(stamp) => emit_stamp(out, prefix, stamp, raster_parity_clip, ox, oy, page_h),
        OverlayNode::TriBatch(tris) => emit_tri_batch(out, prefix, tris, ox, oy, page_h),
        OverlayNode::Group(child) => emit_layer_rec(out, prefix, child, ox, oy, page_h),
    }
}

fn emit_path_item(out: &mut String, item: &Path2DItem, ox: f32, oy: f32, page_h: f32) {
    if item.cmds.is_empty() {
        return;
    }
    let d = cmds_to_svg_d_flipped(&item.cmds, ox, oy, page_h);
    let fill_str = match item.fill {
        Some(c) => match item.fill_rule {
            FillRule::NonZero => format!("fill=\"{}\" fill-opacity=\"{:.3}\"", svg_hex(c), c.a),
            FillRule::EvenOdd => format!("fill=\"{}\" fill-opacity=\"{:.3}\" fill-rule=\"evenodd\"", svg_hex(c), c.a),
        },
        None => "fill=\"none\"".to_string(),
    };
    let stroke_str = match &item.stroke {
        Some(st) if !st.dash_pt.is_empty() && item.dash_offset_pt != 0.0 => {
            format!(
                "{} stroke-dashoffset=\"{:.3}\"",
                super::pen_attrs(st),
                st.dash_phase(f64::from(item.dash_offset_pt))
            )
        }
        Some(st) => super::pen_attrs(st),
        None => "stroke=\"none\"".to_string(),
    };
    let _ = writeln!(out, "<path d=\"{d}\" {fill_str} {stroke_str}/>");
}

fn emit_stamp(
    out: &mut String,
    prefix: &str,
    stamp: &StampedAsset2D,
    raster_parity_clip: Option<&str>,
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    match &stamp.content {
        StampContent::Vector(shapes) => emit_shapes(out, stamp.rect, shapes, ox, oy, page_h),
        StampContent::Text(text) => emit_text(out, stamp.rect, text, ox, oy, page_h),
        StampContent::Raster(r) => {
            let id = format!("overlay_{prefix}");
            super::define_image(out, r, &id);
            let [x, y, w, h] = stamp.rect;
            let tx = f64::from(ox) + x;
            let ty = f64::from(page_h - oy) - y - h;
            if let Some(parity) = raster_parity_clip {
                let _ = writeln!(out, r##"<g clip-path="url(#{parity})">"##);
            }
            let _ = writeln!(out, r##"<use href="#{id}" transform="translate({tx} {ty}) scale({w} {h})"/>"##);
            if raster_parity_clip.is_some() {
                let _ = writeln!(out, "</g>");
            }
        }
    }
}

fn emit_tri_batch(out: &mut String, prefix: &str, tris: &[ProjectedTri2D], ox: f32, oy: f32, page_h: f32) {
    if tris.is_empty() {
        return;
    }
    let alpha = tris[0].vertex_colors[0].a;
    super::emit_svg_tris(
        out,
        tris,
        &[],
        super::SvgSheetStyle { clip_id: prefix, alpha, per_sheet: false, bevel_pt: 0.0, mesh_edge: None, edges: &[] },
        super::SvgViewport { ox, oy, page_h },
    );
}

fn emit_text(out: &mut String, rect: [f64; 4], text: &mathdraw_core::text::TextAsset, ox: f32, oy: f32, page_h: f32) {
    let fill = svg_hex(text.color);
    let alpha = text.color.a;
    for path in text.paths(rect).expect("validated run and snapshot") {
        if path.is_empty() {
            continue;
        }
        let d = mathdraw_core::path_cmds_to_svg_d(&path);
        let _ = writeln!(
            out,
            r#"<path d="{d}" fill="{fill}" fill-opacity="{alpha}" fill-rule="nonzero" transform="translate({ox} {}) scale(1 -1)"/>"#,
            page_h - oy
        );
    }
}

fn emit_shapes(
    out: &mut String,
    [x, y, w, h]: [f64; 4],
    shapes: &[mathdraw_core::VectorShape2D],
    ox: f32,
    oy: f32,
    page_h: f32,
) {
    for shape in shapes {
        if shape.exterior.len() < 3 {
            continue;
        }
        let Some(fill) = shape.fill else {
            continue;
        };
        let mut d = String::new();
        let mut push_ring = |ring: &[[f64; 2]]| {
            for (i, p) in ring.iter().enumerate() {
                let px = ox + (x + p[0] * w) as f32;
                let py = page_h - (oy + (y + p[1] * h) as f32);
                let cmd = ["L", "M"][usize::from(i == 0)];
                let _ = write!(d, "{}{:.4} {:.4} ", cmd, px, py);
            }
            d.push_str("Z ");
        };
        push_ring(&shape.exterior);
        for h in &shape.holes {
            push_ring(h);
        }
        let _ = writeln!(
            out,
            "<path d=\"{}\" fill=\"{}\" fill-opacity=\"{:.3}\" fill-rule=\"evenodd\"/>",
            d,
            svg_hex(fill),
            fill.a
        );
    }
}
