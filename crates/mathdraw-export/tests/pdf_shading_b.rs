//! Production PDF Type 4 readback and opaque coverage merging tests.
use flate2::read::ZlibDecoder;
use glam::{DVec2, DVec3};
use mathdraw_core::scene::{ProjectedEdge2D, ProjectedMesh2D, ProjectedTri2D};
use mathdraw_core::{
    build_polyhedron, CameraSpec, ColorRgba, LightingSpec, MaterialSpec, MeshEdge, RenderedScene2D, Scene3D, SceneMesh,
    ShadingMode, StrokeStyle, TransparencyMode, TuningSpec,
};
use mathdraw_export::{write_vector_pdf_with_options, CoordBits, PdfExportOptions, PdfTextMode, ViewportPanel};
use std::io::Read;

struct DecodedShading {
    bits: u8,
    decode: [f64; 4],
    verts: Vec<(u64, u64, [u8; 3])>,
}

fn parse_number_after(haystack: &str, key: &str) -> Option<f64> {
    let idx = haystack.find(key)?;
    let rest = haystack[idx + key.len()..].trim_start();
    let token = rest.split_whitespace().next()?;
    token.parse::<f64>().ok()
}

fn parse_decode_xy(dict: &str) -> Option<[f64; 4]> {
    let idx = dict.find("/Decode")?;
    let rest = &dict[idx + "/Decode".len()..];
    let a = rest.find('[')?;
    let b = rest[a + 1..].find(']')?;
    let nums: Vec<f64> = rest[a + 1..a + 1 + b].split_whitespace().filter_map(|s| s.parse::<f64>().ok()).collect();
    if nums.len() >= 4 {
        Some([nums[0], nums[1], nums[2], nums[3]])
    } else {
        None
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn read_be_uint(bytes: &[u8]) -> u64 {
    let mut v = 0u64;
    for &b in bytes {
        v = (v << 8) | (b as u64);
    }
    v
}

fn unpack_vertices(raw: &[u8], bits: u8) -> Vec<(u64, u64, [u8; 3])> {
    let cb = (bits as usize) / 8;
    let rec = 1 + 2 * cb + 3;
    assert_eq!(raw.len() % rec, 0, "Type 4 stream byte length must be a multiple of record size");
    let mut out = Vec::with_capacity(raw.len() / rec);
    for chunk in raw.chunks_exact(rec) {
        assert_eq!(chunk[0], 0, "expected free-form triangle edge flag 0");
        let qx = read_be_uint(&chunk[1..1 + cb]);
        let qy = read_be_uint(&chunk[1 + cb..1 + 2 * cb]);
        let rgb = [chunk[1 + 2 * cb], chunk[2 + 2 * cb], chunk[3 + 2 * cb]];
        out.push((qx, qy, rgb));
    }
    out
}

fn extract_type4_shadings(pdf: &[u8]) -> Vec<DecodedShading> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let marker = b"/ShadingType 4";
    while let Some(hit) = find_subslice(pdf, marker, pos) {
        let dict_start = pdf[..hit].iter().rposition(|&b| b == b'<').unwrap_or(hit);
        let stream_kw = find_subslice(pdf, b"stream", hit).expect("Type 4 stream keyword");
        let end_kw = find_subslice(pdf, b"endstream", stream_kw).expect("Type 4 endstream");
        let dict_str = String::from_utf8_lossy(&pdf[dict_start..stream_kw]);
        let bits = parse_number_after(&dict_str, "/BitsPerCoordinate").expect("BitsPerCoordinate") as u8;
        let decode = parse_decode_xy(&dict_str).expect("Decode array");
        let mut s_start = stream_kw + b"stream".len();
        if pdf.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if pdf.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let mut s_end = end_kw;
        while s_end > s_start && matches!(pdf[s_end - 1], b'\n' | b'\r') {
            s_end -= 1;
        }
        let payload = &pdf[s_start..s_end];
        let raw = if dict_str.contains("/FlateDecode") {
            let mut dec = ZlibDecoder::new(payload);
            let mut buf = Vec::new();
            dec.read_to_end(&mut buf).expect("zlib decode Type 4");
            buf
        } else {
            payload.to_vec()
        };
        out.push(DecodedShading { bits, decode, verts: unpack_vertices(&raw, bits) });
        pos = end_kw + b"endstream".len();
    }
    out
}

fn reconstruct_xy(sh: &DecodedShading, qx: u64, qy: u64) -> (f64, f64) {
    let max_q = ((1u64 << (sh.bits as u32)) - 1) as f64;
    let x = sh.decode[0] + (qx as f64 / max_q) * (sh.decode[1] - sh.decode[0]);
    let y = sh.decode[2] + (qy as f64 / max_q) * (sh.decode[3] - sh.decode[2]);
    (x, y)
}

fn base_projected_mesh(tris: Vec<ProjectedTri2D>, shading: ShadingMode, alpha: f32) -> ProjectedMesh2D {
    let tri_mesh = build_polyhedron(
        &[DVec3::new(0.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, 1.0, 0.0)],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let material = MaterialSpec {
        base_color: ColorRgba::new(0.4, 0.5, 0.6, alpha),
        back_color: None,
        specular: 0.0,
        shininess: 16.0,
        crease_angle_deg: 30.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerFacet,
        shading,
    };
    let scene = Scene3D {
        meshes: vec![SceneMesh { mesh: tri_mesh, material, silhouette_stroke: None, hidden_silhouette_stroke: None }],
        curves: Vec::new(),
        decals: Vec::new(),
        labels: Vec::new(),
        markers_3d: Vec::new(),
        overlays_2d: Vec::new(),
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(DVec3::Z * 5.0, DVec3::ZERO, 2.0),
        tuning: TuningSpec::default(),
    };
    let mut m = scene.render_2d((200.0, 200.0)).unwrap().meshes.pop().unwrap();
    m.front_tris = tris;
    m.back_tris.clear();
    m.front_clip_contours.clear();
    m.back_clip_contours.clear();
    m.front_mesh_edges.clear();
    m.back_mesh_edges.clear();
    m.smooth_silhouettes = Default::default();
    m.hidden_smooth_silhouettes = Default::default();
    m
}

fn make_scene(meshes: Vec<ProjectedMesh2D>, w: f64, h: f64) -> RenderedScene2D {
    let mut s = RenderedScene2D::empty((w, h));
    s.meshes = meshes;
    s
}

fn check_quad_readback(pts: [DVec2; 4], bits: CoordBits, corrupt_decode_dx: f64) -> Result<(f64, bool), String> {
    let c = [
        ColorRgba::rgb(0.85, 0.25, 0.20),
        ColorRgba::rgb(0.20, 0.75, 0.35),
        ColorRgba::rgb(0.15, 0.35, 0.85),
        ColorRgba::rgb(0.80, 0.70, 0.20),
    ];
    let t0 = ProjectedTri2D::from_display([pts[0], pts[1], pts[2]], [c[0], c[1], c[2]]);
    let t1 = ProjectedTri2D::from_display([pts[0], pts[2], pts[3]], [c[0], c[2], c[3]]);
    let scene = make_scene(vec![base_projected_mesh(vec![t0, t1], ShadingMode::Gouraud, 1.0)], 600.0, 600.0);
    let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene }];
    let opts = PdfExportOptions { coord_bits: bits, direct_opaque_l0: true };
    let (pdf, _) =
        write_vector_pdf_with_options(600.0, 600.0, &panels, PdfTextMode::PdfOutlines, opts).expect("pdf export");
    let mut shadings = extract_type4_shadings(&pdf);
    assert_eq!(shadings.len(), 1, "expected 1 Type 4 shading");
    let sh = &mut shadings[0];
    assert_eq!(sh.bits, bits.bits());
    assert_eq!(sh.verts.len(), 6, "expected 2 triangles = 6 vertices");
    sh.decode[1] += corrupt_decode_dx;

    let shared_ok = sh.verts[0].0 == sh.verts[3].0
        && sh.verts[0].1 == sh.verts[3].1
        && sh.verts[2].0 == sh.verts[4].0
        && sh.verts[2].1 == sh.verts[4].1;

    let expected = [pts[0], pts[1], pts[2], pts[0], pts[2], pts[3]];
    let max_q = bits.max_quant() as f64;
    let tol_x = 0.5 * (sh.decode[1] - sh.decode[0]).abs() / max_q + 1e-9;
    let tol_y = 0.5 * (sh.decode[3] - sh.decode[2]).abs() / max_q + 1e-9;
    let mut max_err = 0.0_f64;
    for (v, e) in sh.verts.iter().zip(expected.iter()) {
        let (rx, ry) = reconstruct_xy(sh, v.0, v.1);
        let dx = (rx - e.x).abs();
        let dy = (ry - e.y).abs();
        max_err = max_err.max(dx).max(dy);
        if dx > tol_x || dy > tol_y {
            return Err(format!("drift dx={dx:.3e} (tol {tol_x:.3e}), dy={dy:.3e} (tol {tol_y:.3e})"));
        }
    }
    Ok((max_err, shared_ok))
}

#[test]
fn b1_production_pdf_readback_quantization_and_negative_control() {
    let cases = [
        (
            "normal",
            [DVec2::new(10.0, 20.0), DVec2::new(410.0, 20.0), DVec2::new(410.0, 320.0), DVec2::new(10.0, 320.0)],
        ),
        (
            "neg_zero_cross",
            [
                DVec2::new(-120.25, -40.75),
                DVec2::new(80.5, -40.75),
                DVec2::new(80.5, 95.125),
                DVec2::new(-120.25, 95.125),
            ],
        ),
        (
            "large_offset",
            [
                DVec2::new(10_000.1, 20_000.2),
                DVec2::new(10_500.3, 20_000.2),
                DVec2::new(10_500.3, 20_400.4),
                DVec2::new(10_000.1, 20_400.4),
            ],
        ),
        (
            "tiny_span",
            [
                DVec2::new(100.0, 100.0),
                DVec2::new(100.0004, 100.0),
                DVec2::new(100.0004, 100.0003),
                DVec2::new(100.0, 100.0003),
            ],
        ),
        (
            "half_step",
            [
                DVec2::new(0.0, 0.0),
                DVec2::new(499.9999847, 0.0),
                DVec2::new(499.9999847, 499.9999847),
                DVec2::new(0.0, 499.9999847),
            ],
        ),
        (
            "sliver",
            [DVec2::new(10.0, 10.0), DVec2::new(510.0, 10.0), DVec2::new(510.0, 10.02), DVec2::new(10.0, 10.02)],
        ),
    ];
    for bits in [CoordBits::Bits16, CoordBits::Bits24, CoordBits::Bits32] {
        for (name, pts) in cases {
            let (err, shared_ok) = check_quad_readback(pts, bits, 0.0)
                .unwrap_or_else(|e| panic!("case {name} bits={} failed: {e}", bits.bits()));
            assert!(shared_ok, "shared vertices must be bit-identical for {name}");
            if bits == CoordBits::Bits24 {
                assert!(err < 1e-4, "24-bit max error too large on {name}: {err}");
            }
        }
    }
    let neg = check_quad_readback(cases[4].1, CoordBits::Bits24, 0.001);
    assert!(neg.is_err(), "negative control with mismatched /Decode must fail");
}

#[test]
fn b0_b2_contiguous_opaque_merging_and_barrier_isolation() {
    let pts = [DVec2::new(50.0, 50.0), DVec2::new(350.0, 50.0), DVec2::new(350.0, 350.0), DVec2::new(50.0, 350.0)];
    let c = [
        ColorRgba::rgb(0.9, 0.2, 0.2),
        ColorRgba::rgb(0.2, 0.8, 0.3),
        ColorRgba::rgb(0.2, 0.3, 0.9),
        ColorRgba::rgb(0.8, 0.7, 0.2),
    ];
    let t0 = ProjectedTri2D::from_display([pts[0], pts[1], pts[2]], [c[0], c[1], c[2]]);
    let t1 = ProjectedTri2D::from_display([pts[0], pts[2], pts[3]], [c[0], c[2], c[3]]);

    let intact =
        make_scene(vec![base_projected_mesh(vec![t0.clone(), t1.clone()], ShadingMode::Gouraud, 1.0)], 400.0, 400.0);
    let split = make_scene(
        vec![
            base_projected_mesh(vec![t0.clone()], ShadingMode::Gouraud, 1.0),
            base_projected_mesh(vec![t1.clone()], ShadingMode::Gouraud, 1.0),
        ],
        400.0,
        400.0,
    );
    let opts = PdfExportOptions::default();
    let (pdf_intact, _) = write_vector_pdf_with_options(
        400.0,
        400.0,
        &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &intact }],
        PdfTextMode::PdfOutlines,
        opts,
    )
    .unwrap();
    let (pdf_split, _) = write_vector_pdf_with_options(
        400.0,
        400.0,
        &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &split }],
        PdfTextMode::PdfOutlines,
        opts,
    )
    .unwrap();
    let sh_intact = extract_type4_shadings(&pdf_intact);
    let sh_split = extract_type4_shadings(&pdf_split);
    assert_eq!(sh_intact.len(), 1, "intact quad should emit 1 Type 4 stream");
    assert_eq!(sh_split.len(), 1, "consecutive opaque batches must merge into 1 Type 4 stream");
    assert_eq!(sh_intact[0].bits, 24);
    assert_eq!(sh_split[0].bits, 24);

    let mut b0 = base_projected_mesh(vec![t0], ShadingMode::Gouraud, 1.0);
    b0.material.mesh_edge = Some(MeshEdge::TriangleEdges(StrokeStyle::solid(ColorRgba::rgb(0.0, 0.0, 0.0), 1.0)));
    b0.front_mesh_edges.push(ProjectedEdge2D { source_face: 0, a: pts[0], b: pts[2], depth: 0.0 });
    let barrier = make_scene(vec![b0, base_projected_mesh(vec![t1], ShadingMode::Gouraud, 1.0)], 400.0, 400.0);
    let (pdf_barrier, _) = write_vector_pdf_with_options(
        400.0,
        400.0,
        &[ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &barrier }],
        PdfTextMode::PdfOutlines,
        opts,
    )
    .unwrap();
    assert_eq!(
        extract_type4_shadings(&pdf_barrier).len(),
        2,
        "intervening non-empty mesh edge must flush opaque run and emit 2 Type 4 streams"
    );
}

fn write_pdf_file(path: &std::path::Path, scene: &RenderedScene2D, opts: PdfExportOptions) {
    let (w, h) = scene.viewport_pt;
    let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene }];
    let (pdf, _) =
        write_vector_pdf_with_options(w as f32, h as f32, &panels, PdfTextMode::PdfOutlines, opts).expect("pdf export");
    std::fs::write(path, pdf).expect("write pdf");
}

fn with_clip_and_skirt(mut m: ProjectedMesh2D) -> ProjectedMesh2D {
    m.front_clip_contours = mathdraw_core::clip_contour::build_smooth_clip_and_skirt(&mut m.front_tris);
    m
}

fn make_disc_tris(cx: f64, cy: f64, r: f64, n: usize, col: ColorRgba) -> Vec<ProjectedTri2D> {
    let mut tris = Vec::with_capacity(n);
    for i in 0..n {
        let a0 = (i as f64) * std::f64::consts::TAU / (n as f64);
        let a1 = ((i + 1) as f64) * std::f64::consts::TAU / (n as f64);
        let p0 = DVec2::new(cx, cy);
        let p1 = DVec2::new(cx + r * a0.cos(), cy + r * a0.sin());
        let p2 = DVec2::new(cx + r * a1.cos(), cy + r * a1.sin());
        tris.push(ProjectedTri2D::from_display([p0, p1, p2], [col, col, col]));
    }
    tris
}

#[test]
fn b0_b1_b2_dump_audit_pdfs_when_requested() {
    let Ok(dir) = std::env::var("MATHDRAW_STAGE_B_OUT") else { return };
    let out = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&out).unwrap();
    let pts = [DVec2::new(40.0, 40.0), DVec2::new(260.0, 40.0), DVec2::new(260.0, 260.0), DVec2::new(40.0, 260.0)];
    let c = [
        ColorRgba::rgb(0.85, 0.20, 0.18),
        ColorRgba::rgb(0.18, 0.65, 0.28),
        ColorRgba::rgb(0.16, 0.30, 0.82),
        ColorRgba::rgb(0.82, 0.68, 0.16),
    ];
    let t0 = ProjectedTri2D::from_display([pts[0], pts[1], pts[2]], [c[0], c[1], c[2]]);
    let t1 = ProjectedTri2D::from_display([pts[0], pts[2], pts[3]], [c[0], c[2], c[3]]);
    let opts = PdfExportOptions::default();

    for (bg_name, bg) in [("white", ColorRgba::rgb(1.0, 1.0, 1.0)), ("black", ColorRgba::rgb(0.0, 0.0, 0.0))] {
        let mut intact = make_scene(
            vec![with_clip_and_skirt(base_projected_mesh(vec![t0.clone(), t1.clone()], ShadingMode::Gouraud, 1.0))],
            300.0,
            300.0,
        );
        intact.background = Some(bg);
        write_pdf_file(&out.join(format!("quad_intact_{bg_name}.pdf")), &intact, opts);

        let mut split = make_scene(
            vec![
                with_clip_and_skirt(base_projected_mesh(vec![t0.clone()], ShadingMode::Gouraud, 1.0)),
                with_clip_and_skirt(base_projected_mesh(vec![t1.clone()], ShadingMode::Gouraud, 1.0)),
            ],
            300.0,
            300.0,
        );
        split.background = Some(bg);
        write_pdf_file(&out.join(format!("quad_split_{bg_name}.pdf")), &split, opts);
    }

    // Type 4 overlap order verification (A then B vs B then A).
    let red = ColorRgba::rgb(0.90, 0.12, 0.12);
    let blue = ColorRgba::rgb(0.12, 0.25, 0.90);
    let ta = ProjectedTri2D::from_display(
        [DVec2::new(40.0, 60.0), DVec2::new(240.0, 60.0), DVec2::new(140.0, 240.0)],
        [red; 3],
    );
    let tb = ProjectedTri2D::from_display(
        [DVec2::new(60.0, 220.0), DVec2::new(260.0, 220.0), DVec2::new(160.0, 40.0)],
        [blue; 3],
    );
    let mut ab =
        make_scene(vec![base_projected_mesh(vec![ta.clone(), tb.clone()], ShadingMode::Gouraud, 1.0)], 300.0, 300.0);
    ab.background = Some(ColorRgba::rgb(1.0, 1.0, 1.0));
    write_pdf_file(&out.join("overlap_ab.pdf"), &ab, opts);
    let mut ba = make_scene(vec![base_projected_mesh(vec![tb, ta], ShadingMode::Gouraud, 1.0)], 300.0, 300.0);
    ba.background = Some(ColorRgba::rgb(1.0, 1.0, 1.0));
    write_pdf_file(&out.join("overlap_ba.pdf"), &ba, opts);

    // Unstroked circle: Clipped+Skirt (production default) vs Direct L0.
    let disc = make_disc_tris(150.0, 150.0, 100.0, 64, ColorRgba::rgb(0.15, 0.35, 0.70));
    let mut disc_scene =
        make_scene(vec![with_clip_and_skirt(base_projected_mesh(disc, ShadingMode::Gouraud, 1.0))], 300.0, 300.0);
    disc_scene.background = Some(ColorRgba::rgb(1.0, 1.0, 1.0));
    write_pdf_file(
        &out.join("disc_clipped.pdf"),
        &disc_scene,
        PdfExportOptions { coord_bits: CoordBits::Bits24, direct_opaque_l0: false },
    );
    write_pdf_file(
        &out.join("disc_l0.pdf"),
        &disc_scene,
        PdfExportOptions { coord_bits: CoordBits::Bits24, direct_opaque_l0: true },
    );
    write_pdf_file(
        &out.join("disc_bits16.pdf"),
        &disc_scene,
        PdfExportOptions { coord_bits: CoordBits::Bits16, direct_opaque_l0: false },
    );
    write_pdf_file(
        &out.join("disc_bits32.pdf"),
        &disc_scene,
        PdfExportOptions { coord_bits: CoordBits::Bits32, direct_opaque_l0: false },
    );
}

fn page_ops(pdf: &[u8]) -> String {
    let page = find_subslice(pdf, b"\n4 0 obj\n", 0).unwrap();
    let stream = find_subslice(pdf, b"stream\n", page).unwrap() + b"stream\n".len();
    let mut ops = String::new();
    ZlibDecoder::new(&pdf[stream..]).read_to_string(&mut ops).unwrap();
    ops
}

#[test]
fn occluding_front_faces_have_a_separate_antialiased_clip() {
    let back = ColorRgba::rgb(0.2, 0.3, 0.9);
    let near = ColorRgba::rgb(0.9, 0.1, 0.2);
    let plane = |x, y| DVec2::new(x, y);
    let points = [plane(0., 0.), plane(180., 0.), plane(180., 180.), plane(0., 180.)];
    let base = [
        ProjectedTri2D::from_display([points[0], points[1], points[2]], [back; 3]),
        ProjectedTri2D::from_display([points[0], points[2], points[3]], [back; 3]),
    ];
    let lip = ProjectedTri2D::from_display([plane(25., 37.), plane(158., 45.), plane(90., 135.)], [near; 3]);
    let sheet = |tris| with_clip_and_skirt(base_projected_mesh(tris, ShadingMode::Gouraud, 1.0));
    // A fold within one front-facing sheet and two overlapping objects have the same coverage.
    for meshes in
        [vec![sheet([base.to_vec(), vec![lip.clone()]].concat())], vec![sheet(base.to_vec()), sheet(vec![lip])]]
    {
        let scene = make_scene(meshes, 200., 200.);
        let panel = ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &scene };
        let (pdf, _) = mathdraw_export::write_vector_pdf(200., 200., &[panel], PdfTextMode::PdfOutlines).unwrap();
        let ops = page_ops(&pdf);
        assert_eq!(ops.matches("W*\nn\n").count(), 3, "base, visible plane and lip each need a clip: {ops}");
        let (background, foreground) = ops.split_once("/SH0 sh").unwrap();
        assert!(background.contains("180 180 "));
        assert!(foreground.contains("25 37 ") && foreground.contains("158 45 ") && foreground.contains("90 135 "));
        let meshes = extract_type4_shadings(&pdf);
        assert_eq!(meshes.len(), 3);
        let lip_id = (1..=2).find(|&i| meshes[i].verts.iter().all(|(_, _, rgb)| rgb[0] > rgb[2])).unwrap();
        assert!(foreground.contains(&format!("W*\nn\n/SH{lip_id} sh")));
        assert!(meshes[lip_id].verts.len() > 3, "bleed must cover partial pixels outside the lip");
        assert!(meshes[3 - lip_id].verts.iter().all(|(_, _, rgb)| rgb[2] > rgb[0]));
    }
}

#[test]
fn creases_split_even_without_area_overlap_in_meshes_and_raw_overlays() {
    use mathdraw_core::{Overlay2DLayer, OverlayNode};
    let p = DVec2::new;
    let cap = ColorRgba::rgb(0.2, 0.1, 0.1);
    let wall = ColorRgba::rgb(0.9, 0.45, 0.3);
    let edge = [p(18., 11.), p(88., 43.)];
    // The two orientations exercise both winding conventions in a raw overlay.
    let tris = vec![
        ProjectedTri2D::from_display([edge[0], edge[1], p(60., 4.)], [cap; 3]),
        ProjectedTri2D::from_display([edge[0], edge[1], p(13., 92.)], [wall; 3]),
    ];
    let mesh = make_scene(vec![base_projected_mesh(tris.clone(), ShadingMode::Gouraud, 1.)], 100., 100.);
    let mut overlay = make_scene(vec![], 100., 100.);
    overlay.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::TriBatch(tris)]));
    for scene in [&mesh, &overlay] {
        let panel = ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene };
        let (pdf, _) = mathdraw_export::write_vector_pdf(100., 100., &[panel], PdfTextMode::PdfOutlines).unwrap();
        let ops = page_ops(&pdf);
        assert_eq!(ops.matches("W*\nn\n").count(), 3, "missing cap or wall clip");
        let data = extract_type4_shadings(&pdf);
        assert_eq!(data.len(), 3);
        assert!(data[0].verts.iter().any(|v| v.2[0] > 200) && data[0].verts.iter().any(|v| v.2[0] < 80));
        for stream in &data[1..] {
            assert!(stream.verts.iter().all(|v| v.2 == stream.verts[0].2), "two sides of a crease share a stream");
        }
        assert_ne!(data[1].verts[0].2, data[2].verts[0].2);
    }
}

#[test]
fn partial_shared_edge_compares_both_interpolated_endpoint_colours() {
    let p = DVec2::new;
    let grey = |v| ColorRgba::rgb(v, v, v);
    let top = ProjectedTri2D::from_display([p(10., 35.), p(90., 35.), p(50., 80.)], [grey(0.), grey(1.), grey(0.5)]);
    // The visible edge meets the middle half of a longer edge. Both colour
    // fields agree at the midpoint, even when they run in opposite directions.
    for (a, b, clips) in [(0.25, 0.75, 1), (0.75, 0.25, 3)] {
        let bottom =
            ProjectedTri2D::from_display([p(30., 35.), p(70., 35.), p(50., 10.)], [grey(a), grey(b), grey(0.5)]);
        let mesh = base_projected_mesh(vec![top.clone(), bottom], ShadingMode::Gouraud, 1.);
        let scene = make_scene(vec![mesh], 100., 100.);
        let panel = ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &scene };
        let (pdf, _) = mathdraw_export::write_vector_pdf(100., 100., &[panel], PdfTextMode::PdfOutlines).unwrap();
        assert_eq!(page_ops(&pdf).matches("W*\nn\n").count(), clips, "endpoint colours {a} and {b}");
    }
}
