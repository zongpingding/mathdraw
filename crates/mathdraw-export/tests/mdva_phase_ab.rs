use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use glam::DVec3 as P;
use mathdraw_core::*;
use mathdraw_export::display_list::{DisplayPathCmd, ResolvedPage};
use mathdraw_export::mdva::crc32_ieee;
use mathdraw_export::mdva::types::{
    CHUNK_FLAG_REQUIRED, MDVA_FOOTER_BYTES, MDVA_HEADER_BYTES, OP_POP_GROUP, OP_PUSH_CLIP, OP_PUSH_GROUP,
};
use mathdraw_export::{
    write_self_contained_html_from_reader, CoordMode, DecodedOp, ExportPolicy, MdvaError, MdvaFileWriter, MdvaLimits,
    MdvaReader, MdvaSpec, MdvaWriter, PlaybackMode, ViewportPanel,
};

const NODE_DECODER_CONTRACT_SCRIPT: &str = r#"
const fs = require('fs');
const { MdvaDocument } = require(process.argv[1]);
(async () => {
  const summaries = [];
  for (const file of [process.argv[2], process.argv[3]]) {
    const doc = new MdvaDocument(fs.readFileSync(file));
    const frameOpCounts = [];
    for (let i = 0; i < doc.footer.frameCount; i++) {
      const f = await doc.decodeFrame(i);
      frameOpCounts.push(f.ops.length);
    }
    summaries.push({
      widthPt: doc.header.widthPt,
      heightPt: doc.header.heightPt,
      coordMode: doc.header.coordMode,
      frameCount: doc.footer.frameCount,
      styles: doc.styles.length,
      rasters: doc.rasters.length,
      frameOpCounts,
    });
  }
  let crcRejected = false;
  try {
    const badDoc = new MdvaDocument(fs.readFileSync(process.argv[4]));
    await badDoc.decodeFrame(0);
  } catch (e) {
    crcRejected = /CRC-32 mismatch/.test(String(e));
  }
  if (!crcRejected) {
    console.error('JS decoder failed to reject corrupted CRC');
    process.exit(2);
  }
  console.log(JSON.stringify(summaries));
})().catch((err) => { console.error(err); process.exit(1); });
"#;

fn build_test_curves(angle_rad: f64) -> Vec<Curve3D> {
    let mut visible_ring = StrokeStyle::solid(ColorRgba::rgb(0.85, 0.2, 0.2), 1.4);
    visible_ring.dash_pt = vec![6.0, 3.0];
    let mut hidden_ring = StrokeStyle::solid(ColorRgba::new(0.85, 0.2, 0.2, 0.55), 0.9);
    hidden_ring.dash_pt = vec![4.0, 2.5];

    vec![
        Curve3D {
            points: (0..=32)
                .map(|i| {
                    let t = i as f64 / 32.0 * std::f64::consts::TAU;
                    P::new(1.15 * t.cos(), 1.15 * t.sin(), 0.20 * (t + angle_rad).sin())
                })
                .collect(),
            visible_stroke: visible_ring,
            hidden_stroke: Some(hidden_ring),
            engineering_lines: false,
            vertex_colors: None,
            markers: vec![],
        },
        Curve3D {
            points: vec![P::new(-1.5, -0.3, -0.2), P::new(0.0, 0.0, -0.2), P::new(1.5, 0.3, -0.2)],
            visible_stroke: StrokeStyle::dashed(ColorRgba::rgb(0.15, 0.25, 0.85), 1.2, 5.0, 3.0),
            hidden_stroke: Some(StrokeStyle::dashed(ColorRgba::rgb(0.75, 0.15, 0.45), 1.0, 4.0, 2.5)),
            engineering_lines: false,
            vertex_colors: None,
            markers: vec![],
        },
    ]
}

fn build_test_overlays() -> Vec<Overlay2DLayer> {
    let mut dashed = StrokeStyle::solid(ColorRgba::rgb(0.92, 0.52, 0.12), 1.2);
    dashed.dash_pt = vec![5.0, 3.0];
    dashed.line_cap = LineCap::Round;
    dashed.line_join = LineJoin::Bevel;
    let hairline = StrokeStyle::solid(ColorRgba::rgb(0.15, 0.18, 0.24), 0.0);

    let overlay_clipped = Overlay2DLayer {
        clip_cmds: Some(vec![
            PathCmd::MoveTo { x: 10.0, y: 10.0 },
            PathCmd::LineTo { x: 190.0, y: 10.0 },
            PathCmd::LineTo { x: 190.0, y: 190.0 },
            PathCmd::LineTo { x: 10.0, y: 190.0 },
            PathCmd::Close,
        ]),
        items: vec![
            Path2DItem {
                cmds: vec![
                    PathCmd::MoveTo { x: 20.0, y: 30.0 },
                    PathCmd::CubicTo { x1: 60.0, y1: 12.0, x2: 140.0, y2: 48.0, x: 180.0, y: 30.0 },
                ],
                fill: None,
                stroke: Some(dashed),
            },
            Path2DItem {
                cmds: vec![PathCmd::MoveTo { x: 20.0, y: 175.0 }, PathCmd::LineTo { x: 180.0, y: 175.0 }],
                fill: None,
                stroke: Some(hairline),
            },
            Path2DItem {
                cmds: vec![
                    PathCmd::MoveTo { x: 22.0, y: 18.0 },
                    PathCmd::LineTo { x: 42.0, y: 18.0 },
                    PathCmd::LineTo { x: 32.0, y: 34.0 },
                    PathCmd::Close,
                ],
                fill: Some(ColorRgba::new(0.95, 0.25, 0.35, 0.85)),
                stroke: None,
            },
        ],
        stamped_assets: vec![StampedAsset2D {
            rect: [145.0, 145.0, 32.0, 22.0],
            content: StampContent::Vector(vec![VectorShape2D {
                exterior: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
                holes: vec![],
                fill: Some(ColorRgba::rgb(0.15, 0.45, 0.90)),
                stroke: None,
            }]),
        }],
    };

    // Empty clip layer MUST be skipped completely by lowering.
    let overlay_empty_clip = Overlay2DLayer {
        clip_cmds: Some(vec![]),
        items: vec![Path2DItem {
            cmds: vec![PathCmd::MoveTo { x: 0.0, y: 0.0 }, PathCmd::LineTo { x: 99.0, y: 99.0 }],
            fill: Some(ColorRgba::rgb(1.0, 0.0, 1.0)),
            stroke: Some(StrokeStyle::solid(ColorRgba::rgb(1.0, 0.0, 1.0), 3.0)),
        }],
        stamped_assets: vec![],
    };

    vec![overlay_clipped, overlay_empty_clip]
}

fn build_rotating_scene(angle_rad: f64, transparency: TransparencyMode, with_overlays: bool) -> RenderedScene2D {
    let mesh = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1.0, u_segs: 16, v_segs: 10 });
    let mut material = MaterialSpec {
        base_color: ColorRgba::new(0.22, 0.56, 0.88, 0.65),
        back_color: Some(ColorRgba::new(0.88, 0.42, 0.25, 0.65)),
        specular: 0.25,
        shininess: 28.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: if transparency == TransparencyMode::PerSheetGroup {
            Some(MeshEdge::TriangleEdges(StrokeStyle::solid(ColorRgba::new(0.1, 0.15, 0.22, 0.4), 0.45)))
        } else {
            None
        },
        transparency,
        shading: ShadingMode::Faceted,
    };
    if transparency == TransparencyMode::WholeObjectGroup {
        material.base_color = ColorRgba::new(0.18, 0.68, 0.54, 0.60);
    }

    let sil_stroke = StrokeStyle::solid(ColorRgba::rgb(0.08, 0.12, 0.18), 1.25);
    let mut hid_stroke = StrokeStyle::solid(ColorRgba::new(0.25, 0.30, 0.38, 0.7), 0.75);
    hid_stroke.dash_pt = vec![4.0, 2.5];

    let cam_pos = P::new(4.8 * angle_rad.cos(), 4.8 * angle_rad.sin(), 2.2);
    let scene = Scene3D {
        meshes: vec![
            SceneMesh {
                mesh: TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 0.45, u_segs: 12, v_segs: 8 }),
                material: MaterialSpec {
                    base_color: ColorRgba::rgb(0.88, 0.35, 0.22),
                    back_color: None,
                    specular: 0.3,
                    shininess: 32.0,
                    crease_angle_deg: 32.0,
                    cel_bands: None,
                    mesh_edge: None,
                    transparency: TransparencyMode::PerFacet,
                    shading: ShadingMode::Faceted,
                },
                silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::rgb(0.25, 0.08, 0.05), 0.9)),
                hidden_silhouette_stroke: None,
            },
            SceneMesh {
                mesh,
                material,
                silhouette_stroke: Some(sil_stroke),
                hidden_silhouette_stroke: Some(hid_stroke),
            },
        ],
        curves: build_test_curves(angle_rad),
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: if with_overlays { build_test_overlays() } else { vec![] },
        lighting: LightingSpec::default(),
        camera: CameraSpec::orthographic(cam_pos, P::ZERO, 2.6),
        tuning: TuningSpec::default(),
    };

    let mut rendered = scene.render_2d((200.0, 200.0)).expect("render_2d");
    rendered.background = Some(ColorRgba::rgb(0.98, 0.99, 1.0));
    rendered
}

fn encode_multipanel_anim(coord_mode: CoordMode, frames: u32) -> (Vec<u8>, mathdraw_export::AnimReport) {
    let spec = MdvaSpec {
        expected_frames: frames,
        fps_num: 30,
        fps_den: 1,
        coord_mode,
        coord_scale: 128.0,
        playback_mode: PlaybackMode::Loop,
        export_policy: ExportPolicy::VectorOnly,
        compress_frames: true,
        page_background: ColorRgba::rgb(0.95, 0.96, 0.98),
    };
    let mut writer = MdvaWriter::new(Cursor::new(Vec::new()), spec).expect("writer::new");
    for f in 0..frames {
        let angle = (f as f64 / frames as f64) * std::f64::consts::TAU;
        let left = build_rotating_scene(angle, TransparencyMode::WholeObjectGroup, true);
        let right = build_rotating_scene(angle + 0.6, TransparencyMode::PerSheetGroup, false);
        let panels = [
            ViewportPanel { offset_x_pt: 16.0, offset_y_pt: 16.0, scene: &left },
            ViewportPanel { offset_x_pt: 232.0, offset_y_pt: 16.0, scene: &right },
        ];
        let page = ResolvedPage {
            width_pt: 448.0,
            height_pt: 232.0,
            background: ColorRgba::rgb(0.95, 0.96, 0.98),
            panels: &panels,
        };
        writer.push_frame(f, &page).expect("push_frame");
    }
    let (cursor, report) = writer.finish().expect("finish");
    (cursor.into_inner(), report)
}

fn max_path_diff(a: &[DisplayPathCmd], b: &[DisplayPathCmd]) -> f64 {
    assert_eq!(a.len(), b.len(), "path command count mismatch");
    let mut max_err = 0.0f64;
    for (ca, cb) in a.iter().zip(b.iter()) {
        match (*ca, *cb) {
            (DisplayPathCmd::MoveTo(x1, y1), DisplayPathCmd::MoveTo(x2, y2))
            | (DisplayPathCmd::LineTo(x1, y1), DisplayPathCmd::LineTo(x2, y2)) => {
                max_err = max_err.max((x1 - x2).abs()).max((y1 - y2).abs());
            }
            (
                DisplayPathCmd::CubicTo(ax1, ay1, ax2, ay2, ax, ay),
                DisplayPathCmd::CubicTo(bx1, by1, bx2, by2, bx, by),
            ) => {
                for (u, v) in [(ax1, bx1), (ay1, by1), (ax2, bx2), (ay2, by2), (ax, bx), (ay, by)] {
                    max_err = max_err.max((u - v).abs());
                }
            }
            (DisplayPathCmd::Close, DisplayPathCmd::Close) => {}
            _ => panic!("path command variant mismatch: {ca:?} vs {cb:?}"),
        }
    }
    max_err
}

#[derive(Default)]
struct PrecisionStats {
    saw_group: bool,
    saw_cubic: bool,
    saw_dashed_phase: bool,
    max_err: f64,
}

fn compare_tri_batch(v1: &[[f64; 2]], i1: &[[u16; 3]], v2: &[[f64; 2]], i2: &[[u16; 3]]) -> f64 {
    assert_eq!(i1.len(), i2.len());
    let mut err = 0.0f64;
    for (t1, t2) in i1.iter().zip(i2.iter()) {
        for k in 0..3 {
            let p1 = v1[t1[k] as usize];
            let p2 = v2[t2[k] as usize];
            err = err.max((p1[0] - p2[0]).abs()).max((p1[1] - p2[1]).abs());
        }
    }
    err
}

fn compare_polylines(l1: &[Vec<[f64; 2]>], l2: &[Vec<[f64; 2]>]) -> f64 {
    assert_eq!(l1.len(), l2.len());
    let mut err = 0.0f64;
    for (la, lb) in l1.iter().zip(l2.iter()) {
        assert_eq!(la.len(), lb.len());
        for (pa, pb) in la.iter().zip(lb.iter()) {
            err = err.max((pa[0] - pb[0]).abs()).max((pa[1] - pb[1]).abs());
        }
    }
    err
}

fn compare_op_pair(idx: u32, oa: &DecodedOp, ob: &DecodedOp, stats: &mut PrecisionStats) {
    match (oa, ob) {
        (DecodedOp::PushClip { fill_rule: r1, path: p1 }, DecodedOp::PushClip { fill_rule: r2, path: p2 }) => {
            assert_eq!(r1, r2);
            stats.max_err = stats.max_err.max(max_path_diff(p1, p2));
        }
        (DecodedOp::PopClip, DecodedOp::PopClip) => {}
        (DecodedOp::PushGroup { opacity: a1 }, DecodedOp::PushGroup { opacity: a2 }) => {
            assert_eq!(a1, a2);
            stats.saw_group = true;
        }
        (DecodedOp::PopGroup, DecodedOp::PopGroup) => {}
        (
            DecodedOp::TriBatchFlat { verts: v1, indices: i1, colors: c1 },
            DecodedOp::TriBatchFlat { verts: v2, indices: i2, colors: c2 },
        ) => {
            assert_eq!(c1, c2);
            stats.max_err = stats.max_err.max(compare_tri_batch(v1, i1, v2, i2));
        }
        (
            DecodedOp::PathFill { fill_rule: r1, rgba: c1, path: p1 },
            DecodedOp::PathFill { fill_rule: r2, rgba: c2, path: p2 },
        ) => {
            assert_eq!(r1, r2);
            assert_eq!(c1, c2);
            assert_ne!(*c1, [255, 0, 255, 255], "empty-clip overlay must be skipped");
            stats.max_err = stats.max_err.max(max_path_diff(p1, p2));
        }
        (
            DecodedOp::PathStroke { style_id: s1, dash_offset_pt: d1, path: p1 },
            DecodedOp::PathStroke { style_id: s2, dash_offset_pt: d2, path: p2 },
        ) => {
            assert_eq!(s1, s2);
            assert_eq!(d1.to_bits(), d2.to_bits());
            stats.saw_dashed_phase |= *d1 != 0.0;
            stats.saw_cubic |= p1.iter().any(|c| matches!(c, DisplayPathCmd::CubicTo(..)));
            stats.max_err = stats.max_err.max(max_path_diff(p1, p2));
        }
        (
            DecodedOp::PolylineBatch { style_id: s1, dash_offset_pt: d1, lines: l1 },
            DecodedOp::PolylineBatch { style_id: s2, dash_offset_pt: d2, lines: l2 },
        ) => {
            assert_eq!(s1, s2);
            assert_eq!(d1.to_bits(), d2.to_bits());
            stats.saw_dashed_phase |= *d1 != 0.0;
            stats.max_err = stats.max_err.max(compare_polylines(l1, l2));
        }
        _ => panic!("op mismatch at frame {idx}: {oa:?} vs {ob:?}"),
    }
}

#[test]
fn phase_a_multipanel_lowering_and_precision() {
    let frames = 8u32;
    let (buf_f32, rep_f32) = encode_multipanel_anim(CoordMode::F32Planar, frames);
    let (buf_i32, rep_i32) = encode_multipanel_anim(CoordMode::I32PlanarDelta, frames);

    assert_eq!(rep_f32.frame_count, frames);
    assert_eq!(rep_i32.frame_count, frames);
    assert!(
        buf_i32.len() < buf_f32.len(),
        "I32PlanarDelta ({} B) should be smaller than F32Planar ({} B)",
        buf_i32.len(),
        buf_f32.len()
    );

    let rf = MdvaReader::open(&buf_f32, MdvaLimits::default()).expect("open f32");
    let ri = MdvaReader::open(&buf_i32, MdvaLimits::default()).expect("open i32");

    // Verify hairline style was preserved in global STYL table
    assert!(
        ri.metadata().styles.iter().any(|s| (s.flags & 1) != 0 && s.width_pt == 0.0),
        "expected hairline style in STYL table"
    );

    let mut stats = PrecisionStats::default();
    for idx in 0..frames {
        let ff = rf.decode_frame(idx).expect("decode f32");
        let fi = ri.decode_frame(idx).expect("decode i32");
        assert_eq!(ff.ops.len(), fi.ops.len(), "op count mismatch at frame {idx}");
        for (oa, ob) in ff.ops.iter().zip(fi.ops.iter()) {
            compare_op_pair(idx, oa, ob, &mut stats);
        }
    }

    assert!(stats.saw_group, "expected WholeObjectGroup/PerSheetGroup PushGroup op");
    assert!(stats.saw_cubic, "expected CubicTo smooth silhouette / overlay path");
    assert!(stats.saw_dashed_phase, "expected non-zero dash_offset_pt");
    let bound = 1.0 / (2.0 * 128.0) + 1e-5;
    assert!(stats.max_err <= bound, "I32PlanarDelta max coord error {} exceeded bound {bound}", stats.max_err);
}

#[test]
fn phase_b_wire_contract_random_access_and_policies() {
    // 1. expected_frames == 0 rejected
    let bad_spec = MdvaSpec { expected_frames: 0, ..Default::default() };
    assert!(matches!(MdvaWriter::new(Cursor::new(Vec::new()), bad_spec), Err(MdvaError::InvalidSpec(_))));

    // 2. CanvasSizeMismatch & out-of-order frame index rejected
    let scene_a = RenderedScene2D::empty((100.0, 100.0));
    let scene_b = RenderedScene2D::empty((120.0, 100.0));
    let pa = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene_a }];
    let pb = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene_b }];
    let mut w =
        MdvaWriter::new(Cursor::new(Vec::new()), MdvaSpec { expected_frames: 2, ..Default::default() }).unwrap();
    let page_a =
        ResolvedPage { width_pt: 100.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &pa };
    let page_b =
        ResolvedPage { width_pt: 120.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &pb };
    assert!(matches!(w.push_frame(1, &page_a), Err(MdvaError::FrameIndexMismatch { expected: 0, actual: 1 })));
    w.push_frame(0, &page_a).unwrap();
    assert!(matches!(w.push_frame(1, &page_b), Err(MdvaError::CanvasSizeMismatch { frame_idx: 1, .. })));
    assert!(matches!(w.finish(), Err(MdvaError::FrameCountMismatch { expected: 2, actual: 1 })));

    // 3. VectorOnly rejects visible raster; PreserveAssets embeds PNG and records in AnimReport
    let mut raster_scene = RenderedScene2D::empty((100.0, 100.0));
    raster_scene.overlays_2d.push(Overlay2DLayer {
        clip_cmds: None,
        items: vec![],
        stamped_assets: vec![StampedAsset2D {
            rect: [10.0, 10.0, 40.0, 40.0],
            content: StampContent::Raster(Box::new(ProjectedRaster2D {
                width: 2,
                height: 2,
                rgb: vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0].into(),
                alpha: vec![255, 255, 255, 200].into(),
                bbox_min: glam::DVec2::new(10.0, 10.0),
                bbox_max: glam::DVec2::new(50.0, 50.0),
                clip_rings: vec![],
                interpolate: true,
            })),
        }],
    });
    let rp = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &raster_scene }];
    let rpage =
        ResolvedPage { width_pt: 100.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &rp };

    let mut w_vec = MdvaWriter::new(
        Cursor::new(Vec::new()),
        MdvaSpec { expected_frames: 1, export_policy: ExportPolicy::VectorOnly, ..Default::default() },
    )
    .unwrap();
    assert!(matches!(
        w_vec.push_frame(0, &rpage),
        Err(MdvaError::DisallowedRaster { frame_idx: 0, source: "overlay_raster" })
    ));

    let mut w_pres = MdvaWriter::new(
        Cursor::new(Vec::new()),
        MdvaSpec { expected_frames: 1, export_policy: ExportPolicy::PreserveAssets, ..Default::default() },
    )
    .unwrap();
    w_pres.push_frame(0, &rpage).unwrap();
    let (cur, rep) = w_pres.finish().unwrap();
    assert_eq!(rep.unique_rasters, 1);
    assert_eq!(rep.raster_sources.len(), 1);
    let reader = MdvaReader::open(cur.get_ref(), MdvaLimits::default()).unwrap();
    assert_eq!(reader.metadata().rasters.len(), 1);
    let f0 = reader.decode_frame(0).unwrap();
    assert!(f0.ops.iter().any(|op| matches!(op, DecodedOp::DrawRaster { asset_id: 0, .. })));

    // 4. O(1) random-access jump order
    let (buf, _) = encode_multipanel_anim(CoordMode::I32PlanarDelta, 8);
    let r = MdvaReader::open(&buf, MdvaLimits::default()).unwrap();
    for &idx in &[7u32, 0, 4, 2, 7, 1] {
        let f = r.decode_frame(idx).expect("random access decode");
        assert_eq!(f.frame_idx, idx);
    }
}

#[test]
fn phase_b_large_tri_batch_auto_split_in_group() {
    // Render a minimal WholeObjectGroup sphere, then replicate its ProjectedTri2D 22,500 times
    // at distinct coordinates (= 67,500 unique vertices > u16::MAX) to verify seamless chunk splitting
    // inside a single PushGroup..PopGroup pair.
    let mut rendered = build_rotating_scene(0.2, TransparencyMode::WholeObjectGroup, false);
    let group_idx = rendered
        .meshes
        .iter()
        .position(|m| m.material.transparency == TransparencyMode::WholeObjectGroup)
        .expect("WholeObjectGroup mesh");
    let template = rendered.meshes[group_idx].front_tris[0].clone();
    rendered.meshes[group_idx].back_tris.clear();
    rendered.meshes[group_idx].front_tris.clear();
    let tri_count = 22_500usize;
    rendered.meshes[group_idx].front_tris.reserve(tri_count);
    for i in 0..tri_count {
        let col = (i % 150) as f64;
        let row = (i / 150) as f64;
        let x = 5.0 + col * 1.25;
        let y = 5.0 + row * 1.25;
        let mut t = template.clone();
        t.p = [glam::DVec2::new(x, y), glam::DVec2::new(x + 0.9, y), glam::DVec2::new(x + 0.45, y + 0.9)];
        rendered.meshes[group_idx].front_tris.push(t);
    }

    let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &rendered }];
    let page =
        ResolvedPage { width_pt: 200.0, height_pt: 200.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &panels };
    let mut w =
        MdvaWriter::new(Cursor::new(Vec::new()), MdvaSpec { expected_frames: 1, ..Default::default() }).unwrap();
    w.push_frame(0, &page).unwrap();
    let (cur, _) = w.finish().unwrap();

    let r = MdvaReader::open(cur.get_ref(), MdvaLimits::default()).unwrap();
    let f0 = r.decode_frame(0).unwrap();

    let mut group_opens = 0usize;
    let mut group_closes = 0usize;
    let mut batches_in_group = 0usize;
    let mut total_tris_in_group = 0usize;
    let mut in_group = false;

    for op in &f0.ops {
        match op {
            DecodedOp::PushGroup { .. } => {
                group_opens += 1;
                in_group = true;
            }
            DecodedOp::PopGroup => {
                group_closes += 1;
                in_group = false;
            }
            DecodedOp::TriBatchFlat { indices, .. } if in_group => {
                batches_in_group += 1;
                total_tris_in_group += indices.len();
            }
            _ => {}
        }
    }
    assert_eq!(group_opens, 1, "must keep a single PushGroup");
    assert_eq!(group_closes, 1, "must keep a single PopGroup");
    assert_eq!(batches_in_group, 2, "67,500 unique verts must split into 2 TriBatchFlat ops");
    assert_eq!(total_tris_in_group, tri_count);
}

#[test]
fn phase_b_atomic_file_writer_publish_and_abort() {
    let dir = std::env::temp_dir().join(format!("mathdraw_mdva_atomic_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let target = dir.join("atomic_test.mdva");
    let sentinel = b"OLD_GOOD_MDVA_SENTINEL";
    fs::write(&target, sentinel).unwrap();

    let scene = RenderedScene2D::empty((100.0, 100.0));
    let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene }];
    let page =
        ResolvedPage { width_pt: 100.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &panels };

    // 1. Explicit abort() preserves existing target and leaves no .tmp
    {
        let mut fw = MdvaFileWriter::create(&target, MdvaSpec { expected_frames: 2, ..Default::default() }).unwrap();
        fw.push_frame(0, &page).unwrap();
        fw.abort();
    }
    assert_eq!(fs::read(&target).unwrap(), sentinel);

    // 2. Drop without finish() preserves existing target and leaves no .tmp
    {
        let mut fw = MdvaFileWriter::create(&target, MdvaSpec { expected_frames: 2, ..Default::default() }).unwrap();
        fw.push_frame(0, &page).unwrap();
    }
    assert_eq!(fs::read(&target).unwrap(), sentinel);

    // 3. Successful finish() atomically publishes valid MDVA
    {
        let mut fw = MdvaFileWriter::create(&target, MdvaSpec { expected_frames: 1, ..Default::default() }).unwrap();
        fw.push_frame(0, &page).unwrap();
        let report = fw.finish().unwrap();
        assert_eq!(report.frame_count, 1);
    }
    let published = fs::read(&target).unwrap();
    let reader = MdvaReader::open(&published, MdvaLimits::default()).unwrap();
    assert_eq!(reader.metadata().footer.frame_count, 1);

    let leftover_tmps: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".mdva.tmp"))
        .collect();
    assert!(leftover_tmps.is_empty(), "leftover temp files found: {leftover_tmps:?}");
    let _ = fs::remove_file(&target);
    let _ = fs::remove_dir(&dir);
}

fn build_uncompressed_sample() -> Vec<u8> {
    let scene = RenderedScene2D::empty((100.0, 100.0));
    let panels = [ViewportPanel { offset_x_pt: 0.0, offset_y_pt: 0.0, scene: &scene }];
    let page =
        ResolvedPage { width_pt: 100.0, height_pt: 100.0, background: ColorRgba::rgb(1.0, 1.0, 1.0), panels: &panels };
    let mut w = MdvaWriter::new(
        Cursor::new(Vec::new()),
        MdvaSpec { expected_frames: 1, compress_frames: false, ..Default::default() },
    )
    .unwrap();
    w.push_frame(0, &page).unwrap();
    let (cur, _) = w.finish().unwrap();
    cur.into_inner()
}

fn inject_global_chunk(good: &[u8], flags: u8) -> Vec<u8> {
    let reader = MdvaReader::open(good, MdvaLimits::default()).unwrap();
    let tables_off = reader.metadata().footer.tables_offset as usize;
    let index_off = reader.metadata().footer.index_offset as usize;
    let mut extra = Vec::new();
    extra.extend_from_slice(b"FOOB");
    extra.extend_from_slice(&[flags, 0, 0, 0]);
    extra.extend_from_slice(&3u64.to_le_bytes());
    extra.extend_from_slice(&[1, 2, 3]);
    let mut out = Vec::new();
    out.extend_from_slice(&good[..index_off]);
    out.extend_from_slice(&extra);
    out.extend_from_slice(&good[index_off..good.len() - MDVA_FOOTER_BYTES]);
    let new_index_off = (index_off + extra.len()) as u64;
    out.extend_from_slice(&(tables_off as u64).to_le_bytes());
    out.extend_from_slice(&new_index_off.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(b"AVDM");
    out
}

fn build_raw_frame_mdva(good: &[u8], raw_payload: &[u8]) -> Vec<u8> {
    let mut out = good[..MDVA_HEADER_BYTES].to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&crc32_ieee(raw_payload).to_le_bytes());
    out.extend_from_slice(raw_payload);
    let tables_off = out.len() as u64;
    for tag in [b"STYL", b"RAST"] {
        out.extend_from_slice(tag);
        out.extend_from_slice(&[CHUNK_FLAG_REQUIRED, 0, 0, 0]);
        out.extend_from_slice(&4u64.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    let index_off = out.len() as u64;
    out.extend_from_slice(&(MDVA_HEADER_BYTES as u64).to_le_bytes());
    out.extend_from_slice(&(raw_payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw_payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&tables_off.to_le_bytes());
    out.extend_from_slice(&index_off.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(b"AVDM");
    out
}

fn assert_invalid_frame_payloads(good: &[u8]) {
    // Mismatched stack: PUSH_CLIP (empty path) + POP_GROUP
    let mut mismatch = Vec::new();
    mismatch.extend_from_slice(&2u32.to_le_bytes());
    mismatch.push(OP_PUSH_CLIP);
    mismatch.push(0); // NonZero
    mismatch.extend_from_slice(&0u32.to_le_bytes()); // cmd_cnt=0
    mismatch.extend_from_slice(&0u32.to_le_bytes()); // pt_cnt=0
    mismatch.push(OP_POP_GROUP);
    let mismatch_buf = build_raw_frame_mdva(good, &mismatch);
    let r = MdvaReader::open(&mismatch_buf, MdvaLimits::default()).unwrap();
    assert!(matches!(r.decode_frame(0), Err(MdvaError::InvalidFormat(_))));

    // Unclosed stack: PUSH_GROUP without POP_GROUP
    let mut unclosed = Vec::new();
    unclosed.extend_from_slice(&1u32.to_le_bytes());
    unclosed.push(OP_PUSH_GROUP);
    unclosed.push(128);
    let unclosed_buf = build_raw_frame_mdva(good, &unclosed);
    let r = MdvaReader::open(&unclosed_buf, MdvaLimits::default()).unwrap();
    assert!(matches!(r.decode_frame(0), Err(MdvaError::InvalidFormat(_))));

    // Unknown opcode 0xFE
    let mut bad_op = Vec::new();
    bad_op.extend_from_slice(&1u32.to_le_bytes());
    bad_op.push(0xFE);
    let bad_op_buf = build_raw_frame_mdva(good, &bad_op);
    let r = MdvaReader::open(&bad_op_buf, MdvaLimits::default()).unwrap();
    assert!(matches!(r.decode_frame(0), Err(MdvaError::InvalidFormat(_))));
}

#[test]
fn phase_b_malformed_inputs_and_budgets_rejected() {
    let good = build_uncompressed_sample();

    // 1. Bad header magic
    let mut bad = good.clone();
    bad[0] = b'X';
    assert!(matches!(MdvaReader::open(&bad, MdvaLimits::default()), Err(MdvaError::InvalidFormat(_))));

    // 2. Bad footer magic
    let mut bad = good.clone();
    *bad.last_mut().unwrap() = b'Z';
    assert!(matches!(MdvaReader::open(&bad, MdvaLimits::default()), Err(MdvaError::InvalidFormat(_))));

    // 3. Unsupported req_caps
    let mut bad = good.clone();
    bad[8..12].copy_from_slice(&0x8000_0000u32.to_le_bytes());
    assert!(matches!(
        MdvaReader::open(&bad, MdvaLimits::default()),
        Err(MdvaError::UnsupportedCapability(0x8000_0000))
    ));

    // 4. CRC mismatch
    let mut bad = good.clone();
    bad[MDVA_HEADER_BYTES + 4] ^= 0xFF; // flip crc32_raw
    let r = MdvaReader::open(&bad, MdvaLimits::default()).unwrap();
    assert!(matches!(r.decode_frame(0), Err(MdvaError::CrcMismatch { frame_idx: 0, .. })));

    // 5. BudgetExceeded on max_frame_raw_bytes
    let tight_limits = MdvaLimits { max_frame_raw_bytes: 2, ..Default::default() };
    assert!(matches!(MdvaReader::open(&good, tight_limits), Err(MdvaError::BudgetExceeded(_))));

    // 6. Unknown REQUIRED global chunk rejected; unknown OPTIONAL global chunk skipped
    assert!(matches!(
        MdvaReader::open(&inject_global_chunk(&good, CHUNK_FLAG_REQUIRED), MdvaLimits::default()),
        Err(MdvaError::InvalidFormat(_))
    ));
    assert!(MdvaReader::open(&inject_global_chunk(&good, 0), MdvaLimits::default()).is_ok());

    // 7. Mismatched/unclosed stack & unknown opcodes rejected
    assert_invalid_frame_payloads(&good);
}

#[test]
fn phase_b_cross_language_js_decoder_and_html_wrapper() {
    let (buf_f32, _) = encode_multipanel_anim(CoordMode::F32Planar, 4);
    let (buf_i32, _) = encode_multipanel_anim(CoordMode::I32PlanarDelta, 4);

    // 1. Verify chunked 3-byte-aligned Base64 HTML wrapper round-trips exact MDVA bytes
    let mut html_bytes = Vec::new();
    write_self_contained_html_from_reader(Cursor::new(&buf_i32), &mut html_bytes, "MDVA Test <Demo>").unwrap();
    let html = String::from_utf8(html_bytes).unwrap();
    assert!(html.contains("MDVA Test &lt;Demo&gt;"));
    let start_marker = r#"<script id="mdva-data" type="application/x-mdva-base64">"#;
    let s = html.find(start_marker).expect("mdva-data start") + start_marker.len();
    let e = html[s..].find("</script>").expect("mdva-data end") + s;
    let decoded_b64 = STANDARD.decode(&html[s..e]).expect("valid base64");
    assert_eq!(decoded_b64, buf_i32, "HTML embedded Base64 must match MDVA bytes identically");

    // 2. Cross-language verification using Node.js directly loading src/html_anim/player.js
    let dir = std::env::temp_dir().join(format!("mathdraw_mdva_js_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let p_f32 = dir.join("golden_f32.mdva");
    let p_i32 = dir.join("golden_i32.mdva");
    let p_bad = dir.join("corrupted_crc.mdva");
    fs::write(&p_f32, &buf_f32).unwrap();
    fs::write(&p_i32, &buf_i32).unwrap();
    let mut bad_crc = buf_i32.clone();
    bad_crc[MDVA_HEADER_BYTES + 4] ^= 0x55;
    fs::write(&p_bad, &bad_crc).unwrap();

    let player_js = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/html_anim/player.js");
    let output = Command::new("node")
        .arg("-e")
        .arg(NODE_DECODER_CONTRACT_SCRIPT)
        .arg(&player_js)
        .arg(&p_f32)
        .arg(&p_i32)
        .arg(&p_bad)
        .output()
        .expect("failed to execute node");
    assert!(
        output.status.success(),
        "node JS contract test failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json output");
    let r_f32 = MdvaReader::open(&buf_f32, MdvaLimits::default()).unwrap();
    let r_i32 = MdvaReader::open(&buf_i32, MdvaLimits::default()).unwrap();
    for (slot, reader) in [(0usize, &r_f32), (1usize, &r_i32)] {
        let js = &parsed[slot];
        assert_eq!(js["frameCount"].as_u64().unwrap() as u32, reader.metadata().footer.frame_count);
        assert_eq!(js["styles"].as_u64().unwrap() as usize, reader.metadata().styles.len());
        assert_eq!(js["rasters"].as_u64().unwrap() as usize, reader.metadata().rasters.len());
        let counts = js["frameOpCounts"].as_array().unwrap();
        for (i, c) in counts.iter().enumerate() {
            let rf = reader.decode_frame(i as u32).unwrap();
            assert_eq!(c.as_u64().unwrap() as usize, rf.ops.len(), "JS vs Rust op count mismatch at frame {i}");
        }
    }

    let _ = fs::remove_file(&p_f32);
    let _ = fs::remove_file(&p_i32);
    let _ = fs::remove_file(&p_bad);
    let _ = fs::remove_dir(&dir);
}

fn square_scene() -> RenderedScene2D {
    use glam::DVec2 as V;
    let mut scene = RenderedScene2D::empty((16., 16.));
    scene.tuning.panel_border_width_pt = 0.;
    let mut mesh = build_rotating_scene(0., TransparencyMode::PerFacet, false)
        .meshes
        .into_iter()
        .find(|m| !m.front_tris.is_empty())
        .unwrap();
    mesh.front_clip_contours.clear();
    mesh.back_tris.clear();
    mesh.silhouette_stroke = None;
    mesh.hidden_silhouette_stroke = None;
    mesh.material.base_color.a = 1.;
    mesh.material.shading = ShadingMode::Gouraud;
    let mut first = mesh.front_tris[0].clone();
    let red = ColorRgba::rgb(1., 0., 0.);
    let green = ColorRgba::rgb(0., 1., 0.);
    let blue = ColorRgba::rgb(0., 0., 1.);
    first.p = [V::new(0., 16.), V::new(16., 16.), V::ZERO];
    first.vertex_colors = [red, green, blue];
    let mut second = first.clone();
    second.p = [V::ZERO, V::new(16., 16.), V::new(16., 0.)];
    // The blue corner is shared. The green and red corners coincide but must not merge.
    second.vertex_colors = [blue, red, green];
    mesh.front_tris = vec![first, second];
    scene.meshes.push(mesh);
    scene
}

fn shaded_square(mode: CoordMode) -> Vec<u8> {
    let scene = square_scene();
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &scene }];
    let page = ResolvedPage { width_pt: 16., height_pt: 16., background: ColorRgba::rgb(1., 1., 1.), panels: &panels };
    let mut writer = MdvaWriter::new(Cursor::new(vec![]), MdvaSpec { coord_mode: mode, ..Default::default() }).unwrap();
    writer.push_frame(0, &page).unwrap();
    writer.finish().unwrap().0.into_inner()
}

#[test]
fn gouraud_corner_colours_roundtrip_and_shared_edges_cover_once() {
    use mathdraw_export::mdva::types::CAP_GOURAUD;
    use std::io::Write;
    for mode in [CoordMode::I32PlanarDelta, CoordMode::F32Planar] {
        let mut buf = shaded_square(mode);
        let reader = MdvaReader::open(&buf, MdvaLimits::default()).unwrap();
        assert_eq!(reader.metadata().header.req_caps, CAP_GOURAUD);
        let frame = reader.decode_frame(0).unwrap();
        let (verts, indices, colors) = frame
            .ops
            .iter()
            .find_map(|op| match op {
                DecodedOp::TriBatchGouraud { verts, indices, colors } => Some((verts, indices, colors)),
                _ => None,
            })
            .expect("Gouraud triangle batch");
        assert_eq!(verts.len(), 5);
        assert_eq!(indices, &[[0, 1, 2], [2, 3, 4]]);
        assert_eq!(colors, &[[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 0, 0, 255], [0, 255, 0, 255]]);
        let mut node =
            Command::new("node").arg("tests/mdva_pixels.js").stdin(std::process::Stdio::piped()).spawn().unwrap();
        node.stdin.take().unwrap().write_all(&buf).unwrap();
        assert!(node.wait().unwrap().success());
        buf[8..12].fill(0);
        let reader = MdvaReader::open(&buf, MdvaLimits::default()).unwrap();
        assert!(matches!(reader.decode_frame(0), Err(MdvaError::InvalidFormat(_))));
    }
}

fn animated_grid(mode: CoordMode, compress_frames: bool) -> Vec<u8> {
    use mathdraw_core::scene::ProjectedEdge2D;

    let mut scene = square_scene();
    let mesh = &mut scene.meshes[0];
    mesh.material.mesh_edge = Some(MeshEdge::ParameterGrid(StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.)));
    let [a, b, c] = mesh.front_tris[0].p;
    mesh.front_mesh_edges =
        [(a, b), (b, c), (c, a)].map(|(a, b)| ProjectedEdge2D { source_face: 0, a, b, depth: 0. }).to_vec();
    let spec = MdvaSpec { coord_mode: mode, compress_frames, expected_frames: 17, ..Default::default() };
    let mut writer = MdvaWriter::new(Cursor::new(vec![]), spec).unwrap();
    for i in 0..17 {
        let mesh = &mut scene.meshes[0];
        // A clipped endpoint on frame 2 requires explicit coordinates for the whole batch.
        mesh.front_mesh_edges[0].a.x = if i == 2 { 0.5 } else { 0. };
        mesh.front_tris[0].vertex_colors[0].r = (255 - i) as f32 / 255.;
        let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &scene }];
        let page =
            ResolvedPage { width_pt: 16., height_pt: 16., background: ColorRgba::rgb(1., 1., 1.), panels: &panels };
        writer.push_frame(i, &page).unwrap();
    }
    writer.finish().unwrap().0.into_inner()
}

#[test]
fn delta_seek_and_indexed_edges_match_independent_frames() {
    use mathdraw_export::mdva::types::{CAP_FRAME_DELTA, CAP_INDEXED_LINES, FRAME_DELTA_BIT};
    use std::io::Write;
    for mode in [CoordMode::F32Planar, CoordMode::I32PlanarDelta] {
        let bytes = animated_grid(mode, true);
        let plain = animated_grid(mode, false);
        let reader = MdvaReader::open(&bytes, MdvaLimits::default()).unwrap();
        let reference = MdvaReader::open(&plain, MdvaLimits::default()).unwrap();
        assert_eq!(
            reader.metadata().header.req_caps & (CAP_FRAME_DELTA | CAP_INDEXED_LINES),
            CAP_FRAME_DELTA | CAP_INDEXED_LINES
        );
        assert_eq!(reference.metadata().header.req_caps & CAP_FRAME_DELTA, 0);
        for i in [16, 2, 0, 1, 15, 14] {
            let frame = reader.decode_frame(i).unwrap();
            assert_eq!(frame, reference.decode_frame(i).unwrap());
            let offset = reader.metadata().index[i as usize].block_offset as usize;
            let id = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            assert_eq!(id & FRAME_DELTA_BIT != 0, !matches!(i, 0 | 2 | 15));
            let lines = frame
                .ops
                .iter()
                .find_map(|op| match op {
                    DecodedOp::PolylineBatch { lines, .. } => Some(lines),
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                lines,
                &[
                    vec![[if i == 2 { 0.5 } else { 0. }, 0.], [16., 0.]],
                    vec![[16., 0.], [0., 16.]],
                    vec![[0., 16.], [0., 0.]]
                ]
            );
        }
        let mut node =
            Command::new("node").arg("tests/mdva_compact.js").stdin(std::process::Stdio::piped()).spawn().unwrap();
        node.stdin.take().unwrap().write_all(&bytes).unwrap();
        assert!(node.wait().unwrap().success());
    }
}

#[test]
fn reject_bad_references_and_missing_capabilities() {
    use mathdraw_export::mdva::types::{CAP_FRAME_DELTA, CAP_INDEXED_LINES, FRAME_DELTA_BIT};
    let bytes = animated_grid(CoordMode::I32PlanarDelta, true);
    let decode = |data: &[u8], i| MdvaReader::open(data, MdvaLimits::default()).unwrap().decode_frame(i);
    for bit in [CAP_FRAME_DELTA, CAP_INDEXED_LINES] {
        let mut bad = bytes.clone();
        bad[8] &= !(bit as u8);
        assert!(decode(&bad, 1).is_err());
    }
    let mut corrupt = bytes.clone();
    corrupt[MDVA_HEADER_BYTES + 4] ^= 1;
    assert!(matches!(decode(&corrupt, 1), Err(MdvaError::CrcMismatch { frame_idx: 0, .. })));
    assert!(decode(&corrupt, 16).is_ok());
    corrupt[MDVA_HEADER_BYTES..MDVA_HEADER_BYTES + 4].copy_from_slice(&FRAME_DELTA_BIT.to_le_bytes());
    assert!(matches!(decode(&corrupt, 1), Err(MdvaError::InvalidFormat(_))));
    let mut raw = animated_grid(CoordMode::F32Planar, false);
    let reader = MdvaReader::open(&raw, MdvaLimits::default()).unwrap();
    let first = &reader.metadata().index[0];
    let start = first.block_offset as usize + 8;
    let end = start + first.raw_len as usize;
    // Last line index high byte, followed by POP_CLIP.
    raw[end - 2] = 0x40;
    let crc = crc32_ieee(&raw[start..end]);
    raw[start - 4..start].copy_from_slice(&crc.to_le_bytes());
    assert!(matches!(decode(&raw, 0), Err(MdvaError::InvalidFormat(_))));
}

fn node_check(bytes: &[u8], mode: &str) {
    use std::io::Write;
    let mut node =
        Command::new("node").args(["tests/mdva_compact.js", mode]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    node.stdin.take().unwrap().write_all(bytes).unwrap();
    assert!(node.wait().unwrap().success());
}

fn mixed_fixture(mode: CoordMode, compress_frames: bool, expected_frames: u32) -> Vec<u8> {
    use mathdraw_core::scene::ProjectedEdge2D;
    let mut scene = square_scene();
    let mesh = &mut scene.meshes[0];
    let mut tri = mesh.front_tris[0].clone();
    tri.p[0].x = 0.0003;
    let [a, b, c] = tri.p;
    mesh.material.mesh_edge = Some(MeshEdge::ParameterGrid(StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.)));
    mesh.front_mesh_edges =
        [(a, b), (b, c), (c, a)].map(|(a, b)| ProjectedEdge2D { source_face: 0, a, b, depth: 0. }).to_vec();
    for k in 0..1024 {
        tri.vertex_colors = [ColorRgba::rgb((k % 251) as f32 / 255., (k / 251) as f32 / 255., 0.5); 3];
        mesh.front_tris.push(tri.clone());
    }
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene: &scene }];
    let page = ResolvedPage { width_pt: 16., height_pt: 16., background: ColorRgba::rgb(1., 1., 1.), panels: &panels };
    let spec = MdvaSpec { coord_mode: mode, compress_frames, expected_frames, ..Default::default() };
    let mut writer = MdvaWriter::new(Cursor::new(vec![]), spec).unwrap();
    for i in 0..expected_frames {
        writer.push_frame(i, &page).unwrap();
    }
    writer.finish().unwrap().0.into_inner()
}

#[test]
fn mixed_preserves_vertex_numbering_and_following_grid() {
    use mathdraw_export::mdva::types::{CAP_INDEXED_LINES, CAP_MIXED};
    for mode in [CoordMode::F32Planar, CoordMode::I32PlanarDelta] {
        let original = mixed_fixture(mode, true, 2);
        let reader = MdvaReader::open(&original, MdvaLimits::default()).unwrap();
        let expected = reader.decode_frame(0).unwrap();
        for compress in [false, true] {
            let bytes = mixed_fixture(mode, compress, 1);
            let compact = MdvaReader::open(&bytes, MdvaLimits::default()).unwrap();
            assert_eq!(
                compact.metadata().header.req_caps & (CAP_INDEXED_LINES | CAP_MIXED),
                CAP_INDEXED_LINES | CAP_MIXED
            );
            assert!(expected == compact.decode_frame(0).unwrap());
            if compress {
                assert!(compact.metadata().index[0].comp_len < reader.metadata().index[0].comp_len);
            }
            node_check(&bytes, "mixed");
        }
    }
}

#[test]
fn mixed_alpha_and_corruption() {
    use mathdraw_export::mdva::types::{CAP_GOURAUD, CAP_MIXED, OP_TRI_BATCH_MIXED};
    let mut header = build_uncompressed_sample();
    header[8..12].copy_from_slice(&(CAP_GOURAUD | CAP_MIXED).to_le_bytes());
    let mut raw = vec![1, 0, 0, 0, OP_TRI_BATCH_MIXED, 1, 0, 1, 0, 0, 0];
    raw.extend([0; 14]);
    raw.extend([1, 8, 8, 8, 16, 16, 16, 32, 32, 32, 0, 128, 255]);
    let decode = |data: &[u8]| MdvaReader::open(data, MdvaLimits::default()).unwrap().decode_frame(0);
    let good = build_raw_frame_mdva(&header, &raw);
    let decoded = decode(&good).unwrap();
    let DecodedOp::TriBatchGouraud { colors, .. } = &decoded.ops[0] else { panic!() };
    assert_eq!(colors, &[[8, 16, 32, 0], [8, 16, 32, 128], [8, 16, 32, 255]]);
    node_check(&good, "alpha");
    let reject = |data: Vec<u8>| {
        assert!(decode(&data).is_err());
        node_check(&data, "invalid");
    };
    for end in [25, 26, 37] {
        reject(build_raw_frame_mdva(&header, &raw[..end]));
    }
    for (offset, value) in [(25, 3), (25, 0), (19, 2), (10, 255)] {
        let mut bad = raw.clone();
        bad[offset] = value;
        reject(build_raw_frame_mdva(&header, &bad));
    }
    for cap in [CAP_MIXED, CAP_GOURAUD] {
        let mut bad = good.clone();
        bad[8] &= !(cap as u8);
        reject(bad);
    }
    let mut overflow = raw[..7].to_vec();
    overflow.extend(65536u32.to_le_bytes());
    overflow.resize(11 + 8 + 6 * 65536 + 8192, 0);
    overflow.extend((0..65536).map(|n| n as u8));
    overflow.extend((0..65536).map(|n| (n >> 8) as u8));
    overflow.resize(overflow.len() + 2 * 65536, 255);
    reject(build_raw_frame_mdva(&header, &overflow));
}

fn grid_scene(bands: bool, mirror: bool) -> RenderedScene2D {
    use glam::DVec2 as V;
    use mathdraw_core::scene::ProjectedEdge2D;
    let mut scene = square_scene();
    let mesh = &mut scene.meshes[0];
    let mut tri = mesh.front_tris[0].clone();
    mesh.front_tris.truncate(usize::from(bands));
    mesh.material.cel_bands = bands.then_some(3);
    for x in 0..16 {
        for y in 0..16 {
            // One hole, one notch and a disconnected island.
            if ((3..6).contains(&x) && (4..7).contains(&y)) || (x < 3 && y > 11) || x == 11 {
                continue;
            }
            let pos = |i, j| V::new(if mirror { 16. - f64::from(x + i) } else { f64::from(x + i) }, f64::from(y + j));
            let [a, b, c, d] = [pos(0, 0), pos(1, 0), pos(1, 1), pos(0, 1)];
            tri.vertex_colors = [ColorRgba::rgb(if bands && x >= 8 { 0.75 } else { 0.25 }, 0.3, 0.7); 3];
            tri.p = [a, b, c];
            mesh.front_tris.push(tri.clone());
            tri.p = [a, c, d];
            mesh.front_tris.push(tri.clone());
        }
    }
    mesh.material.mesh_edge = Some(MeshEdge::ParameterGrid(StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.)));
    let [a, b, _] = mesh.front_tris.last().unwrap().p;
    mesh.front_mesh_edges = vec![ProjectedEdge2D { source_face: 0, a, b, depth: 0. }];
    scene
}

fn encode_scene(scene: &RenderedScene2D, mode: CoordMode, frames: u32, compress_frames: bool) -> Vec<u8> {
    let panels = [ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene }];
    let page = ResolvedPage { width_pt: 16., height_pt: 16., background: ColorRgba::rgb(1., 1., 1.), panels: &panels };
    let spec = MdvaSpec { coord_mode: mode, expected_frames: frames, compress_frames, ..Default::default() };
    let mut writer = MdvaWriter::new(Cursor::new(vec![]), spec).unwrap();
    for i in 0..frames {
        writer.push_frame(i, &page).unwrap();
    }
    writer.finish().unwrap().0.into_inner()
}

#[test]
fn solid_regions_and_existing_bands_match_shared_samples() {
    use mathdraw_export::mdva::types::{CAP_GOURAUD, CAP_REGION};
    for (bands, mirror) in [(false, false), (true, false), (false, true), (true, true)] {
        let scene = grid_scene(bands, mirror);
        let old = encode_scene(&scene, CoordMode::I32PlanarDelta, 2, true);
        let new = encode_scene(&scene, CoordMode::I32PlanarDelta, 1, true);
        if let Some(dir) = std::env::var_os("MDVA_REGION_FIXTURES") {
            let prefix = PathBuf::from(dir).join(format!("region-{bands}-{mirror}"));
            fs::write(prefix.with_extension("base.mdva"), &old).unwrap();
            fs::write(prefix.with_extension("new.mdva"), &new).unwrap();
        }
        let a = MdvaReader::open(&old, MdvaLimits::default()).unwrap();
        let b = MdvaReader::open(&new, MdvaLimits::default()).unwrap();
        assert_eq!(b.metadata().header.req_caps, CAP_REGION | if bands { CAP_GOURAUD } else { 0 });
        let (before, after) = (a.metadata().index[0].comp_len, b.metadata().index[0].comp_len);
        println!("bands={bands}, mirror={mirror}, compressed {before} -> {after}");
        assert!(after < before);
        let compact = b.decode_frame(0).unwrap();
        let expected = a.decode_frame(0).unwrap();
        let lines = |op: &&DecodedOp| matches!(op, DecodedOp::PolylineBatch { .. });
        assert_eq!(expected.ops.iter().find(lines), compact.ops.iter().find(lines));
        assert_eq!(
            compact.ops.iter().filter(|op| matches!(op, DecodedOp::SolidRegion { .. })).count(),
            if bands { 2 } else { 1 }
        );
        if bands {
            assert!(compact
                .ops
                .iter()
                .any(|op| matches!(op,DecodedOp::TriBatchGouraud{indices,..} if indices.len()==1)));
        }
        let mut pair = (old.len() as u32).to_le_bytes().to_vec();
        pair.extend(old);
        pair.extend(new);
        node_check(&pair, "regions");
    }
}

#[test]
fn no_region_for_transparency_float_or_invalid_topology() {
    use mathdraw_export::mdva::types::CAP_REGION;
    let mut scene = grid_scene(false, false);
    let check = |mode, s: &RenderedScene2D| {
        let bytes = encode_scene(s, mode, 1, false);
        assert_eq!(bytes[8] & CAP_REGION as u8, 0);
    };
    check(CoordMode::F32Planar, &scene);
    scene.meshes[0].material.base_color.a = 0.5;
    scene.meshes[0].material.transparency = TransparencyMode::PerFacet;
    check(CoordMode::I32PlanarDelta, &scene);
    scene.meshes[0].material.base_color.a = 1.;
    let duplicate = scene.meshes[0].front_tris[0].clone();
    scene.meshes[0].front_tris.push(duplicate);
    check(CoordMode::I32PlanarDelta, &scene);
}

fn repeated_lines(shared: bool, clip: bool) -> RenderedScene2D {
    use glam::DVec2 as V;
    use mathdraw_core::scene::{Ink, Paint, ProjectedCurve2D};
    let mut scene = RenderedScene2D::empty((16., 16.));
    scene.tuning.panel_border_width_pt = 0.;
    let caps = [LineCap::Butt, LineCap::Round, LineCap::Square];
    let joins = [LineJoin::Bevel, LineJoin::Round, LineJoin::Miter];
    let mut positions: Vec<_> = (0..4096u32)
        .map(|i| {
            let x = i.wrapping_mul(2654435761);
            V::new(f64::from(x % 2048) / 128., f64::from(x.rotate_left(13) % 2048) / 128.)
        })
        .collect();
    if !shared {
        positions.truncate(128);
        positions.extend([positions[0], positions[0], positions[1], positions[0]]);
        positions = (0..4096).map(|i| positions[(i * 37 + i / 13) % positions.len()]).collect();
        positions.extend([positions[0], positions[0], positions[1], positions[0]]);
    }
    for i in 0..if shared { 3 } else { 1 } {
        positions.rotate_left(73);
        let mut pen = StrokeStyle::solid(ColorRgba { r: 0., g: 0.2, b: 0., a: 0.5 }, 1.5);
        pen.line_cap = caps[i];
        pen.line_join = joins[i];
        pen.miter_limit = 4. + i as f32;
        pen.dash_pt = vec![4., 2.];
        let segment =
            CurveSegment2D { points: positions.clone(), colors: None, visible: true, dash_offset_pt: i as f64 + 0.5 };
        let mut visible_clip = vec![];
        if clip {
            visible_clip.push(clip_contour::ClipContour2D { points: vec![V::ZERO, V::new(16., 0.), V::new(0., 16.)] });
        }
        scene.curves.push(ProjectedCurve2D { visible_clip, segments: vec![segment], visible_stroke: pen });
        scene.paint.push(Paint { before: 0, opacity: 1., ink: Ink::Curve(i) });
    }
    scene
}

#[test]
fn dictionary_line_roundtrip() {
    use mathdraw_export::mdva::types::{CAP_LOCAL_LINES, CAP_SHARED_LINES};
    for mode in [CoordMode::F32Planar, CoordMode::I32PlanarDelta] {
        for (shared, clip) in [(false, false), (true, false), (true, true)] {
            let scene = repeated_lines(shared, clip);
            let old = encode_scene(&scene, mode, 2, true);
            let new = encode_scene(&scene, mode, 1, true);
            let a = MdvaReader::open(&old, MdvaLimits::default()).unwrap();
            let b = MdvaReader::open(&new, MdvaLimits::default()).unwrap();
            let (before, after) = (a.metadata().index[0].comp_len, b.metadata().index[0].comp_len);
            let caps = b.metadata().header.req_caps;
            println!("{mode:?} shared={shared} clip={clip} caps={caps} {before} -> {after}");
            if clip {
                assert_eq!(caps & CAP_SHARED_LINES, 0);
            } else {
                assert_eq!(caps, if shared { CAP_SHARED_LINES } else { CAP_LOCAL_LINES });
                assert!(after < before);
            }
            assert_eq!(a.metadata().styles, b.metadata().styles);
            assert!(a.decode_frame(0).unwrap() == b.decode_frame(0).unwrap());
            let mut pair = (old.len() as u32).to_le_bytes().to_vec();
            pair.extend(old);
            pair.extend(new);
            node_check(&pair, "lines");
        }
    }
}

#[test]
fn dictionary_reference_checks() {
    use mathdraw_export::mdva::types::{OP_REUSE_LINES, OP_SHARED_LINES};
    let scene = repeated_lines(true, false);
    let data = encode_scene(&scene, CoordMode::I32PlanarDelta, 1, false);
    let meta = MdvaReader::open(&data, MdvaLimits::default()).unwrap();
    let start = MDVA_HEADER_BYTES + 8;
    let end = start + meta.metadata().index[0].raw_len as usize;
    // Four bytes for the operation count, then a filled rectangle and the viewport clip.
    let rect_bytes = 4 + 5 + 4 + 8 * 4;
    let first = start + 4 + (6 + rect_bytes) + (2 + rect_bytes);
    assert_eq!(data[first], OP_SHARED_LINES);
    let mut missing = data.clone();
    missing[8] = 0;
    assert!(MdvaReader::open(&missing, MdvaLimits::default()).unwrap().decode_frame(0).is_err());
    node_check(&missing, "invalid");
    // A local table cannot be reused by the next batch.
    let mut stale = data.clone();
    stale[8] |= mathdraw_export::mdva::types::CAP_LOCAL_LINES as u8;
    stale[first] = mathdraw_export::mdva::types::OP_LOCAL_LINES;
    let crc = crc32_ieee(&stale[start..end]);
    stale[start - 4..start].copy_from_slice(&crc.to_le_bytes());
    assert!(MdvaReader::open(&stale, MdvaLimits::default()).unwrap().decode_frame(0).is_err());
    node_check(&stale, "invalid");
    for (offset, value) in [(first, OP_REUSE_LINES), (first + 11, 1), (first + 12, 0), (first + 14, 0), (end - 2, 0x60)]
    {
        let mut bad = data.clone();
        bad[offset] = value;
        let crc = crc32_ieee(&bad[start..end]);
        bad[start - 4..start].copy_from_slice(&crc.to_le_bytes());
        assert!(MdvaReader::open(&bad, MdvaLimits::default()).unwrap().decode_frame(0).is_err(), "offset {offset}");
        node_check(&bad, "invalid");
    }
}

#[test]
fn invalid_region_streams_rejected_in_both_readers() {
    use mathdraw_export::mdva::types::{CAP_REGION, OP_REGION};
    let mut header = build_uncompressed_sample();
    header[8] = CAP_REGION as u8;
    let mut raw = vec![1, 0, 0, 0, OP_REGION, 5, 8, 9, 255, 1, 0, 4, 0];
    raw.extend([0, 20, 0, 19, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    raw.extend([0, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let decode = |data: &[u8]| MdvaReader::open(data, MdvaLimits::default()).unwrap().decode_frame(0);
    let good = build_raw_frame_mdva(&header, &raw);
    assert!(matches!(decode(&good).unwrap().ops[0], DecodedOp::SolidRegion { .. }));
    let reject = |data: Vec<u8>| {
        assert!(decode(&data).is_err());
        node_check(&data, "invalid");
    };
    for (offset, v) in [(8, 254), (9, 0), (11, 2), (12, 255), (14, 0), (31, 0)] {
        let mut bad = raw.clone();
        bad[offset] = v;
        reject(build_raw_frame_mdva(&header, &bad));
    }
    reject(build_raw_frame_mdva(&header, &raw[..raw.len() - 1]));
    header[8] = 0;
    reject(build_raw_frame_mdva(&header, &raw));
}

#[test]
fn dictionaries_preserve_subpaths_with_clipping_gaps_and_partial_mesh_hits() {
    use glam::DVec2 as V;
    use mathdraw_core::scene::ProjectedEdge2D;
    use mathdraw_export::mdva::types::{CAP_INDEXED_LINES, CAP_LOCAL_LINES};
    for hits in [0, 1, 2] {
        let mut scene = square_scene();
        let mesh = &mut scene.meshes[0];
        mesh.material.mesh_edge = Some(MeshEdge::ParameterGrid(StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.)));
        let [a, b, _] = mesh.front_tris[0].p;
        let segments = [
            (if hits > 0 { a } else { V::new(1., 1.) }, if hits > 1 { b } else { V::new(3., 3.) }),
            (if hits > 0 { b } else { V::new(5., 5.) }, if hits > 1 { a } else { V::new(9., 9.) }),
        ];
        mesh.front_mesh_edges = segments
            .into_iter()
            .cycle()
            .take(300)
            .map(|(a, b)| ProjectedEdge2D { source_face: 0, a, b, depth: 0. })
            .collect();
        let original = encode_scene(&scene, CoordMode::I32PlanarDelta, 2, true);
        let compact = encode_scene(&scene, CoordMode::I32PlanarDelta, 1, false);
        let expected = MdvaReader::open(&original, MdvaLimits::default()).unwrap().decode_frame(0).unwrap();
        let reader = MdvaReader::open(&compact, MdvaLimits::default()).unwrap();
        let relevant = reader.metadata().header.req_caps & (CAP_LOCAL_LINES | CAP_INDEXED_LINES);
        assert_eq!(relevant, if hits == 2 { CAP_INDEXED_LINES } else { CAP_LOCAL_LINES });
        let decoded = reader.decode_frame(0).unwrap();
        assert!(expected == decoded);
        assert!(decoded.ops.iter().any(|op| matches!(op, DecodedOp::PolylineBatch {lines,..} if lines.len()==300 && lines.iter().all(|l|l.len()==2))));
        let mut pair = (original.len() as u32).to_le_bytes().to_vec();
        pair.extend(original);
        pair.extend(compact);
        node_check(&pair, "lines");
    }
}
