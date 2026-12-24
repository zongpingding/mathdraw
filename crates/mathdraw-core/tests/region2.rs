use std::f64::consts::PI;

use glam::{DVec2, DVec3};
use mathdraw_core::{
    boolean_meshes, is_watertight_mesh, mesh_extrude, mesh_from_region, project_mesh_onto_plane, region_bool,
    region_from_asset, region_from_field, region_from_path, region_sign, region_signed_distance, split_mesh,
    unwrap_items, wrap_region_onto_host, Asset2D, AssetFlattenSpec, BoolOp, CameraSpec, ColorRgba, Cutter,
    CylinderSpec, ExtrudeSpec, Field2Spec, FillRule, MaterialSpec, PathCmd, PointClass, RasterImage2D, Region2Data,
    RegionOp, Scene3D, SceneMesh, ShadingMode, SphereSpec, StrokeStyle, SurfaceInstance, TransparencyMode, TriMesh3D,
    UVItem, UVRect, WrapSpec, WrapStyle, WrappedAsset3D,
};

fn rect_cmds(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<PathCmd> {
    vec![
        PathCmd::MoveTo { x: x0, y: y0 },
        PathCmd::LineTo { x: x1, y: y0 },
        PathCmd::LineTo { x: x1, y: y1 },
        PathCmd::LineTo { x: x0, y: y1 },
        PathCmd::Close,
    ]
}

fn disk_cmds(cx: f64, cy: f64, r: f64, n: usize) -> Vec<PathCmd> {
    let mut cmds = Vec::with_capacity(n + 2);
    for i in 0..n {
        let a = 2.0 * PI * (i as f64) / (n as f64);
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            cmds.push(PathCmd::MoveTo { x, y });
        } else {
            cmds.push(PathCmd::LineTo { x, y });
        }
    }
    cmds.push(PathCmd::Close);
    cmds
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let o = ring[0];
    let sum: f64 = (0..ring.len())
        .map(|i| {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
        })
        .sum();
    0.5 * sum
}

fn assert_canonical_winding(r: &Region2Data) {
    for comp in &r.components {
        assert!(signed_area(&comp.outer) > 0.0, "outer ring must be CCW");
        for hole in &comp.holes {
            assert!(signed_area(hole) < 0.0, "hole ring must be CW");
        }
    }
}

fn mesh_volume(mesh: &TriMesh3D) -> f64 {
    mesh.indices
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.vertices[i].pos);
            a.dot(b.cross(c)) / 6.0
        })
        .sum()
}

fn mesh_xy_area(mesh: &TriMesh3D) -> f64 {
    mesh.indices
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.vertices[i].pos);
            (b - a).cross(c - a).z * 0.5
        })
        .sum()
}

fn eval_field_le(spec: Field2Spec, f: impl Fn(f64, f64) -> f64) -> Vec<u8> {
    let dx = (spec.max[0] - spec.min[0]) / ((spec.cols - 1) as f64);
    let dy = (spec.max[1] - spec.min[1]) / ((spec.rows - 1) as f64);
    let mut bytes = Vec::with_capacity(spec.cols * spec.rows * 8);
    for r in 0..spec.rows {
        let y = spec.min[1] + (r as f64) * dy;
        for c in 0..spec.cols {
            let x = spec.min[0] + (c as f64) * dx;
            bytes.extend_from_slice(&f(x, y).to_le_bytes());
        }
    }
    bytes
}

#[test]
fn empty_set_constructors_booleans_classify_and_3d_extrusion() {
    let fl = AssetFlattenSpec::default();
    let e0 = region_from_path(FillRule::NonZero, fl, &[]).unwrap();
    let e1 = region_from_path(
        FillRule::NonZero,
        fl,
        &[PathCmd::MoveTo { x: 0.0, y: 0.0 }, PathCmd::LineTo { x: 2.0, y: 0.0 }],
    )
    .unwrap();
    assert!(e0.is_empty() && e1.is_empty());
    assert_eq!(e0.signed_area(), 0.0);

    let a = region_from_path(FillRule::NonZero, fl, &rect_cmds(0.0, 0.0, 2.0, 2.0)).unwrap();
    let b_tangent = region_from_path(FillRule::NonZero, fl, &rect_cmds(2.0, 0.0, 4.0, 2.0)).unwrap();
    let b_corner = region_from_path(FillRule::NonZero, fl, &rect_cmds(2.0, 2.0, 4.0, 4.0)).unwrap();

    assert!(region_bool(RegionOp::Difference, &a, &a).is_empty());
    assert!(region_bool(RegionOp::Xor, &a, &a).is_empty());
    assert!(region_bool(RegionOp::Intersect, &a, &b_tangent).is_empty());
    assert!(region_bool(RegionOp::Intersect, &a, &b_corner).is_empty());
    assert!(region_bool(RegionOp::Intersect, &e0, &a).is_empty());
    assert!(region_bool(RegionOp::Difference, &e0, &a).is_empty());
    assert!((region_bool(RegionOp::Union, &e0, &a).signed_area() - 4.0).abs() < 1e-9);
    assert!((region_bool(RegionOp::Xor, &a, &e0).signed_area() - 4.0).abs() < 1e-9);

    assert_eq!(region_sign(&e0, &[[0.0, 0.0], [1.0, 1.0]]), vec![PointClass::Outside, PointClass::Outside]);

    let empty_sheet = mesh_from_region(&e0).unwrap();
    let empty_solid = mesh_extrude(&e0, ExtrudeSpec::default()).unwrap();
    assert!(empty_sheet.indices.is_empty() && empty_solid.indices.is_empty());
    assert!(mesh_extrude(&e0, ExtrudeSpec { height: 0.0, v_segs: 1, capped: true }).is_err());
}

#[test]
fn multi_island_2d_booleans_classify_and_3d_extrusion() {
    let fl = AssetFlattenSpec::default();
    // Three disjoint islands, including an unclosed subpath (implicit close) and a CW subpath.
    let mut cmds = rect_cmds(-5.0, -1.0, -3.0, 1.0);
    cmds.extend([
        PathCmd::MoveTo { x: -1.0, y: -1.0 },
        PathCmd::LineTo { x: -1.0, y: 1.0 },
        PathCmd::LineTo { x: 1.0, y: 1.0 },
        PathCmd::LineTo { x: 1.0, y: -1.0 },
    ]);
    cmds.extend(rect_cmds(3.0, -1.0, 5.0, 1.0));
    let islands = region_from_path(FillRule::EvenOdd, fl, &cmds).unwrap();
    assert_eq!(islands.components.len(), 3);
    assert_canonical_winding(&islands);
    assert!((islands.signed_area() - 12.0).abs() < 1e-9);

    let cls = region_sign(&islands, &[[-4.0, 0.0], [-2.0, 0.0], [0.0, 0.0], [1.0, 0.0], [4.0, 0.0]]);
    assert_eq!(
        cls,
        vec![PointClass::Inside, PointClass::Outside, PointClass::Inside, PointClass::Boundary, PointClass::Inside]
    );

    // Bridge left and middle islands via Union -> drops from 3 components to 2.
    let bridge = region_from_path(FillRule::NonZero, fl, &rect_cmds(-4.0, -0.5, 0.0, 0.5)).unwrap();
    let merged = region_bool(RegionOp::Union, &islands, &bridge);
    assert_eq!(merged.components.len(), 2);
    assert_canonical_winding(&merged);
    assert!((merged.signed_area() - 14.0).abs() < 1e-9);

    // Intersect bridge with islands -> 2 disjoint overlaps of area 1 each.
    let inter = region_bool(RegionOp::Intersect, &islands, &bridge);
    assert_eq!(inter.components.len(), 2);
    assert!((inter.signed_area() - 2.0).abs() < 1e-9);

    // Difference and Xor.
    let diff = region_bool(RegionOp::Difference, &islands, &bridge);
    assert!((diff.signed_area() - 10.0).abs() < 1e-9);
    let xored = region_bool(RegionOp::Xor, &islands, &bridge);
    assert!((xored.signed_area() - 12.0).abs() < 1e-9);

    // Extrude multi-island region into a watertight 3D mesh with exact volume.
    let solid = mesh_extrude(&islands, ExtrudeSpec { height: 2.5, v_segs: 2, capped: true }).unwrap();
    assert!(is_watertight_mesh(&solid));
    assert!((mesh_volume(&solid) - 30.0).abs() < 1e-8);
    let sheet = mesh_from_region(&islands).unwrap();
    assert!((mesh_xy_area(&sheet) - 12.0).abs() < 1e-8);
}

#[test]
fn island_in_hole_concentric_nesting_booleans_and_3d_pipeline() {
    let fl = AssetFlattenSpec::default();
    // 4-level nesting: outer [-4,4] (64) -> hole [-2.5,2.5] (-25) -> island [-1,1] (+4) -> inner hole [-0.25,0.25] (-0.25).
    let mut cmds = rect_cmds(-4.0, -4.0, 4.0, 4.0);
    cmds.extend(rect_cmds(-2.5, -2.5, 2.5, 2.5));
    cmds.extend(rect_cmds(-1.0, -1.0, 1.0, 1.0));
    cmds.extend(rect_cmds(-0.25, -0.25, 0.25, 0.25));
    let nested = region_from_path(FillRule::EvenOdd, fl, &cmds).unwrap();
    assert_eq!(nested.components.len(), 2);
    assert_canonical_winding(&nested);
    assert!((nested.signed_area() - 42.75).abs() < 1e-8);

    // Also verify identical result via pure boolean algebra: ((outer \ hole) U island) \ inner_hole.
    let r_out = region_from_path(FillRule::NonZero, fl, &rect_cmds(-4.0, -4.0, 4.0, 4.0)).unwrap();
    let r_h1 = region_from_path(FillRule::NonZero, fl, &rect_cmds(-2.5, -2.5, 2.5, 2.5)).unwrap();
    let r_isl = region_from_path(FillRule::NonZero, fl, &rect_cmds(-1.0, -1.0, 1.0, 1.0)).unwrap();
    let r_h2 = region_from_path(FillRule::NonZero, fl, &rect_cmds(-0.25, -0.25, 0.25, 0.25)).unwrap();
    let via_bool = region_bool(
        RegionOp::Difference,
        &region_bool(RegionOp::Union, &region_bool(RegionOp::Difference, &r_out, &r_h1), &r_isl),
        &r_h2,
    );
    assert_eq!(via_bool.components.len(), 2);
    assert!((via_bool.signed_area() - 42.75).abs() < 1e-8);

    // Classify every concentric radial band + boundaries.
    let pts = [[0.0, 0.0], [0.25, 0.0], [0.6, 0.0], [1.0, 0.0], [1.8, 0.0], [3.2, 0.0], [4.0, 0.0], [5.0, 0.0]];
    assert_eq!(
        region_sign(&nested, &pts),
        vec![
            PointClass::Outside,
            PointClass::Boundary,
            PointClass::Inside,
            PointClass::Boundary,
            PointClass::Outside,
            PointClass::Inside,
            PointClass::Boundary,
            PointClass::Outside,
        ]
    );

    // Half-plane clip of island-in-hole cuts area exactly in half.
    let right_half = region_from_path(FillRule::NonZero, fl, &rect_cmds(0.0, -5.0, 5.0, 5.0)).unwrap();
    let clipped = region_bool(RegionOp::Intersect, &nested, &right_half);
    assert_canonical_winding(&clipped);
    assert!((clipped.signed_area() - 21.375).abs() < 1e-8);

    // 2D -> 3D extrusion -> 3D plane cut + 3D projection + 3D boolean.
    let solid = mesh_extrude(&nested, ExtrudeSpec { height: 2.0, v_segs: 2, capped: true }).unwrap();
    assert!(is_watertight_mesh(&solid));
    assert!((mesh_volume(&solid) - 85.5).abs() < 1e-7);

    let cut = split_mesh(
        &solid,
        Cutter::Plane { plane: [0.0, 0.0, 1.0, -1.0], spec: Default::default() },
        Default::default(),
    )
    .unwrap();
    assert!(!cut.negative.indices.is_empty() && !cut.positive.indices.is_empty());

    let proj = project_mesh_onto_plane(&solid, [0.0, 0.0, 1.0, 0.0], None).unwrap();
    assert!((mesh_xy_area(&proj).abs() - 42.75).abs() < 1e-5);

    let drill = TriMesh3D::sphere(SphereSpec { center: DVec3::new(3.2, 0.0, 1.0), radius: 0.4, u_segs: 12, v_segs: 8 });
    let drilled = boolean_meshes(BoolOp::Difference, &solid, &drill).unwrap();
    assert!(is_watertight_mesh(&drilled));
    assert!(mesh_volume(&drilled) < 85.5 - 0.1);
}

#[test]
fn curves_large_coordinates_dual_disk_boolean_and_error_handling() {
    let fl = AssetFlattenSpec::default();
    // Circle via 2 SVG ArcTo semicircles -> area close to pi * 2^2.
    let arc_circle = vec![
        PathCmd::MoveTo { x: 2.0, y: 0.0 },
        PathCmd::ArcTo { rx: 2.0, ry: 2.0, x_rot_deg: 0.0, large_arc: false, sweep: true, x: -2.0, y: 0.0 },
        PathCmd::ArcTo { rx: 2.0, ry: 2.0, x_rot_deg: 0.0, large_arc: false, sweep: true, x: 2.0, y: 0.0 },
        PathCmd::Close,
    ];
    let r_arc = region_from_path(FillRule::NonZero, fl, &arc_circle).unwrap();
    assert!((r_arc.signed_area() - 4.0 * PI).abs() < 0.06);
    let fine = AssetFlattenSpec { curve_steps: 24 };
    let r_arc_fine = region_from_path(FillRule::NonZero, fine, &arc_circle).unwrap();
    assert!((r_arc_fine.signed_area() - 4.0 * PI).abs() < 0.01);

    // Dual-disk union minus inner circle intersected with half-plane.
    let d1 = region_from_path(FillRule::NonZero, fl, &disk_cmds(-1.0, 0.0, 2.0, 64)).unwrap();
    let d2 = region_from_path(FillRule::NonZero, fl, &disk_cmds(1.0, 0.0, 2.0, 64)).unwrap();
    let hole = region_from_path(FillRule::NonZero, fl, &disk_cmds(0.0, 0.0, 0.6, 48)).unwrap();
    let half = region_from_path(FillRule::NonZero, fl, &rect_cmds(-5.0, 0.0, 5.0, 5.0)).unwrap();
    let combined = region_bool(
        RegionOp::Intersect,
        &region_bool(RegionOp::Difference, &region_bool(RegionOp::Union, &d1, &d2), &hole),
        &half,
    );
    assert_eq!(combined.components.len(), 1);
    assert_canonical_winding(&combined);
    let solid = mesh_extrude(&combined, ExtrudeSpec { height: 1.5, v_segs: 1, capped: true }).unwrap();
    assert!(is_watertight_mesh(&solid));
    assert!((mesh_volume(&solid) - combined.signed_area() * 1.5).abs() < 1e-6);

    // Large coordinate translation (1e6, -1e6) must preserve boolean accuracy.
    let (ox, oy) = (1.0e6, -1.0e6);
    let big_a = region_from_path(FillRule::NonZero, fl, &rect_cmds(ox, oy, ox + 4.0, oy + 4.0)).unwrap();
    let big_b = region_from_path(FillRule::NonZero, fl, &rect_cmds(ox + 1.0, oy + 1.0, ox + 3.0, oy + 3.0)).unwrap();
    let big_diff = region_bool(RegionOp::Difference, &big_a, &big_b);
    assert_eq!(big_diff.components.len(), 1);
    assert_eq!(big_diff.components[0].holes.len(), 1);
    assert!((big_diff.signed_area() - 12.0).abs() < 1e-6);

    // Non-finite path coordinates must return Err.
    assert!(region_from_path(FillRule::NonZero, fl, &[PathCmd::MoveTo { x: f64::NAN, y: 0.0 }]).is_err());
    assert!(region_from_path(FillRule::NonZero, fl, &[PathCmd::MoveTo { x: f64::INFINITY, y: 0.0 }]).is_err());
}

#[test]
fn scalar_field_boundary_closure_saddle_holes_nan_and_3d_extrusion() {
    // 1. Domain boundary closure: x <= 0.2 on [-1, 1]^2 -> area = 1.2 * 2.0 = 2.4.
    let spec1 = Field2Spec { cols: 21, rows: 21, min: [-1.0, -1.0], max: [1.0, 1.0] };
    let r_half = region_from_field(spec1, 0.2, &eval_field_le(spec1, |x, _| x)).unwrap();
    assert_eq!(r_half.components.len(), 1);
    assert_canonical_winding(&r_half);
    assert!((r_half.signed_area() - 2.4).abs() < 1e-6);

    // 2. Annulus with hole + separate island -> 2 components, 1 hole, watertight extrusion.
    let spec2 = Field2Spec { cols: 81, rows: 81, min: [-2.5, -2.5], max: [3.5, 2.5] };
    let buf2 = eval_field_le(spec2, |x, y| {
        let ann = (x.hypot(y) - 1.1).abs() - 0.35;
        let isl = (x - 2.4).hypot(y) - 0.5;
        ann.min(isl)
    });
    let r_field = region_from_field(spec2, 0.0, &buf2).unwrap();
    assert_eq!(r_field.components.len(), 2);
    assert_eq!(r_field.components.iter().map(|c| c.holes.len()).sum::<usize>(), 1);
    assert_canonical_winding(&r_field);
    let field_solid = mesh_extrude(&r_field, ExtrudeSpec { height: 0.8, v_segs: 1, capped: true }).unwrap();
    assert!(is_watertight_mesh(&field_solid));
    assert!((mesh_volume(&field_solid) - r_field.signed_area() * 0.8).abs() < 1e-6);

    // 3. Bilinear saddle disambiguation on 2x2 cell: BL=-1, BR=+2, TL=+2, TR=-1 -> vc=+0.5 > 0 (2 components)
    //    vs BL=-2, BR=+1, TL=+1, TR=-2 -> vc=-0.5 < 0 (1 connected component).
    let s2 = Field2Spec { cols: 2, rows: 2, min: [0.0, 0.0], max: [1.0, 1.0] };
    let pack = |vs: [f64; 4]| vs.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let r_split = region_from_field(s2, 0.0, &pack([-1.0, 2.0, 2.0, -1.0])).unwrap();
    let r_conn = region_from_field(s2, 0.0, &pack([-2.0, 1.0, 1.0, -2.0])).unwrap();
    assert_eq!(r_split.components.len(), 2);
    assert_eq!(r_conn.components.len(), 1);

    // 4. NaN node exclusion: full negative grid with NaN at center creates a clean cutout.
    let spec_nan = Field2Spec { cols: 9, rows: 9, min: [-1.0, -1.0], max: [1.0, 1.0] };
    let buf_nan = eval_field_le(spec_nan, |x, y| if x.abs() < 1e-9 && y.abs() < 1e-9 { f64::NAN } else { -1.0 });
    let r_nan = region_from_field(spec_nan, 0.0, &buf_nan).unwrap();
    assert_eq!(r_nan.components.len(), 1);
    assert_eq!(r_nan.components[0].holes.len(), 1);
    assert_eq!(region_sign(&r_nan, &[[0.0, 0.0], [0.8, 0.8]]), vec![PointClass::Outside, PointClass::Inside]);

    // 5. Invalid specs return Err.
    assert!(
        region_from_field(Field2Spec { cols: 1, rows: 2, min: [0.0, 0.0], max: [1.0, 1.0] }, 0.0, &[0; 16]).is_err()
    );
    assert!(region_from_field(s2, 0.0, &[0; 16]).is_err());
}

#[test]
fn region_from_asset_glyph_boolean_punchout_and_watertight_extrusion() {
    let black = ColorRgba::new(0.0, 0.0, 0.0, 1.0);
    let glyph = text_asset("B O", black);
    let r_glyph = region_from_asset(2.0, &glyph).unwrap();
    assert!(r_glyph.components.len() >= 2);
    assert!(r_glyph.components.iter().map(|c| c.holes.len()).sum::<usize>() >= 3);
    assert_canonical_winding(&r_glyph);

    // Subtract glyph region from a backing plate, then extrude to a watertight 3D stencil plate.
    let plate =
        region_from_path(FillRule::NonZero, AssetFlattenSpec::default(), &rect_cmds(-1.0, -1.0, 6.0, 3.0)).unwrap();
    let stencil = region_bool(RegionOp::Difference, &plate, &r_glyph);
    assert_canonical_winding(&stencil);
    assert!((stencil.signed_area() - (plate.signed_area() - r_glyph.signed_area())).abs() < 1e-5);

    let solid = mesh_extrude(&stencil, ExtrudeSpec { height: 0.5, v_segs: 1, capped: true }).unwrap();
    assert!(is_watertight_mesh(&solid));
    assert!((mesh_volume(&solid) - stencil.signed_area() * 0.5).abs() < 1e-5);

    // Raster assets must fail with Err.
    let raster = Asset2D::Raster {
        width_pt: 2.0,
        height_pt: 2.0,
        image: RasterImage2D { width: 1, height: 1, rgba: vec![255, 0, 0, 255], interpolate: false },
    };
    assert!(region_from_asset(1.0, &raster).is_err());
}

#[test]
fn wrap_region_onto_curved_host_handles_empty_multi_island_and_island_in_hole() {
    let fl = AssetFlattenSpec::default();
    let host = SurfaceInstance::cylinder(DVec3::ZERO, 1.5, (-1.0, 1.0));
    let rect = UVRect { u_min: 0.0, u_max: 2.0 * PI, v_min: -0.8, v_max: 0.8 };
    let opts = WrapSpec { wrap_lift: 0.01, max_subdiv_step: 0.12 };
    let style = WrapStyle::default();
    let blue = ColorRgba::rgb(0.2, 0.45, 0.85);

    // 1. Empty Region2 wraps to a valid empty Decal without error.
    let empty = Region2Data::empty();
    let d_empty = wrap_region_onto_host(&host, rect, opts, &empty, blue, style).unwrap();
    let WrappedAsset3D::Polys(ref ps_empty) = d_empty.asset else { panic!("expected Polys") };
    assert!(ps_empty.is_empty());

    // 2. Island-in-hole + satellite island in [0, 1]^2 UV patch space.
    let mut cmds = rect_cmds(0.05, 0.10, 0.65, 0.90);
    cmds.extend(rect_cmds(0.18, 0.25, 0.52, 0.75));
    cmds.extend(rect_cmds(0.28, 0.38, 0.42, 0.62));
    cmds.extend(rect_cmds(0.75, 0.20, 0.95, 0.80));
    let reg = region_from_path(FillRule::EvenOdd, fl, &cmds).unwrap();
    assert_eq!(reg.components.len(), 3);

    let decal = wrap_region_onto_host(&host, rect, opts, &reg, blue, style).unwrap();
    let WrappedAsset3D::Polys(ref ps) = decal.asset else { panic!("expected Polys") };
    assert_eq!(ps.len(), 3);
    for wp in ps {
        assert!(!wp.triangles.is_empty());
        for p in &wp.vertices_3d {
            let r = p.x.hypot(p.y);
            assert!((r - 1.5).abs() < 1e-6, "wrapped vertex must lie on cylinder surface radius 1.5, got {r}");
        }
    }

    // 3. Round-trip unwrap_items succeeds cleanly on the wrapped Region2 decal.
    let chart = unwrap_items(&host, &[UVItem::Decal(decal.into())], (200.0, 120.0), None).unwrap();
    assert_eq!(chart.wrapped_polys.len(), 3);
}

#[test]
fn island_in_hole_3d_boolean_union_intersect_and_difference() {
    let fl = AssetFlattenSpec::default();
    // 3-ring concentric island-in-hole: outer [-3,3] (36) - hole [-1.8,1.8] (-12.96) + island [-0.9,0.9] (+3.24) = 26.28.
    let mut cmds = rect_cmds(-3.0, -3.0, 3.0, 3.0);
    cmds.extend(rect_cmds(-1.8, -1.8, 1.8, 1.8));
    cmds.extend(rect_cmds(-0.9, -0.9, 0.9, 0.9));
    let reg = region_from_path(FillRule::EvenOdd, fl, &cmds).unwrap();
    assert_eq!(reg.components.len(), 2);

    let base_h = 1.6;
    let solid = mesh_extrude(&reg, ExtrudeSpec { height: base_h, v_segs: 2, capped: true }).unwrap();
    assert!(is_watertight_mesh(&solid));
    let v_solid = mesh_volume(&solid);
    assert!((v_solid - 26.28 * base_h).abs() < 1e-5);

    // Oblique/horizontal piercing bar intersecting both the outer wall and the inner island.
    let bar_reg = region_from_path(FillRule::NonZero, fl, &rect_cmds(-3.5, -0.45, 3.5, 0.45)).unwrap();
    let mut bar = mesh_extrude(&bar_reg, ExtrudeSpec { height: 0.8, v_segs: 1, capped: true }).unwrap();
    for v in &mut bar.vertices {
        v.pos.z += 0.4;
    }
    assert!(is_watertight_mesh(&bar));
    let v_bar = mesh_volume(&bar);

    let m_union = boolean_meshes(BoolOp::Union, &solid, &bar).unwrap();
    let m_inter = boolean_meshes(BoolOp::Intersect, &solid, &bar).unwrap();
    let m_diff = boolean_meshes(BoolOp::Difference, &solid, &bar).unwrap();

    assert!(is_watertight_mesh(&m_union));
    assert!(is_watertight_mesh(&m_inter));
    assert!(is_watertight_mesh(&m_diff));

    let v_union = mesh_volume(&m_union);
    let v_inter = mesh_volume(&m_inter);
    let v_diff = mesh_volume(&m_diff);

    // Inclusion-exclusion volume identity: V(A U B) = V(A) + V(B) - V(A n B), and V(A \ B) = V(A) - V(A n B).
    assert!(v_inter > 1.0, "bar must intersect both outer ring and inner island");
    assert!((v_union - (v_solid + v_bar - v_inter)).abs() < 1e-3);
    assert!((v_diff - (v_solid - v_inter)).abs() < 1e-3);

    // Also test 3D boolean Difference against a cylinder piercing the inner island vertically.
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: DVec3::new(0.0, 0.0, 0.0),
        radius: 0.4,
        z_min: -0.5,
        z_max: 2.5,
        u_segs: 24,
        v_segs: 2,
        capped: true,
    });
    let drilled = boolean_meshes(BoolOp::Difference, &m_union, &cyl).unwrap();
    assert!(is_watertight_mesh(&drilled));
    assert!(mesh_volume(&drilled) < v_union - 0.5);
}

fn clip_poly_edge(poly: &[DVec2], a: DVec2, b: DVec2) -> Vec<DVec2> {
    let mut out = Vec::new();
    let n = poly.len();
    for i in 0..n {
        let (p0, p1) = (poly[i], poly[(i + 1) % n]);
        let d0 = (b - a).perp_dot(p0 - a);
        let d1 = (b - a).perp_dot(p1 - a);
        if d0 >= 0.0 {
            out.push(p0);
        }
        if (d0 >= 0.0) != (d1 >= 0.0) {
            let t = d0 / (d0 - d1);
            out.push(p0.lerp(p1, t));
        }
    }
    out
}

fn tri_overlap_centroid(a: [DVec2; 3], b: [DVec2; 3]) -> Option<DVec2> {
    let orient = |t: [DVec2; 3]| -> [DVec2; 3] {
        if (t[1] - t[0]).perp_dot(t[2] - t[0]) < 0.0 {
            [t[0], t[2], t[1]]
        } else {
            t
        }
    };
    let (ta, tb) = (orient(a), orient(b));
    let mut poly = ta.to_vec();
    for k in 0..3 {
        poly = clip_poly_edge(&poly, tb[k], tb[(k + 1) % 3]);
        if poly.len() < 3 {
            return None;
        }
    }
    let area2: f64 = (1..poly.len() - 1).map(|k| (poly[k] - poly[0]).perp_dot(poly[k + 1] - poly[0])).sum();
    if area2.abs() < 1e-3 {
        return None;
    }
    Some(poly.iter().copied().sum::<DVec2>() / poly.len() as f64)
}

fn eval_tri_depth_at(p: [DVec2; 3], dk: DVec3, q: DVec2) -> Option<f64> {
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-6 {
        return None;
    }
    let v = q - p[0];
    let b = v.perp_dot(p[2] - p[0]) / area;
    let c = (p[1] - p[0]).perp_dot(v) / area;
    Some((1.0 - b - c) * dk.x + b * dk.y + c * dk.z)
}

fn gouraud_scene_mesh(mesh: TriMesh3D, color: ColorRgba) -> SceneMesh {
    SceneMesh {
        mesh,
        material: MaterialSpec {
            base_color: color,
            back_color: None,
            specular: 0.0,
            shininess: 32.0,
            crease_angle_deg: 32.0,
            cel_bands: None,
            mesh_edge: None,
            transparency: TransparencyMode::WholeObjectGroup,
            shading: ShadingMode::Gouraud,
        },
        silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::rgb(0.1, 0.1, 0.1), 0.6)),
        hidden_silhouette_stroke: None,
    }
}

fn check_pair_draw_order(
    i: usize,
    j: usize,
    ti: &mathdraw_core::ProjectedTri2D,
    tj: &mathdraw_core::ProjectedTri2D,
) -> usize {
    let Some(q) = tri_overlap_centroid(ti.p, tj.p) else { return 0 };
    let (Some(zi), Some(zj)) = (eval_tri_depth_at(ti.p, ti.depth_key, q), eval_tri_depth_at(tj.p, tj.depth_key, q))
    else {
        return 0;
    };
    assert!(
        zj + 1e-4 >= zi,
        "draw-order inversion at {q:?}: tri {i} (z_key={zi}) painted before farther tri {j} (z_key={zj})"
    );
    1
}

fn build_centered_m_solid() -> (Region2Data, TriMesh3D) {
    let flat = AssetFlattenSpec::default();
    let r_out = region_from_path(FillRule::NonZero, flat, &disk_cmds(0.0, 0.0, 1.72, 64)).unwrap();
    let r_hol = region_from_path(FillRule::NonZero, flat, &disk_cmds(0.0, 0.0, 0.96, 48)).unwrap();
    let r_isl = region_from_path(FillRule::NonZero, flat, &disk_cmds(0.0, 0.0, 0.52, 48)).unwrap();
    let disk = region_bool(RegionOp::Union, &region_bool(RegionOp::Difference, &r_out, &r_hol), &r_isl);
    let glyph = text_asset("M", ColorRgba::rgb(0.0, 0.0, 0.0));
    let g0 = region_from_asset(0.52, &glyph).unwrap();
    let (mut gx0, mut gx1, mut gy0, mut gy1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for c in &g0.components {
        for &[x, y] in &c.outer {
            gx0 = gx0.min(x);
            gx1 = gx1.max(x);
            gy0 = gy0.min(y);
            gy1 = gy1.max(y);
        }
    }
    let (dx, dy) = (-(gx0 + gx1) * 0.5, -(gy0 + gy1) * 0.5);
    let mut cmds = Vec::new();
    let rings = g0.components.iter().flat_map(|c| std::iter::once(&c.outer).chain(c.holes.iter()));
    for ring in rings {
        let Some(&[x0, y0]) = ring.first() else { continue };
        cmds.push(PathCmd::MoveTo { x: x0 + dx, y: y0 + dy });
        cmds.extend(ring[1..].iter().map(|&[x, y]| PathCmd::LineTo { x: x + dx, y: y + dy }));
        cmds.push(PathCmd::Close);
    }
    let g_centered = region_from_path(FillRule::NonZero, flat, &cmds).unwrap();
    let punched = region_bool(RegionOp::Difference, &disk, &g_centered);
    let solid = mesh_extrude(&punched, ExtrudeSpec { height: 0.65, v_segs: 2, capped: true }).unwrap();
    (g_centered, solid)
}

#[test]
fn intra_mesh_overlap_sort_paints_occluding_cap_after_closer_centroid_wall() {
    // Regression for single-mesh painter's order (Panel 5 & Panel 6): when a large top-cap
    // triangle overlaps a recessed inner-wall triangle whose centroid is closer to the camera,
    // overlap-aware topological sorting must paint the inner wall BEFORE the occluding top cap.
    let (_glyph, solid) = build_centered_m_solid();
    let cam = CameraSpec::perspective(DVec3::new(4.2, -5.2, 4.0), DVec3::new(0.0, 0.0, 0.2), 35.0);
    let scene = Scene3D {
        meshes: vec![gouraud_scene_mesh(solid, ColorRgba::rgb(0.38, 0.56, 0.84))],
        decals: vec![],
        curves: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        labels: vec![],
        camera: cam,
        lighting: Default::default(),
        tuning: Default::default(),
    };
    let proj = scene.render_2d((220.0, 220.0)).unwrap();
    let tris = &proj.meshes[0].front_tris;
    let mut checked_overlaps = 0usize;
    for i in 0..tris.len() {
        for j in (i + 1)..tris.len() {
            checked_overlaps += check_pair_draw_order(i, j, &tris[i], &tris[j]);
        }
    }
    assert!(checked_overlaps > 0, "expected overlapping front triangles to verify draw order");
}

#[test]
fn hidden_vertical_crease_behind_top_cap_does_not_leak_visible_stub() {
    // Regression for Panel 6 ("M" glyph) and concave STL notches: a vertical crease descending
    // from a front-bottom corner of the cutout lies strictly behind the opaque top cap.
    // Tight crease HLR bias must prevent short visible stubs from leaking past the cap rim.
    let (glyph, solid) = build_centered_m_solid();
    let cam = CameraSpec::perspective(DVec3::new(4.2, -5.2, 4.0), DVec3::new(0.0, 0.0, 0.2), 35.0);
    let vp = (220.0, 220.0);
    let scene = Scene3D {
        meshes: vec![gouraud_scene_mesh(solid, ColorRgba::rgb(0.38, 0.56, 0.84))],
        decals: vec![],
        curves: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        labels: vec![],
        camera: cam,
        lighting: Default::default(),
        tuning: Default::default(),
    };
    let proj = scene.render_2d(vp).unwrap();

    // Find the front-most bottom corner(s) of the M glyph (minimum y, closest to camera):
    // their descending vertical crease from z=0.65 down to z=0.0 is 100% hidden behind the top cap.
    let mut front_corners: Vec<[f64; 2]> = glyph.components.iter().flat_map(|c| c.outer.iter().copied()).collect();
    let min_y = front_corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    front_corners.retain(|p| (p[1] - min_y).abs() < 1e-3);
    assert!(!front_corners.is_empty());

    let mut leaked = 0usize;
    for [cx, cy] in front_corners {
        let top_2d = cam.project_point(DVec3::new(cx, cy, 0.65), vp).unwrap().0;
        let bot_2d = cam.project_point(DVec3::new(cx, cy, 0.0), vp).unwrap().0;
        let edge_dir = (bot_2d - top_2d).normalize();
        let edge_len = top_2d.distance(bot_2d);
        for seg in &proj.meshes[0].smooth_silhouettes {
            let d = seg.p3 - seg.p0;
            let mid = (seg.p0 + seg.p3) * 0.5;
            let rel = mid - top_2d;
            let along = rel.dot(edge_dir);
            let perp = rel.perp_dot(edge_dir).abs();
            if d.length() > 0.1
                && d.normalize_or_zero().dot(edge_dir).abs() > 0.97
                && perp < 0.6
                && along > 0.02
                && along < edge_len
            {
                leaked += 1;
            }
        }
    }
    assert_eq!(leaked, 0, "occluded front-bottom vertical crease of M leaked {leaked} visible stub(s)");
}

#[test]
fn region_from_asset_unions_overlapping_filled_shapes() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"><rect width="2" height="2" fill="red"/><rect x="1" width="2" height="2" fill="blue"/></svg>"#;
    let asset = mathdraw_core::load_svg_bytes(svg).unwrap();
    let reg = region_from_asset(2.0, &asset).unwrap();
    assert!((reg.signed_area() - 6.0).abs() < 1e-6, "expected union area 6.0, got {}", reg.signed_area());
    assert_eq!(
        region_sign(&reg, &[[0.5, 1.0], [1.5, 1.0], [2.5, 1.0]]),
        vec![PointClass::Inside, PointClass::Inside, PointClass::Inside]
    );
}

#[test]
fn region_from_field_edge_interpolation_is_scale_invariant() {
    let spec = Field2Spec { cols: 2, rows: 2, min: [0.0, 0.0], max: [1.0, 1.0] };
    for scale in [1.0_f64, 1e-16, 1e16] {
        let bytes: Vec<u8> =
            [-0.25 * scale, 0.75 * scale, -0.25 * scale, 0.75 * scale].into_iter().flat_map(f64::to_le_bytes).collect();
        let reg = region_from_field(spec, 0.0, &bytes).unwrap();
        assert!(
            (reg.signed_area() - 0.25).abs() < 1e-9,
            "scale {scale}: expected area 0.25, got {}",
            reg.signed_area()
        );
    }
}

fn text_asset(text: &str, black: ColorRgba) -> mathdraw_core::Asset2D {
    std::sync::Arc::new(
        mathdraw_core::text::shape_text(
            &mathdraw_core::text::TextSpec { size_pt: 32., font: Default::default(), shaping: Default::default() },
            text,
        )
        .unwrap(),
    )
    .asset(black)
}

#[test]
fn region_signed_distance_matches_exact_geometry_and_holes() {
    let fl = AssetFlattenSpec::default();
    let outer = region_from_path(FillRule::NonZero, fl, &rect_cmds(0.0, 0.0, 4.0, 4.0)).unwrap();
    let hole = region_from_path(FillRule::NonZero, fl, &rect_cmds(1.0, 1.0, 3.0, 3.0)).unwrap();
    let frame = region_bool(RegionOp::Difference, &outer, &hole);

    let pts = [
        [2.0, 2.0],   // center of hole (Outside, dist = +1.0)
        [0.5, 2.0],   // middle of left bar (Inside, dist = -0.5)
        [0.0, 2.0],   // outer boundary (Boundary, dist = 0.0)
        [1.0, 2.0],   // inner hole boundary (Boundary, dist = 0.0)
        [5.0, 2.0],   // outside right (Outside, dist = +1.0)
        [-3.0, -4.0], // outside bottom-left corner (Outside, dist = +5.0)
    ];
    let ds = region_signed_distance(&frame, &pts);
    let expected = [1.0, -0.5, 0.0, 0.0, 1.0, 5.0];
    for (got, exp) in ds.iter().zip(expected.iter()) {
        assert!((got - exp).abs() < 1e-10, "expected {exp}, got {got}");
    }

    let empty = Region2Data::empty();
    let d_empty = region_signed_distance(&empty, &[[0.0, 0.0], [f64::NAN, 0.0]]);
    assert!(d_empty[0].is_infinite() && d_empty[0].is_sign_positive());
    assert!(d_empty[1].is_nan());
}

fn signed_volume(mesh: &mathdraw_core::TriMesh3D) -> f64 {
    mesh.indices
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.vertices[i].pos);
            a.dot(b.cross(c)) / 6.0
        })
        .sum()
}

#[test]
fn f2_revolve_cap_ends_contracts_volume_and_boolean_niche() {
    use mathdraw_core::{build_revolve_with, BoolOp, RevolveSpec};
    use std::f64::consts::PI;

    let rect = vec![(1.0, 0.0), (2.0, 0.0), (2.0, 1.5), (1.0, 1.5)];
    let capped = RevolveSpec { clamp_full_turn: true, closed_v: true, cap_ends: true };

    // Positive half-turn: watertight, exact discrete volume, boolean niche carving works.
    let pos = build_revolve_with(&rect, (0.0, PI), 32, capped).unwrap();
    assert!(is_watertight_mesh(&pos));
    let exact_vol = 0.5 * PI * (4.0 - 1.0) * 1.5;
    let vol_pos = signed_volume(&pos);
    assert!((vol_pos - exact_vol).abs() / exact_vol < 0.01, "pos vol={vol_pos} vs {exact_vol}");

    // Negative half-turn: watertight and same positive outward volume.
    let neg = build_revolve_with(&rect, (PI, 0.0), 32, capped).unwrap();
    assert!(is_watertight_mesh(&neg));
    let vol_neg = signed_volume(&neg);
    assert!((vol_neg - vol_pos).abs() < 1e-6, "neg vol={vol_neg} vs {vol_pos}");

    // Concave L-section + duplicate closed endpoint: watertight.
    let concave = vec![(1.0, 0.0), (2.2, 0.0), (2.2, 0.5), (1.5, 0.5), (1.5, 1.5), (1.0, 1.5), (1.0, 0.0)];
    let l_solid = build_revolve_with(&concave, (0.0, PI), 24, capped).unwrap();
    assert!(is_watertight_mesh(&l_solid));
    assert!(signed_volume(&l_solid) > 0.0);

    // Axis boundary segment (D-shape half-cylinder): watertight with zero degenerate side walls.
    let d_shape = vec![(0.0, 0.0), (1.5, 0.0), (1.5, 2.0), (0.0, 2.0)];
    let half_cyl = build_revolve_with(&d_shape, (0.0, PI), 24, capped).unwrap();
    assert!(is_watertight_mesh(&half_cyl));
    let cyl_vol = 0.5 * PI * 1.5 * 1.5 * 2.0;
    assert!((signed_volume(&half_cyl) - cyl_vol).abs() / cyl_vol < 0.01);

    // Full turn and near-full turn with clamp_full_turn=true do not add duplicate internal end caps.
    let full_cap = build_revolve_with(&rect, (0.0, 2.0 * PI), 24, capped).unwrap();
    let full_nocap =
        build_revolve_with(&rect, (0.0, 2.0 * PI), 24, RevolveSpec { closed_v: true, ..Default::default() }).unwrap();
    assert_eq!(full_cap.indices.len(), full_nocap.indices.len());
    assert!(is_watertight_mesh(&full_cap));

    // Uncapped default on non-full turn remains open (not watertight).
    let open = build_revolve_with(&rect, (0.0, PI), 16, RevolveSpec { closed_v: true, ..Default::default() }).unwrap();
    assert!(!is_watertight_mesh(&open));

    // Error contracts: open profile, self-intersecting profile, unclamped multi-turn.
    assert!(build_revolve_with(
        &rect,
        (0.0, PI),
        16,
        RevolveSpec { closed_v: false, cap_ends: true, ..Default::default() }
    )
    .is_err());
    let bowtie = vec![(1.0, 0.0), (2.0, 1.0), (1.0, 1.0), (2.0, 0.0)];
    assert!(build_revolve_with(&bowtie, (0.0, PI), 16, capped).is_err());
    let multi = RevolveSpec { clamp_full_turn: false, closed_v: true, cap_ends: true };
    assert!(build_revolve_with(&rect, (0.0, 3.0 * PI), 24, multi).is_err());

    // Actual boolean carving of a wall niche out of the capped half-drum.
    let niche_reg = region_from_path(
        FillRule::NonZero,
        AssetFlattenSpec::default(),
        &[
            PathCmd::MoveTo { x: -0.3, y: 1.0 },
            PathCmd::LineTo { x: 0.3, y: 1.0 },
            PathCmd::LineTo { x: 0.3, y: 2.2 },
            PathCmd::LineTo { x: -0.3, y: 2.2 },
            PathCmd::Close,
        ],
    )
    .unwrap();
    let niche = mesh_extrude(&niche_reg, ExtrudeSpec { height: 0.9, v_segs: 1, capped: true }).unwrap();
    let carved = boolean_meshes(BoolOp::Difference, &pos, &niche).unwrap();
    assert!(is_watertight_mesh(&carved));
    assert!(signed_volume(&carved) < vol_pos - 0.05);
}
