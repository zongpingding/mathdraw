use std::collections::HashMap;

use mathdraw_core::scene::{ProjectedEdge2D, ProjectedTri2D, RenderedScene2D};
use mathdraw_core::{ColorRgba, StrokeStyle, TransparencyMode};
use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Name, Pdf, Rect, Ref};

/// 单个视口面板在 PDF 页面中的物理定位（单位：pt）
pub struct ViewportPanel<'a> {
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scene: &'a RenderedScene2D,
}

struct GsRegistry {
    alpha_map: HashMap<u16, (String, Ref)>,
}

impl GsRegistry {
    fn new() -> Self {
        Self {
            alpha_map: HashMap::new(),
        }
    }

    fn name_for(&mut self, alpha: f32, next_id: &mut i32) -> String {
        let key = (alpha.clamp(0.0, 1.0) * 1000.0).round() as u16;
        if let Some((name, _)) = self.alpha_map.get(&key) {
            return name.clone();
        }
        let name = format!("GS{}", key);
        let id = Ref::new(*next_id);
        *next_id += 1;
        self.alpha_map.insert(key, (name.clone(), id));
        name
    }
}

fn draw_triangles_stream(
    content: &mut Content,
    tris: &[ProjectedTri2D],
    ox: f32,
    oy: f32,
    use_anti_seam_bevel: bool,
) {
    if use_anti_seam_bevel {
        content.set_line_width(0.12);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }

    for tri in tris {
        let c = tri.color;
        content.set_fill_rgb(c.r, c.g, c.b);
        if use_anti_seam_bevel {
            content.set_stroke_rgb(c.r, c.g, c.b);
        }
        content.move_to(ox + tri.p[0].x as f32, oy + tri.p[0].y as f32);
        content.line_to(ox + tri.p[1].x as f32, oy + tri.p[1].y as f32);
        content.line_to(ox + tri.p[2].x as f32, oy + tri.p[2].y as f32);
        content.close_path();
        if use_anti_seam_bevel {
            content.fill_nonzero_and_stroke();
        } else {
            content.fill_nonzero();
        }
    }
}

fn draw_edges_stream(
    content: &mut Content,
    edges: &[ProjectedEdge2D],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    gs_reg: &mut GsRegistry,
    next_id: &mut i32,
) {
    if edges.is_empty() {
        return;
    }
    let gs = gs_reg.name_for(style.color.a, next_id);
    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.set_stroke_rgb(style.color.r, style.color.g, style.color.b);
    content.set_line_width(style.width_pt);
    content.set_line_cap(LineCapStyle::RoundCap);
    content.set_line_join(LineJoinStyle::RoundJoin);
    if !style.dash_pt.is_empty() {
        content.set_dash_pattern(style.dash_pt.iter().copied(), 0.0);
    }
    for e in edges {
        content.move_to(ox + e.a.x as f32, oy + e.a.y as f32);
        content.line_to(ox + e.b.x as f32, oy + e.b.y as f32);
    }
    content.stroke();
    content.restore_state();
}

fn draw_polylines_stream(
    content: &mut Content,
    polylines: &[&[glam::DVec2]],
    style: &StrokeStyle,
    ox: f32,
    oy: f32,
    gs_reg: &mut GsRegistry,
    next_id: &mut i32,
) {
    if polylines.is_empty() {
        return;
    }
    let gs = gs_reg.name_for(style.color.a, next_id);
    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.set_stroke_rgb(style.color.r, style.color.g, style.color.b);
    content.set_line_width(style.width_pt);
    content.set_line_cap(LineCapStyle::RoundCap);
    content.set_line_join(LineJoinStyle::RoundJoin);
    if !style.dash_pt.is_empty() {
        content.set_dash_pattern(style.dash_pt.iter().copied(), 0.0);
    }
    for pts in polylines {
        if pts.len() < 2 {
            continue;
        }
        content.move_to(ox + pts[0].x as f32, oy + pts[0].y as f32);
        for p in &pts[1..] {
            content.line_to(ox + p.x as f32, oy + p.y as f32);
        }
    }
    content.stroke();
    content.restore_state();
}

fn draw_filled_poly_stream(
    content: &mut Content,
    tris: &[[glam::DVec2; 3]],
    color: ColorRgba,
    ox: f32,
    oy: f32,
    gs_reg: &mut GsRegistry,
    next_id: &mut i32,
) {
    if tris.is_empty() {
        return;
    }
    let gs = gs_reg.name_for(color.a, next_id);
    let is_opaque = color.a >= 0.999;
    content.save_state();
    content.set_parameters(Name(gs.as_bytes()));
    content.set_fill_rgb(color.r, color.g, color.b);
    if is_opaque {
        content.set_stroke_rgb(color.r, color.g, color.b);
        content.set_line_width(0.18);
        content.set_line_join(LineJoinStyle::BevelJoin);
    }
    for tri in tris {
        content.move_to(ox + tri[0].x as f32, oy + tri[0].y as f32);
        content.line_to(ox + tri[1].x as f32, oy + tri[1].y as f32);
        content.line_to(ox + tri[2].x as f32, oy + tri[2].y as f32);
        content.close_path();
        if is_opaque {
            content.fill_nonzero_and_stroke();
        } else {
            content.fill_nonzero();
        }
    }
    content.restore_state();
}

/// 将一个或多个视口面板渲染为纯矢量 PDF 字节流：
/// - Faceted + meshEdge：共享边去重，禁止额外 0.12pt 防缝描边
/// - Faceted 无 meshEdge + 不透明：自动启用 0.12pt 同色 Bevel 防白缝描边
/// - Faceted 无 meshEdge + PerSheetGroup 半透明：前/后表层分别写入独立 Isolated Transparency Group
///   （组内 alpha=1.0 + 0.12pt Bevel 防白缝，组外施加统一 alpha，彻底消除白缝与深色蛛网线）
pub fn write_vector_pdf(page_w_pt: f32, page_h_pt: f32, panels: &[ViewportPanel<'_>]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let page_id = Ref::new(3);
    let content_id = Ref::new(4);
    let mut next_id = 5_i32;

    let mut gs_reg = GsRegistry::new();
    let mut xobjects: Vec<(String, Ref, Rect, Vec<u8>)> = Vec::new();
    let mut page_content = Content::new();

    // 纯白页面背景
    page_content.save_state();
    page_content.set_fill_rgb(1.0, 1.0, 1.0);
    page_content.rect(0.0, 0.0, page_w_pt, page_h_pt);
    page_content.fill_nonzero();
    page_content.restore_state();

    for panel in panels {
        let ox = panel.offset_x_pt;
        let oy = panel.offset_y_pt;
        let (vw, vh) = panel.scene.viewport_pt;
        let vw_f = vw as f32;
        let vh_f = vh as f32;

        // 细灰边框标示物理 pt 视口边界
        page_content.save_state();
        page_content.set_stroke_rgb(0.84, 0.86, 0.89);
        page_content.set_line_width(0.5);
        page_content.rect(ox, oy, vw_f, vh_f);
        page_content.stroke();
        page_content.restore_state();

        // 视口裁剪
        page_content.save_state();
        page_content.rect(ox, oy, vw_f, vh_f);
        page_content.clip_nonzero();
        page_content.end_path();

        // 1) 所有网格的后表层（Back Sheet）
        for mesh in &panel.scene.meshes {
            let mat = &mesh.material;
            let alpha = mat.base_color.a;
            let is_opaque = alpha >= 0.999;

            if !mesh.back_tris.is_empty() {
                match mat.transparency {
                    TransparencyMode::PerSheetGroup if !is_opaque => {
                        let mut x_content = Content::new();
                        let use_bevel = mat.mesh_edge.is_none();
                        draw_triangles_stream(&mut x_content, &mesh.back_tris, 0.0, 0.0, use_bevel);
                        let x_name = format!("XO{}", xobjects.len());
                        let x_ref = Ref::new(next_id);
                        next_id += 1;
                        xobjects.push((
                            x_name.clone(),
                            x_ref,
                            Rect::new(0.0, 0.0, vw_f, vh_f),
                            x_content.finish(),
                        ));

                        let gs = gs_reg.name_for(alpha, &mut next_id);
                        page_content.save_state();
                        page_content.set_parameters(Name(gs.as_bytes()));
                        page_content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
                        page_content.x_object(Name(x_name.as_bytes()));
                        page_content.restore_state();
                    }
                    _ => {
                        let use_bevel = is_opaque && mat.mesh_edge.is_none();
                        let gs = gs_reg.name_for(alpha, &mut next_id);
                        page_content.save_state();
                        page_content.set_parameters(Name(gs.as_bytes()));
                        draw_triangles_stream(&mut page_content, &mesh.back_tris, ox, oy, use_bevel);
                        page_content.restore_state();
                    }
                }
            }

            if let Some(ref edge_style) = mat.mesh_edge {
                draw_edges_stream(
                    &mut page_content,
                    &mesh.back_mesh_edges,
                    edge_style,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }
        }

        // 2) 被遮挡的隐藏虚线（HLR hidden）与背面 wrapOnto 多边形
        for wp in &panel.scene.wrapped_polys {
            if !wp.front_facing {
                draw_filled_poly_stream(
                    &mut page_content,
                    &wp.tris,
                    wp.color,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }
        }
        for curve in &panel.scene.curves {
            if let Some(ref h_style) = curve.hidden_stroke {
                let hidden_lines: Vec<&[glam::DVec2]> = curve
                    .segments
                    .iter()
                    .filter(|s| !s.visible)
                    .map(|s| s.points.as_slice())
                    .collect();
                draw_polylines_stream(
                    &mut page_content,
                    &hidden_lines,
                    h_style,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }
        }

        // 3) 所有网格的前表层（Front Sheet）
        for mesh in &panel.scene.meshes {
            let mat = &mesh.material;
            let alpha = mat.base_color.a;
            let is_opaque = alpha >= 0.999;

            if !mesh.front_tris.is_empty() {
                match mat.transparency {
                    TransparencyMode::PerSheetGroup if !is_opaque => {
                        let mut x_content = Content::new();
                        let use_bevel = mat.mesh_edge.is_none();
                        draw_triangles_stream(
                            &mut x_content,
                            &mesh.front_tris,
                            0.0,
                            0.0,
                            use_bevel,
                        );
                        let x_name = format!("XO{}", xobjects.len());
                        let x_ref = Ref::new(next_id);
                        next_id += 1;
                        xobjects.push((
                            x_name.clone(),
                            x_ref,
                            Rect::new(0.0, 0.0, vw_f, vh_f),
                            x_content.finish(),
                        ));

                        let gs = gs_reg.name_for(alpha, &mut next_id);
                        page_content.save_state();
                        page_content.set_parameters(Name(gs.as_bytes()));
                        page_content.transform([1.0, 0.0, 0.0, 1.0, ox, oy]);
                        page_content.x_object(Name(x_name.as_bytes()));
                        page_content.restore_state();
                    }
                    _ => {
                        let use_bevel = is_opaque && mat.mesh_edge.is_none();
                        let gs = gs_reg.name_for(alpha, &mut next_id);
                        page_content.save_state();
                        page_content.set_parameters(Name(gs.as_bytes()));
                        draw_triangles_stream(
                            &mut page_content,
                            &mesh.front_tris,
                            ox,
                            oy,
                            use_bevel,
                        );
                        page_content.restore_state();
                    }
                }
            }

            if let Some(ref edge_style) = mat.mesh_edge {
                draw_edges_stream(
                    &mut page_content,
                    &mesh.front_mesh_edges,
                    edge_style,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }

            // 轮廓边与硬折痕边
            if let Some(ref sil_style) = mesh.silhouette_stroke {
                draw_edges_stream(
                    &mut page_content,
                    &mesh.silhouette_edges,
                    sil_style,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }
        }

        // 4) 正面 wrapOnto 贴面 2D 多边形
        for wp in &panel.scene.wrapped_polys {
            if wp.front_facing {
                draw_filled_poly_stream(
                    &mut page_content,
                    &wp.tris,
                    wp.color,
                    ox,
                    oy,
                    &mut gs_reg,
                    &mut next_id,
                );
            }
        }

        // 5) 前景可见实线（HLR visible）
        for curve in &panel.scene.curves {
            let visible_lines: Vec<&[glam::DVec2]> = curve
                .segments
                .iter()
                .filter(|s| s.visible)
                .map(|s| s.points.as_slice())
                .collect();
            draw_polylines_stream(
                &mut page_content,
                &visible_lines,
                &curve.visible_stroke,
                ox,
                oy,
                &mut gs_reg,
                &mut next_id,
            );
        }

        page_content.restore_state();
    }

    // 写入 PDF 结构
    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id).kids([page_id]).count(1);

    {
        let mut page = pdf.page(page_id);
        page.parent(pages_id);
        page.media_box(Rect::new(0.0, 0.0, page_w_pt, page_h_pt));
        page.contents(content_id);
        let mut resources = page.resources();
        {
            let mut ext_gs = resources.ext_g_states();
            for (name, gs_ref) in gs_reg.alpha_map.values() {
                ext_gs.pair(Name(name.as_bytes()), *gs_ref);
            }
        }
        if !xobjects.is_empty() {
            let mut xobjs = resources.x_objects();
            for (name, x_ref, _, _) in &xobjects {
                xobjs.pair(Name(name.as_bytes()), *x_ref);
            }
        }
    }

    // 写入 ExtGState 透明度对象
    for (&key, (_, gs_ref)) in &gs_reg.alpha_map {
        let a = key as f32 / 1000.0;
        let mut gs = pdf.ext_graphics(*gs_ref);
        gs.non_stroking_alpha(a);
        gs.stroking_alpha(a);
    }

    // 写入 PerSheetGroup Isolated Transparency Form XObject
    for (_, x_ref, bbox, data) in &xobjects {
        let mut form = pdf.form_xobject(*x_ref, data);
        form.bbox(*bbox);
        form.group().transparency().isolated(true);
    }

    let page_bytes = page_content.finish();
    pdf.stream(content_id, &page_bytes);
    pdf.finish()
}
