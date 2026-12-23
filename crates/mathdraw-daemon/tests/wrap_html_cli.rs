use mathdraw_core::scene::RenderedScene2D;
use mathdraw_core::{ColorRgba, FillRule, Overlay2DLayer, OverlayNode, Path2DItem, PathCmd};
use mathdraw_export::display_list::ResolvedPage;
use mathdraw_export::{
    CoordMode, ExportPolicy, MdvaFileWriter, MdvaLimits, MdvaReader, MdvaSpec, PlaybackMode, ViewportPanel,
};
use std::process::Command;

#[test]
fn mathdraw_cli_wrap_html_publishes_self_contained_html() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mdva_path = dir.path().join("sample.mdva");
    let html_path = dir.path().join("sample.html");

    let spec = MdvaSpec {
        expected_frames: 2,
        fps_num: 24,
        fps_den: 1,
        coord_mode: CoordMode::I32PlanarDelta,
        coord_scale: 128.0,
        playback_mode: PlaybackMode::Loop,
        export_policy: ExportPolicy::VectorOnly,
        compress_frames: true,
        page_background: ColorRgba::rgb(1.0, 1.0, 1.0),
        ..Default::default()
    };
    let mut writer = MdvaFileWriter::create(&mdva_path, spec).expect("create mdva writer");
    for i in 0..2u32 {
        let dx = i as f64 * 10.0;
        let item = Path2DItem {
            cmds: vec![
                PathCmd::MoveTo { x: 10.0 + dx, y: 10.0 },
                PathCmd::LineTo { x: 50.0 + dx, y: 10.0 },
                PathCmd::LineTo { x: 30.0 + dx, y: 40.0 },
                PathCmd::Close,
            ],
            fill: Some(ColorRgba::rgb(0.2, 0.5, 0.8)),
            fill_rule: FillRule::NonZero,
            stroke: None,
            dash_offset_pt: 0.0,
        };
        let mut scene = RenderedScene2D::empty((80.0, 60.0));
        scene.background = Some(ColorRgba::rgb(1.0, 1.0, 1.0));
        scene.overlays_2d.push(Overlay2DLayer::from_nodes(vec![OverlayNode::Path(item)]));
        let vp = ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene };
        let page =
            ResolvedPage { width_pt: 80.0, height_pt: 60.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &[vp] };
        writer.push_frame(i, &page).expect("push frame");
    }
    let report = writer.finish().expect("finish mdva");
    assert_eq!(report.frame_count, 2);

    // Sanity-check the MDVA file with MdvaReader.
    let raw = std::fs::read(&mdva_path).expect("read mdva");
    let reader = MdvaReader::open(&raw, MdvaLimits::default()).expect("parse mdva");
    assert_eq!(reader.metadata().footer.frame_count, 2);

    // Invoke `mathdraw wrap-html <IN.mdva> <OUT.html> --title "Demo <1>"`.
    let output = Command::new(env!("CARGO_BIN_EXE_mathdraw"))
        .args(["wrap-html", mdva_path.to_str().unwrap(), html_path.to_str().unwrap(), "--title", "Demo <1>"])
        .output()
        .expect("run mathdraw wrap-html");
    assert!(
        output.status.success(),
        "wrap-html failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let html = std::fs::read_to_string(&html_path).expect("read html");
    assert!(html.contains("<title>Demo &lt;1&gt;</title>"));
    assert!(html.contains("id=\"mdva-data\""));
    assert!(html.contains("inflateRawPureJs"));
}
