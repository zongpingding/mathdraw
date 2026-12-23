use mathdraw_core::*;

fn pen() -> StrokeStyle {
    StrokeStyle { line_cap: LineCap::Butt, ..StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 4.) }
}

fn path(d: &str, p: StrokeStyle) -> Asset2D {
    parse_svg_path_asset(d, None, Some(p)).unwrap()
}

fn extent(asset: &Asset2D, w: f64, h: f64) {
    let (x, y) = asset.size_pt();
    assert!((x - w).abs() <= 0.001 && (y - h).abs() <= 0.001, "actual {x} x {y}, expected {w} x {h}");
}

fn region(asset: &Asset2D) -> Region2Data {
    region_from_asset(asset.size_pt().1, asset).unwrap()
}

#[test]
fn physical_caps_and_thin_strokes_use_ink_bounds() {
    use PointClass::*;
    let line = "M0 0 L100 0";
    extent(&path(line, pen()), 100., 4.);
    for (cap, corner) in [(LineCap::Round, Outside), (LineCap::Square, Inside)] {
        let asset = path(line, StrokeStyle { line_cap: cap, ..pen() });
        extent(&asset, 104., 4.);
        assert_eq!(region_sign(&region(&asset), &[[0.1, 0.1], [0.1, 2.]]), [corner, Inside]);
    }
    extent(&path("M0 0 L1000 0", StrokeStyle { width_pt: 0.2, ..pen() }), 1000., 0.2);
}

#[test]
fn path_and_svg_dashes_preserve_gaps_and_caps() {
    use PointClass::*;
    let cmds = vec![PathCmd::MoveTo { x: 0., y: 0. }, PathCmd::LineTo { x: 100., y: 0. }];
    let p = StrokeStyle { dash_pt: vec![12., 5.], ..pen() };
    let a = build_path2d_asset(&[Path2DItem {
        cmds,
        fill: None,
        fill_rule: mathdraw_core::FillRule::NonZero,
        stroke: Some(p.clone()),
        dash_offset_pt: 0.0,
    }])
    .unwrap();
    for ink in [a, path("M0 0 L100 0", p)] {
        extent(&ink, 97., 4.);
        let r = region(&ink);
        assert_eq!(r.components.len(), 6);
        assert_eq!(
            region_sign(&r, &[[1., 2.], [13., 2.], [18., 2.], [84., 2.], [96., 2.]]),
            [Inside, Outside, Inside, Outside, Inside]
        );
    }
    let dots = path("M0 0 L100 0", StrokeStyle { line_cap: LineCap::Round, dash_pt: vec![0., 5.], ..pen() });
    assert_eq!(region(&dots).components.len(), 20);
    let odd = StrokeStyle { dash_pt: vec![2., 3., 4.], ..pen() };
    assert_eq!(odd.dash_phase(28.), 10.);
    assert_eq!(region(&path("M0 0 L18 0", odd)).components.len(), 3);
}

#[test]
fn miter_cutoff_matches_the_two_lab_triangles() {
    for (x, y) in [(126.0_f64, 84.0_f64), (270.4, 28.6), (-126., 84.)] {
        let ratio = 1. / (0.5 * y.atan2(x.abs())).sin();
        let d = format!("M0 0 L{x} 0 L0 {y} Z");
        let draw = |join, limit| path(&d, StrokeStyle { line_join: join, miter_limit: limit, width_pt: 1.35, ..pen() });
        let bevel = draw(LineJoin::Bevel, 4.);
        for limit in [4., 10., 20.] {
            let ink = draw(LineJoin::Miter, limit);
            let w = ink.size_pt().0;
            if ratio > limit as f64 {
                assert!((w - bevel.size_pt().0).abs() < 0.001);
            } else {
                let want = x.abs() + 0.675 * (1. + (ratio * ratio - 1.).sqrt());
                assert!((w - want).abs() < 0.001, "{w} vs {want}");
            }
            assert_eq!(region(&ink).components[0].holes.len(), 1);
        }
    }
}

fn svg(attributes: &str) -> Asset2D {
    let xml = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60"><path {attributes}/></svg>"#);
    load_svg_bytes(xml.as_bytes()).unwrap()
}

#[test]
fn import_expands_before_transform_and_honors_paint_order() {
    let ink = svg(
        r#"d="M0 0 L10 0" transform="rotate(90) scale(-2,3)" stroke="red" stroke-width="4" stroke-linecap="round" fill="none""#,
    );
    extent(&ink, 12., 28.);
    let ink = svg(
        r#"d="M0 0 H100 V40 H0 Z M5 5 H80 V30 H5 Z" stroke="blue" stroke-width="2" fill="red" paint-order="stroke fill""#,
    );
    let Asset2D::Vector { shapes, .. } = ink else { panic!() };
    let fill = shapes.last().unwrap();
    assert_eq!(fill.fill.unwrap().r, 1.);
    assert!(fill.holes.is_empty());
    let d = svg(r#"d="M0 0 H100" stroke="red" stroke-dasharray="12 5" stroke-dashoffset="5" fill="none""#);
    assert_eq!(region_sign(&region(&d), &[[8., 0.5], [13., 0.5]]), [PointClass::Outside, PointClass::Inside]);
}

#[test]
fn curved_and_closed_dashes_and_overlapping_ink() {
    let p = StrokeStyle { dash_pt: vec![10., 4.], ..pen() };
    let curve = path("M0 0 C0 70 90 70 90 0", p.clone());
    assert!(region(&curve).components.len() > 6);
    let square = path("M0 0 H40 V40 H0 Z", p);
    assert_eq!(region(&square).components.len(), 11);
    let repeated = path("M0 0 H40 M10 0 H50", pen());
    assert!((region(&repeated).signed_area() - 200.).abs() < 0.001);
    let cross = path("M0 0 L20 20 L0 20 L20 0", pen());
    assert_eq!(region(&cross).components.len(), 1);
}

#[test]
fn blank_asset_is_distinct_from_excessive_expansion() {
    for p in [StrokeStyle { width_pt: 0., ..pen() }, StrokeStyle { dash_pt: vec![0., 5.], ..pen() }] {
        let Asset2D::Vector { shapes, .. } = path("M0 0 H100", p) else { panic!() };
        assert!(shapes.is_empty());
    }
    let gap = svg(r#"d="M0 0 H2" stroke="red" fill="none" stroke-dasharray="2 8" stroke-dashoffset="4""#);
    assert!(matches!(gap,Asset2D::Vector {shapes,..} if shapes.is_empty()));
    let dense = StrokeStyle { dash_pt: vec![0.00001, 0.00001], ..pen() };
    let err = parse_svg_path_asset("M0 0 H100", None, Some(dense)).unwrap_err();
    assert!(err.contains("budget"));
    extent(&path("M0 0 H0.01", pen()), 0.01, 4.);
}

#[test]
fn nested_uses_apply_each_local_transform_once() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200">
      <defs><path id="bar" d="M0 0 H10" fill="none" stroke="blue" stroke-width="4"/>
      <use href="#bar" id="copy" transform="scale(2 3)"/></defs>
      <g transform="translate(180,20)"><use href="#copy" transform="rotate(90)"/></g>
      </svg>"##;
    extent(&load_svg_bytes(source).unwrap(), 12., 20.);
}

#[test]
fn arc_ends_at_input_and_flattened_round_cap_tracks_circle() {
    let cmds = [
        PathCmd::MoveTo { x: 0., y: 0. },
        PathCmd::ArcTo {
            x: 41.123456789,
            y: 5.987654321,
            rx: 24.,
            ry: 20.,
            x_rot_deg: 20.,
            large_arc: false,
            sweep: true,
        },
    ];
    let flat = flatten_cmd_to_pdf_ops(&cmds);
    assert!(matches!(flat.last(),Some(PathCmd::LineTo{x,y}) if (*x,*y)==(41.123456789,5.987654321)));
    let a = path("M0 0 H100", StrokeStyle { line_cap: LineCap::Round, ..pen() });
    let r = region(&a);
    assert_eq!(r.components.len(), 1);
    assert!(r.components[0].holes.is_empty());
    let ring = &r.components[0].outer;
    let mut err = 0.0_f64;
    for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        for k in 0..=16 {
            let t = f64::from(k) / 16.;
            let x = p[0] * (1. - t) + q[0] * t;
            let y = p[1] * (1. - t) + q[1] * t;
            err = err.max(((x - x.clamp(2., 102.)).hypot(y - 2.) - 2.).abs());
        }
    }
    eprintln!("round cap max error {err} pt");
    assert!(err < 0.01);
}
