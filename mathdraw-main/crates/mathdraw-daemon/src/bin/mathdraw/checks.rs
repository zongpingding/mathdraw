use glam::{DMat4, DVec3 as P};
use mathdraw_core::*;
use mathdraw_export::{write_vector_pdf, write_vector_svg, ViewportPanel};
use std::{fs, path::Path};

fn sphere() -> TriMesh3D {
    TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1., u_segs: 16, v_segs: 8 })
}

pub fn geometry() -> Result<(), String> {
    let a = sphere();
    let b = a.transform_affine(DMat4::from_translation(P::X)).expect("translation");
    let (lo, hi) = b.bounding_box();
    if P::from(lo).distance(P::new(0., -1., -1.)) > WorldTolerance::BOUNDS_CHECK_EPS
        || P::from(hi).distance(P::new(2., 1., 1.)) > WorldTolerance::BOUNDS_CHECK_EPS
    {
        return Err("unexpected sphere bounds".into());
    }
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: P::ZERO,
        radius: 1.,
        z_min: -1.,
        z_max: 1.,
        u_segs: 32,
        v_segs: 4,
        capped: true,
    });
    let cut = split_mesh(
        &cyl,
        mathdraw_core::Cutter::Plane { plane: [0.45, 0., 1., 0.], spec: Default::default() },
        Default::default(),
    )
    .unwrap();
    let lens = boolean_meshes(BoolOp::Intersect, &a, &b)?;
    for m in [&cut.negative, &cut.positive, &lens] {
        if m.vertices.is_empty() || !is_watertight_mesh(m) {
            return Err("open or empty solid".into());
        }
    }
    let curves = intersect_implicit_surfaces("x^2+y^2-1", "z", &[], SsiSpec { grid_res: 12, ..Default::default() })?;
    if !curves.iter().any(|c| c.len() > 3) {
        return Err("missing circle intersection".into());
    }
    Ok(())
}

fn scene() -> Scene3D {
    let material = MaterialSpec {
        base_color: ColorRgba::new(1., 0., 0., 0.5),
        back_color: None,
        specular: 0.,
        shininess: 24.,
        crease_angle_deg: 32.,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    };
    Scene3D {
        meshes: vec![SceneMesh { mesh: sphere(), material, silhouette_stroke: None, hidden_silhouette_stroke: None }],
        curves: vec![],
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(P::Z * 5., P::ZERO, 2.),
        tuning: TuningSpec::default(),
    }
}

fn export(s: &Scene3D) -> Result<(Vec<u8>, String), String> {
    let panel = s.render_2d((160., 160.)).map_err(|e| e.to_string())?;
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &panel }];
    Ok((
        write_vector_pdf(160., 160., &panels, mathdraw_export::PdfTextMode::PdfOutlines).map_err(|e| e.to_string())?.0,
        write_vector_svg(160., 160., &panels),
    ))
}

pub fn render() -> Result<(), String> {
    let s = scene();
    let line = [P::new(-1.6, 0., -0.2), P::new(1.6, 0., -0.2)];
    let hlr = clip_curve_hlr(&line, &[&s.meshes[0].mesh], &s.camera, (160., 160.));
    let spans: Vec<_> = hlr.polylines.iter().map(|p| p.visible).collect();
    if spans != [true, false, true] {
        return Err(format!("unexpected visibility {spans:?}"));
    }
    let (pdf, _) = export(&s)?;
    pdf_contains(&pdf, &["/ShadingType 4", "/Transparency"])
}

pub fn formula(backend: FormulaBackend) -> Result<(), String> {
    let source = match backend {
        FormulaBackend::LaTeX => r"$\frac{x^2}{1+\sqrt{y}}$",
        FormulaBackend::Typst => "$frac(x^2, 1+sqrt(y))$",
    };
    let item = backend.provider().compile(source)?;
    let layout = item.layout;
    if layout.paths.is_empty()
        || ![layout.width_pt, layout.height_pt].iter().all(|x| x.is_finite() && *x > 0.)
        || !layout.paths.iter().flatten().flatten().all(|x| x.is_finite())
    {
        return Err("invalid formula layout".into());
    }
    let mut s = scene();
    s.meshes.clear();
    s.labels.push(Label3D {
        anchor: P::ZERO,
        offset_pt: glam::DVec2::ZERO,
        width_pt: layout.width_pt,
        height_pt: layout.height_pt,
        asset: item.asset,
        color_override: None,
    });
    let (pdf, svg) = export(&s)?;
    pdf_contains(&pdf, &["/Contents", "/Resources"])?;
    validate_svg(&svg)
}

fn validate_svg(text: &str) -> Result<(), String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    if !doc.root_element().has_tag_name("svg")
        || !doc.descendants().any(|n| n.has_tag_name("path") && n.attribute("d").is_some_and(|v| !v.is_empty()))
    {
        return Err("empty SVG".into());
    }
    Ok(())
}

fn pdf_contains(bytes: &[u8], keys: &[&str]) -> Result<(), String> {
    let text = String::from_utf8_lossy(bytes);
    if !text.starts_with("%PDF-") || !text.trim_end().ends_with("%%EOF") || !keys.iter().all(|k| text.contains(k)) {
        return Err(format!("invalid PDF or missing {keys:?}"));
    }
    Ok(())
}

fn glb(data: &[u8]) -> Result<(), String> {
    let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    if data.len() < 28 || &data[..4] != b"glTF" || word(4) != 2 || word(8) != data.len() || &data[16..20] != b"JSON" {
        return Err("invalid GLB header".into());
    }
    let end = 20 + word(12);
    if end + 8 >= data.len() || end + 8 + word(end) != data.len() || &data[end + 4..end + 8] != b"BIN\0" {
        return Err("invalid GLB chunks".into());
    }
    let doc: serde_json::Value = serde_json::from_slice(&data[20..end]).map_err(|e| e.to_string())?;
    if doc["meshes"][0].is_null() {
        return Err("empty GLB".into());
    }
    Ok(())
}

pub fn exports(dir: &Path) -> Result<(), String> {
    let read = |name: &str| fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    pdf_contains(&read("sphere.pdf")?, &["/Type /Page", "/Resources", "/Contents", "/ShadingType 4"])?;
    validate_svg(std::str::from_utf8(&read("sphere.svg")?).map_err(|e| e.to_string())?)?;
    glb(&read("sphere.glb")?)
}
