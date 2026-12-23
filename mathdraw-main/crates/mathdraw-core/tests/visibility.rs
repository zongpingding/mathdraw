use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::*;
use std::sync::Arc;

const VP: (f64, f64) = (240., 200.);
const RECT: UVRect = UVRect { u_min: 0., u_max: 1., v_min: 0., v_max: 1. };
fn sheet(z: f64, alpha: f32, _id: u64) -> SceneMesh {
    let mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 2,
        v_count: 2,
        u_range: (0., 1.),
        v_range: (0., 1.),
        points: vec![[-1., -1., z], [1., -1., z], [-1., 1., z], [1., 1., z]],
        normals: vec![[0., 0., 1.]; 4],
        u_periodic: false,
        v_periodic: false,
    });
    let material = MaterialSpec {
        base_color: ColorRgba::new(1., 0., 0., alpha),
        back_color: None,
        specular: 0.,
        shininess: 24.,
        crease_angle_deg: 32.,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Faceted,
    };
    SceneMesh { mesh, material, silhouette_stroke: None, hidden_silhouette_stroke: None }
}
fn vector() -> Asset2D {
    let shape = VectorShape2D {
        exterior: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        holes: vec![],
        fill: Some(ColorRgba::new(1., 0., 0., 0.5)),
        stroke: None,
    };
    Asset2D::Vector { width_pt: 1., height_pt: 1., shapes: vec![shape.clone(), shape] }
}
fn raster() -> Asset2D {
    Asset2D::Raster {
        width_pt: 2.,
        height_pt: 1.,
        image: RasterImage2D { width: 2, height: 1, rgba: vec![0, 0, 255, 0, 255, 0, 0, 128], interpolate: true },
    }
}
fn decal(host: &SurfaceInstance, asset: &Asset2D, rect: UVRect) -> Arc<Decal> {
    wrap_asset_onto_host(host, rect, Default::default(), asset, WrapStyle { opacity: 0.4, ..Default::default() })
        .unwrap()
        .into()
}
fn scene(meshes: Vec<SceneMesh>, decals: Vec<Arc<Decal>>) -> Scene3D {
    Scene3D {
        meshes,
        decals,
        curves: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
        labels: vec![],
        camera: CameraSpec::orthographic(P::Z * 6., P::ZERO, 2.),
        lighting: Default::default(),
        tuning: Default::default(),
    }
}
fn view(s: &Scene3D) -> UVView<'_> {
    UVView { scene: s, viewport: VP, options: Default::default() }
}
fn line(points: Vec<P>) -> Curve3D {
    Curve3D {
        points,
        visible_stroke: StrokeStyle::solid(ColorRgba::rgb(1., 0., 0.), 1.),
        hidden_stroke: Some(StrokeStyle::solid(ColorRgba::rgb(0., 1., 0.), 0.5)),
        engineering_lines: false,
        markers: vec![],
        vertex_colors: None,
    }
}

#[test]
fn alpha_endpoints_and_curve_policies() {
    for a in [0., 0.1, 0.5, 0.95, 0.9989, 0.999, 0.9991, 1.] {
        let mut s = scene(vec![sheet(1., a, 1)], vec![]);
        s.curves.push(line(vec![-P::X * 0.5, P::X * 0.5]));
        let hidden = s.render_2d(VP).unwrap();
        let solid = s
            .render_with(VP, RenderSpec { curve_visibility: LineVisibility::OpaqueOnly, ..Default::default() })
            .unwrap();
        if a == 1. {
            assert!(!hidden.curves[0].segments[0].visible);
            assert!(!solid.curves[0].segments[0].visible);
        } else {
            assert_eq!(hidden.curves[0].visible_stroke.width_pt, if a == 0. { 1. } else { 0.5 });
            assert_eq!(solid.curves[0].visible_stroke.width_pt, 1.);
            assert_eq!(solid.paint[0].before, if a == 0. { 2 } else { 1 });
        }
    }
}

#[test]
fn two_glass_layers_attenuate_once_per_sheet_and_preserve_source_alpha() {
    let base = sheet(0., 1., 9);
    let host = base.mesh.primary_chart().unwrap();
    let a = decal(host, &vector(), RECT);
    let b = decal(host, &raster(), RECT);
    let items = [UVItem::Decal(a.clone()), UVItem::Decal(b.clone())];
    let s = scene(vec![sheet(1., 0.5, 9), sheet(2., 0.5, 2)], vec![a, b]);
    let render = s.render_2d(VP).unwrap();
    assert_eq!(render.paint.len(), 2);
    assert!(render.paint.iter().all(|p| p.before == 1 && p.opacity == 0.4));
    let image = &render.wrapped_rasters[0];
    assert!(image
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(image.alpha.iter())
        .filter(|(_, a)| **a > 0)
        .all(|(rgb, _)| *rgb == [255, 0, 0]));
    let flat = unwrap_items(host, &items, VP, None).unwrap();
    let seen = unwrap_items(host, &items, VP, Some(view(&s))).unwrap();
    assert_eq!(flat.wrapped_rasters[0].width, 2);
    assert_eq!(flat.wrapped_rasters[0].alpha.as_ref(), [0, 128]);
    assert_eq!(seen.paint.len(), 1);
    assert_eq!(seen.paint[0].opacity, 0.25);
    let Ink::Group(children) = &seen.paint[0].ink else { panic!("missing selection group") };
    assert!(matches!(children[0].ink, Ink::Polys(_)) && matches!(children[1].ink, Ink::Raster(_)));
    assert!(children.iter().all(|p| p.opacity == 0.4));
    assert_eq!(seen.wrapped_polys.len(), 2);
    assert_eq!(seen.wrapped_polys[0].color.a, 0.5);
    assert_eq!(flat.paint[0].opacity, 0.4);
}

#[test]
fn opaque_occlusion_reprojects_to_chart_for_both_cameras() {
    let base = sheet(0., 1., 9);
    let host = base.mesh.primary_chart().unwrap();
    let d = decal(host, &vector(), RECT);
    let items = [UVItem::Decal(d.clone())];
    let mut wall = sheet(1., 1., 2);
    wall.mesh = wall.mesh.translate(P::X).unwrap();
    let mut s = scene(vec![wall], vec![d]);
    for camera in [s.camera, CameraSpec::perspective(P::Z * 6., P::ZERO, 38.)] {
        s.camera = camera;
        let panel = unwrap_items(host, &items, VP, Some(view(&s))).unwrap();
        let points = &panel.wrapped_polys[0].contours;
        assert!(points.iter().flatten().all(|p| p.x <= 120.0001));
        assert!(points.iter().flatten().any(|p| (p.x - 120.).abs() < 0.001));
    }
    s.meshes[0] = sheet(1., 1., 9);
    assert!(unwrap_items(host, &items, VP, Some(view(&s))).unwrap().paint.is_empty());
    assert!(!unwrap_items(host, &items, VP, None).unwrap().paint.is_empty());
    let other = sheet(0., 1., 11);
    assert_eq!(unwrap_items(other.mesh.primary_chart().unwrap(), &items, VP, None).unwrap_err(), "HOST_MISMATCH");
}

#[test]
fn periodic_seam_is_split_for_vector_raster_and_colored_curve() {
    let host = SurfaceInstance::cylinder(P::ZERO, 1., (-1., 1.));
    let rect = UVRect { u_min: 2.8, u_max: 3.4, v_min: -0.6, v_max: 0.6 };
    let mut c = line(vec![host.eval_uv(2.9, 0.).unwrap().0, host.eval_uv(-2.9, 0.).unwrap().0]);
    c.vertex_colors = Some(vec![ColorRgba::rgb(1., 0., 0.), ColorRgba::rgb(0., 0., 1.)]);
    let items =
        [UVItem::Decal(decal(&host, &vector(), rect)), UVItem::Curve(c), UVItem::Decal(decal(&host, &raster(), rect))];
    let p = unwrap_items(&host, &items, VP, None).unwrap();
    assert_eq!(p.wrapped_rasters.len(), 2);
    assert_eq!(p.curves[0].segments.len(), 2);
    assert!(p.curves[0].segments.iter().all(|s| s.colors.as_ref().unwrap().len() == 2));
    for ring in &p.wrapped_polys[0].contours {
        assert!(ring.iter().all(|q| q.distance(V::new(ring[0].x, q.y)) < 20.));
    }
}

#[test]
fn tint_back_and_opacity_are_independent_of_source_alpha() {
    let base = sheet(0., 1., 9);
    let host = base.mesh.primary_chart().unwrap();
    let style = WrapStyle { opacity: 0.4, back: Some(0.5), tint: Some(ColorRgba::new(0., 1., 0., 0.5)) };
    let d = wrap_asset_onto_host(host, RECT, Default::default(), &vector(), style).unwrap();
    let mut s = scene(vec![], vec![d.into()]);
    s.camera = CameraSpec::orthographic(-P::Z * 6., P::ZERO, 2.);
    let back = s.render_2d(VP).unwrap();
    assert_eq!(back.paint[0].opacity, 0.1);
    assert_eq!(back.wrapped_polys[0].color.a, 0.5);
    assert_eq!(back.wrapped_polys[0].color.g, 1.);
    assert!(!back.wrapped_polys[0].front_facing);
    s.meshes.push(sheet(-1., 1., 8));
    assert!(s.render_2d(VP).unwrap().paint.is_empty());
}

#[test]
fn noncoplanar_decals_use_depth_and_coplanar_decals_keep_order() {
    for dz in [0., 1.] {
        let a = sheet(0., 1., 3);
        let b = sheet(dz, 1., 4);
        let far = decal(a.mesh.primary_chart().unwrap(), &vector(), RECT);
        let near = decal(b.mesh.primary_chart().unwrap(), &raster(), RECT);
        let mut s = scene(vec![], vec![near, far]);
        let p = s.render_2d(VP).unwrap();
        assert_eq!(matches!(p.paint[0].ink, Ink::Raster(_)), dz == 0.);
        s.decals.reverse();
        assert!(matches!(s.render_2d(VP).unwrap().paint[0].ink, Ink::Polys(_)));
    }
}

#[test]
fn outline_policy_is_independent_of_hidden_style_in_both_shading_modes() {
    for shading in [ShadingMode::Faceted, ShadingMode::Gouraud] {
        let mut base = sheet(0., 1., 3);
        let style = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.);
        base.silhouette_stroke = Some(style.clone());
        base.material.shading = shading;
        let mut cover = sheet(1., 0.5, 2);
        cover.mesh = cover.mesh.scale(P::splat(1.2)).expect("scale");
        let mut s = scene(vec![base, cover], vec![]);
        let count = |p: &RenderedScene2D| p.meshes.iter().map(|m| m.smooth_silhouettes.len()).sum::<usize>();
        let before = count(&s.render_2d(VP).unwrap());
        assert!(before > 0);
        s.meshes[0].hidden_silhouette_stroke = Some(style);
        assert_eq!(count(&s.render_2d(VP).unwrap()), before);
        let hidden = s
            .render_with(VP, RenderSpec { outline_visibility: LineVisibility::HiddenLine, ..Default::default() })
            .unwrap();
        assert_eq!(count(&hidden), 0);
        assert!(hidden.meshes.iter().any(|m| !m.hidden_smooth_silhouettes.is_empty()));
    }
}

#[test]
fn ambiguous_curve_uv_reports_poles_and_folded_cells() {
    let sphere = SurfaceInstance::sphere(P::ZERO, 1.);
    let curve = [UVItem::Curve(line(vec![P::Z, P::X]))];
    assert_eq!(unwrap_items(&sphere, &curve, VP, None).unwrap_err(), "AMBIGUOUS_UV");
    let host = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 3,
        v_count: 2,
        u_range: (0., 2.),
        v_range: (0., 1.),
        points: vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [0., 1., 0.]],
        normals: vec![[0., 0., 1.]; 6],
        u_periodic: false,
        v_periodic: false,
    })
    .primary_chart()
    .unwrap()
    .clone();
    for lift in [0., 0.015] {
        let curve = [UVItem::Curve(line(vec![P::X * 0.8 + P::Z * lift, P::X * 0.9 + P::Z * lift]))];
        assert_eq!(unwrap_items(&host, &curve, VP, None).unwrap_err(), "AMBIGUOUS_UV");
    }
}

#[test]
fn two_periodic_axes_and_lifted_torus_curves() {
    use std::f64::consts::{PI, TAU};
    let position =
        |u: f64, v: f64, r: f64| P::new((1.55 + r * v.cos()) * u.cos(), (1.55 + r * v.cos()) * u.sin(), r * v.sin());
    let points = (0..=36)
        .flat_map(|j| {
            (0..=60).map(move |i| position(-PI + i as f64 / 60. * TAU, -PI + j as f64 / 36. * TAU, 0.58).to_array())
        })
        .collect();
    let host = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 61,
        v_count: 37,
        u_range: (-PI, PI),
        v_range: (-PI, PI),
        points,
        normals: vec![],
        u_periodic: true,
        v_periodic: true,
    })
    .primary_chart()
    .unwrap()
    .clone();
    assert!(
        host.eval_uv(PI + 0.17, -PI - 0.2).unwrap().0.distance(host.eval_uv(-PI + 0.17, PI - 0.2).unwrap().0) < 1e-8
    );
    let sample = |n, uv: &dyn Fn(f64) -> (f64, f64)| {
        let points = (0..=n)
            .map(|i| {
                let (u, v) = uv(-PI + i as f64 / n as f64 * TAU);
                position(u, v, 0.58 + 0.015)
            })
            .collect();
        UVItem::Curve(line(points))
    };
    let mut items = vec![];
    for angle in [-PI / 2., 0., PI / 2.] {
        items.push(sample(72, &|v| (angle, v)));
        items.push(sample(96, &|u| (u, angle)));
    }
    items.push(sample(220, &|t| (t, -t + 0.38 * (2. * t).cos() + 1.15)));
    items.push(sample(240, &|t| (t, 2. * t + 0.45 * (3. * t).sin())));
    let rect = UVRect { u_min: PI - 0.2, u_max: PI + 0.2, v_min: PI - 0.2, v_max: PI + 0.2 };
    items.push(UVItem::Decal(decal(&host, &raster(), rect)));
    let p = unwrap_items(&host, &items, VP, None).unwrap();
    assert_eq!(p.wrapped_rasters.len(), 4);
    assert_eq!(p.curves.len(), 8);
    for (index, x) in [(0, 68.), (2, 120.), (4, 172.)] {
        let mut points = p.curves[index].segments.iter().flat_map(|segment| &segment.points);
        assert!(points.clone().count() >= 73);
        assert!(points.all(|pt| (pt.x - x).abs() < 1e-8));
    }
    for curve in &p.curves {
        assert!(curve.segments.iter().all(|s| s.points.windows(2).all(|ab| ab[0].distance(ab[1]) < 10.)));
    }
}

#[test]
fn markers_and_both_decal_types_share_exact_opacity_boundaries() {
    let base = sheet(0., 1., 7);
    let host = base.mesh.primary_chart().unwrap();
    let assets = [decal(host, &vector(), RECT), decal(host, &raster(), RECT)];
    for a in [0., 0.1, 0.5, 0.95, 0.9989, 0.999, 0.9991, 1.] {
        let mut s = scene(vec![sheet(1., a, 11)], assets.to_vec());
        s.markers_3d.push(Marker3D {
            position: P::ZERO,
            asset: vector(),
            width_pt: 3.,
            height_pt: 3.,
            color: None,
            depth_test: true,
        });
        let p = s.render_2d(VP).unwrap();
        if a == 1. {
            assert!(p.paint.is_empty());
            continue;
        }
        assert_eq!(p.paint.len(), 3);
        assert!(p.paint.iter().all(|part| part.before == if a == 0. { 2 } else { 1 }));
        let items = [UVItem::Decal(assets[0].clone()), UVItem::Decal(assets[1].clone())];
        let seen = unwrap_items(host, &items, VP, Some(view(&s))).unwrap();
        if a > 0. {
            assert_eq!(seen.paint[0].opacity, 1. - a);
        }
    }
}

#[test]
fn chart_rejects_wrong_transform_and_untraceable_decal() {
    let base = sheet(0., 1., 7);
    let host = base.mesh.primary_chart().unwrap();
    let mut d = decal(host, &vector(), RECT);
    let shifted = host.with_transform(glam::DMat4::from_translation(P::X)).unwrap();
    let result = unwrap_items(&shifted, &[UVItem::Decal(d.clone())], VP, None);
    assert_eq!(result.unwrap_err(), "HOST_MISMATCH");
    let WrappedAsset3D::Polys(shapes) = &mut Arc::make_mut(&mut d).asset else { panic!() };
    shapes[0].uv_vertices.clear();
    assert_eq!(unwrap_items(host, &[UVItem::Decal(d)], VP, None).unwrap_err(), "MISSING_UV");
}

fn assert_pole_outline(m: SceneMesh, tip: P) {
    let mut s = scene(vec![m], vec![]);
    let eye = P::new(4., -5., 2.17);
    let target = P::Z * 1.07;
    for cam in [CameraSpec::orthographic(eye, target, 1.5), CameraSpec::perspective(eye, target, 34.)] {
        s.camera = cam;
        let apex = cam.project_point(tip, VP).unwrap().0;
        let panel = s.render_2d(VP).unwrap();
        let outline = &panel.meshes[0].smooth_silhouettes;
        let hits = outline.iter().flat_map(|b| [b.p0, b.p3]).filter(|p| p.distance(apex) < 1e-6).count();
        assert_eq!(hits, 2, "both outline generators must meet at the apex, eye={cam:?}");
    }
}

#[test]
fn smooth_cone_and_marker_outlines_meet_at_the_true_pole() {
    let tip = P::Z * 2.;
    let marker = markers::build_curve_cone_mesh(tip, P::Z, 0.1, 0.42, ColorRgba::rgb(1., 0.9, 0.)).unwrap();
    for n in [8, 24, 48, 96] {
        let mut obj = marker.clone();
        obj.material.crease_angle_deg = 5.;
        obj.mesh = build_cone(ConeSpec {
            center: P::ZERO,
            r_bottom: 1.,
            r_top: 0.,
            height: 2.,
            u_segs: n,
            v_segs: 3,
            capped: true,
            apex_eps_ratio: 0.,
        });
        assert_pole_outline(obj.clone(), tip);
        obj.mesh = build_revolve(&[(1., 0.), (0., 2.)], (-std::f64::consts::PI, std::f64::consts::PI), n).unwrap();
        assert_pole_outline(obj.clone(), tip);
        let ring = (0..=n)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / n as f64;
                P::new(angle.cos(), angle.sin(), 0.)
            })
            .collect::<Vec<_>>();
        obj.mesh = sweep_profile(&ring, &Profile2D::Open { points: vec![[-1., -2.], [0., 0.]] }, Default::default());
        assert_pole_outline(obj.clone(), tip);
        obj.mesh = build_loft(&[ring, vec![tip]], n, 3, true, false).unwrap();
        assert_pole_outline(obj, tip);
    }
    for direction in [P::X, P::Y, P::Z] {
        let head = markers::build_curve_cone_mesh(tip, direction, 0.10, 0.42, marker.material.base_color).unwrap();
        assert_pole_outline(head, tip);
    }
}

#[test]
fn curve_on_an_intersection_is_not_layered_behind_its_own_support() {
    let mut s = scene(vec![sheet(0.002, 0.5, 1), sheet(1., 0.4, 2)], vec![]);
    let mut c = line(vec![-P::X * 0.75, P::X * 0.75]);
    c.hidden_stroke = Some(StrokeStyle::dashed(ColorRgba::rgb(1., 0., 0.), 1., 3., 2.));
    s.curves.push(c);
    let panel = s.render_2d(VP).unwrap();
    assert_eq!(panel.paint.len(), 1);
    assert_eq!(panel.paint[0].before, 3);
}

#[test]
fn uv_curve_splits_at_occluder_edges_without_scene_curves() {
    let host = sheet(0., 1., 1).mesh.primary_chart().unwrap().clone();
    let mut blocker = sheet(1., 1., 2);
    blocker.mesh = blocker.mesh.scale(P::new(0.25, 1., 1.)).expect("scale");
    let s = scene(vec![blocker], vec![]);
    let items = [UVItem::Curve(line(vec![-P::X, P::X]))];
    let panel = unwrap_items(&host, &items, VP, Some(view(&s))).unwrap();
    assert_eq!(panel.curves.len(), 1);
    let segments = &panel.curves[0].segments;
    assert_eq!(segments.len(), 2);
    let gap = segments[1].points[0].x - segments[0].points.last().unwrap().x;
    assert!((gap - (VP.0 - 32.) * 0.25).abs() < 1e-6);
}

#[test]
fn faceted_lighting_ignores_smooth_corner_normals() {
    let mut base = sheet(0., 1., 1);
    for v in &mut base.mesh.vertices {
        v.normal = (P::Z + P::X * v.pos.x).normalize();
    }
    let panel = scene(vec![base], vec![]).render_2d(VP).unwrap();
    let tris = &panel.meshes[0].front_tris;
    assert_eq!(tris.len(), 2);
    assert_eq!(tris[0].color.r, tris[1].color.r);
}

#[test]
fn lifted_print_tracks_host_side_but_respects_other_walls() {
    let base = sheet(0., 1., 1);
    for asset in [vector(), raster()] {
        for lift in [0., 0.015] {
            let decal = wrap_asset_onto_host(
                base.mesh.primary_chart().unwrap(),
                RECT,
                WrapSpec { wrap_lift: lift, ..Default::default() },
                &asset,
                WrapStyle { back: Some(0.7), ..Default::default() },
            )
            .unwrap();
            let mut s = scene(vec![base.clone()], vec![decal.into()]);
            assert!(!s.render_2d(VP).unwrap().paint.is_empty());
            s.camera = CameraSpec::orthographic(-P::Z * 6., P::ZERO, 2.);
            assert!(!s.render_2d(VP).unwrap().paint.is_empty());
            s.meshes.push(sheet(-0.5, 1., 2));
            assert!(s.render_2d(VP).unwrap().paint.is_empty());
        }
    }
}

#[test]
fn long_edges_cross_multiple_thin_occluders_without_curves() {
    let mut base = sheet(0., 1., 1);
    base.silhouette_stroke = Some(StrokeStyle::solid(ColorRgba::rgb(0., 1., 0.), 1.));
    base.hidden_silhouette_stroke = base.silhouette_stroke.clone();
    let mut meshes = vec![base];
    for x in [-0.5, 0.5] {
        let mut blocker = sheet(0.001, 1., meshes.len() as u64 + 1);
        for v in &mut blocker.mesh.vertices {
            v.pos.x = v.pos.x * 0.1 + x;
            v.pos.y *= 1.5;
        }
        meshes.push(blocker);
    }
    let panel = scene(meshes, vec![]).render_2d(VP).unwrap();
    let back = panel.meshes.iter().find(|m| m.silhouette_stroke.is_some()).unwrap();
    let length = |paths: &[CubicBezier2D]| paths.iter().map(|p| p.p0.distance(p.p3)).sum::<f64>();
    assert!((length(&back.hidden_smooth_silhouettes) - 40.).abs() < 1e-6);
    assert!((length(&back.smooth_silhouettes) - 360.).abs() < 1e-6);
}

#[test]
fn engineering_overlay_is_opt_in_and_painted_before_foreground_strokes() {
    for alpha in [0., 0.5, 1.] {
        let mut s = scene(vec![sheet(1., alpha, 1)], vec![]);
        let mut axis = line(vec![-P::X * 0.5, P::X * 0.5]);
        axis.engineering_lines = true;
        s.curves = vec![line(vec![P::Z * 2., P::Z * 2. + P::Y]), axis];
        let panel = s.render_2d(VP).unwrap();
        assert_eq!(panel.curves.len(), 2);
        assert!(panel.curves.iter().all(|c| c.segments.iter().all(|seg| seg.visible)));
        if alpha > 0. {
            assert_eq!(panel.curves[0].visible_stroke.width_pt, 0.5);
            assert_eq!(panel.paint[0].before, if alpha == 1. { 2 } else { 1 });
        }
        s.curves[1].hidden_stroke = None;
        let panel = s.render_2d(VP).unwrap();
        let painted = panel.curves.iter().filter(|c| c.segments.iter().any(|s| s.visible)).count();
        assert_eq!(painted, if alpha == 0. { 2 } else { 1 });
    }
}

#[test]
fn parameter_grid_back_color_and_fog_are_independent() {
    let mut base = sheet(0., 0.5, 1);
    let pen = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 0.);
    base.material.mesh_edge = Some(MeshEdge::ParameterGrid(pen));
    base.material.back_color = Some(ColorRgba::new(0., 1., 0., 0.5));
    let mut s = scene(vec![base], vec![]);
    assert_eq!(s.render_2d(VP).unwrap().meshes[0].front_mesh_edges.len(), 4);
    s.camera = CameraSpec::orthographic(-P::Z * 6., P::ZERO, 2.);
    let panel = s.render_2d(VP).unwrap();
    let back = panel.meshes[0].back_tris[0].color;
    assert!(back.g > 0. && back.r == 0.);
    let fog = FogSpec::Linear { color: ColorRgba::rgb(1., 1., 1.), start: 1., end: 5. };
    for shading in [ShadingMode::Faceted, ShadingMode::Gouraud] {
        s.meshes[0].material.shading = shading;
        let panel = s.render_with(VP, RenderSpec { fog: Some(fog), ..Default::default() }).unwrap();
        let col = panel.meshes[0].back_tris[0].vertex_colors[0];
        assert_eq!([col.r, col.g, col.b, col.a], [1., 1., 1., 0.5]);
    }
}

#[test]
fn grid_provenance_survives_reflection_and_excludes_caps() {
    let mut m = sheet(0., 1., 23);
    let pen = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.);
    m.material.mesh_edge = Some(MeshEdge::ParameterGrid(pen));
    m.mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 3,
        v_count: 3,
        u_range: (0., 1.),
        v_range: (0., 1.),
        points: (0..9).map(|i| [(i % 3) as f64 - 1., (i / 3) as f64 - 1., 0.]).collect(),
        normals: vec![[0., 0., 1.]; 9],
        u_periodic: false,
        v_periodic: false,
    })
    .scale(P::new(-1., 1., 1.))
    .expect("scale");
    let panel = scene(vec![m], vec![]).render_2d(VP).unwrap();
    let edges = &panel.meshes[0].front_mesh_edges;
    assert_eq!(edges.len(), 12);
    assert!(edges.iter().all(|e| e.a.x == e.b.x || e.a.y == e.b.y));
    let cyl = TriMesh3D::cylinder(CylinderSpec {
        center: P::ZERO,
        radius: 1.,
        z_min: -1.,
        z_max: 1.,
        u_segs: 24,
        v_segs: 2,
        capped: true,
    });
    let masks = cyl.grid_edges.unwrap();
    assert_eq!(masks.len(), cyl.indices.len());
    assert!(masks.iter().rev().take(48).all(|&mask| mask == 0));
}

fn sample_ink(panel: &RenderedScene2D, q: V) -> Vec<u64> {
    let mut hits = Vec::new();
    for mesh in &panel.meshes {
        let contains = |t: &ProjectedTri2D| {
            let [a, b, c] = t.p;
            let area = (b - a).perp_dot(c - a);
            let u = (q - a).perp_dot(c - a) / area;
            let v = (b - a).perp_dot(q - a) / area;
            u >= 0. && v >= 0. && u + v <= 1.
        };
        if mesh.front_tris.iter().any(contains) {
            hits.push(mesh.surface_ids[0].0);
        }
    }
    hits
}

// Compare the actual paint order against independent ray/plane intersections.
fn verify_planes(perspective: bool, alpha: f32, reverse: bool) {
    let slopes: Vec<_> = (0..6).map(|i| V::from_angle(i as f64 * 1.047) * 0.42).collect();
    let mut meshes: Vec<_> = slopes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut m = sheet(0., alpha, i as u64);
            for v in &mut m.mesh.vertices {
                v.pos.z = s.dot(v.pos.truncate());
                v.normal = (-*s).extend(1.).normalize();
            }
            m
        })
        .collect();
    let sheet_ids: Vec<u64> = meshes.iter().map(|m| m.mesh.surface_ids()[0].0).collect();
    if reverse {
        meshes.reverse();
    }
    let mut scene = scene(meshes, vec![]);
    if perspective {
        scene.camera = CameraSpec::perspective(P::Z * 6., P::ZERO, 45.);
    }
    let panel = scene.render_2d(VP).unwrap();
    let mut seed = 739u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX) - 0.5
    };
    for _ in 0..128 {
        let xy = V::new(random(), random()) * 1.4;
        let (q, _) = scene.camera.project_point(xy.extend(0.), VP).unwrap();
        let mut order: Vec<_> = (0..6usize).collect();
        let depth = |i: usize| slopes[i].dot(xy);
        order.sort_by(|&i, &j| depth(i).total_cmp(&depth(j)));
        let expected: Vec<u64> = order.into_iter().map(|i| sheet_ids[i]).collect();
        let hits = sample_ink(&panel, q);
        if alpha == 1. {
            assert_eq!(hits.last(), expected.last(), "{xy:?}");
        } else {
            assert_eq!(hits, expected, "{xy:?}");
        }
    }
}

#[test]
fn six_crossing_sheets_match_local_depth() {
    for perspective in [false, true] {
        for alpha in [1., 0.5] {
            for reverse in [false, true] {
                verify_planes(perspective, alpha, reverse);
            }
        }
    }
}

#[test]
fn grid_edges_follow_their_intersecting_sheet_fragments() {
    verify_grid_fragments(1.);
    verify_grid_fragments(0.5);
}

fn verify_grid_fragments(alpha: f32) {
    let mut grid = sheet(0., alpha, 1);
    let pen = StrokeStyle::solid(ColorRgba::rgb(0., 0., 0.), 1.);
    grid.material.mesh_edge = Some(MeshEdge::ParameterGrid(pen));
    let mut blocker = sheet(0., alpha, 2);
    for v in &mut blocker.mesh.vertices {
        v.pos.z = v.pos.x * 0.5;
    }
    let panel = scene(vec![grid, blocker], vec![]).render_2d(VP).unwrap();
    let mid = VP.0 / 2.;
    let mut groups = Vec::new();
    for mesh in &panel.meshes {
        if mesh.material.mesh_edge.is_none() || mesh.front_mesh_edges.is_empty() {
            continue;
        }
        let left = mesh.front_tris.iter().all(|t| t.p.iter().all(|p| p.x <= mid + 0.001));
        for e in &mesh.front_mesh_edges {
            let side = if left { -1. } else { 1. };
            assert!((e.a.x - mid) * side >= -0.001 && (e.b.x - mid) * side >= -0.001);
            assert!((e.a.x - mid).abs().max((e.b.x - mid).abs()) > 1.);
        }
        let length: f64 = mesh.front_mesh_edges.iter().map(|e| e.a.distance(e.b)).sum();
        groups.push((left, length.round() as usize));
    }
    let expected = if alpha == 1. { vec![(true, 200)] } else { vec![(false, 200), (true, 200)] };
    assert_eq!(groups, expected);
}

#[test]
fn a_small_opaque_cone_occludes_both_solid_and_engineering_ink() {
    let mut arrow = line(vec![P::Y, P::ZERO]);
    arrow.markers.push(markers::CurveMarker {
        position: 1.,
        kind: markers::MarkerKind::Cone3D {
            radius: 0.006,
            length: 0.25,
            color: ColorRgba::rgb(0., 0., 0.),
            align: Default::default(),
        },
    });
    for engineering in [false, true] {
        let mut s = scene(vec![], vec![]);
        let mut axis = line(vec![-P::Y, P::Y * 0.5]);
        axis.engineering_lines = engineering;
        axis.visible_stroke.width_pt = 2.;
        s.curves = vec![axis, arrow.clone()];
        let panel = s.render_2d(VP).unwrap();
        let axis = panel.curves.iter().find(|c| c.visible_stroke.width_pt == 2.).unwrap();
        assert!(axis.segments.iter().any(|seg| seg.visible));
        for seg in panel.curves.iter().flat_map(|c| &c.segments).filter(|s| s.visible) {
            assert!(seg.points.windows(2).all(|p| ((p[0].y + p[1].y) * 0.5 - 106.25).abs() >= 6.24));
        }
    }
}

#[test]
fn saddle_bands_reach_the_front_and_back_boundary_without_lift() {
    let mut surf = sheet(0., 0.3, 9);
    let coord = |i: usize| i as f64 / 12. - 1.;
    let points = (0..625)
        .map(|i| {
            let (x, y) = (coord(i % 25), coord(i / 25));
            [x, y, x * y]
        })
        .collect::<Vec<_>>();
    let normals = points.iter().map(|&[x, y, _]| P::new(-y, -x, 1.).normalize().to_array()).collect();
    surf.mesh = TriMesh3D::from_param_grid(ParamSurfaceGrid {
        u_count: 25,
        v_count: 25,
        u_range: (-1., 1.),
        v_range: (-1., 1.),
        points,
        normals,
        u_periodic: false,
        v_periodic: false,
    });
    let host = surf.mesh.primary_chart().unwrap();
    let mut asset = vector();
    if let Asset2D::Vector { shapes, .. } = &mut asset {
        shapes.truncate(1);
    }
    let band = |(u_min, u_max, v_min, v_max)| {
        wrap_asset_onto_host(
            host,
            UVRect { u_min, u_max, v_min, v_max },
            WrapSpec { wrap_lift: 0., ..Default::default() },
            &asset,
            WrapStyle { back: Some(1.), ..Default::default() },
        )
        .unwrap()
        .into()
    };
    let decals =
        [(-1., -0.92, -1., 1.), (0.92, 1., -1., 1.), (-0.92, 0.92, -1., -0.92), (-0.92, 0.92, 0.92, 1.)].map(band);
    let mut s = scene(vec![surf], decals.to_vec());
    s.camera = CameraSpec::perspective(P::new(0.88, -4.85, 1.72), P::new(0., 0., -0.05), 32.);
    let vp = (155. * 72. / 25.4, 175. * 72. / 25.4);
    let panel = s.render_2d(vp).unwrap();
    for x in [-1., 1.] {
        let q = s.camera.project_point(P::new(x, 0., 0.), vp).unwrap().0;
        let dist = panel
            .wrapped_polys
            .iter()
            .flat_map(|p| &p.contours)
            .map(|ring| {
                ring.iter()
                    .zip(ring.iter().cycle().skip(1))
                    .map(|(&a, &b)| {
                        let d = b - a;
                        (q - a - d * ((q - a).dot(d) / d.length_squared()).clamp(0., 1.)).length()
                    })
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(f64::INFINITY, f64::min);
        assert!(dist < 0.01, "x={x} dist={dist}");
    }
}

fn screen_tip(notch: f64, position: f64) -> CurveMarker {
    let shape = VectorShape2D {
        exterior: vec![[0., 0.], [1., 0.5], [0., 1.], [notch, 0.5]],
        holes: vec![],
        fill: Some(ColorRgba::rgb(0., 0., 0.)),
        stroke: None,
    };
    let asset = Asset2D::Vector { width_pt: 10., height_pt: 7., shapes: vec![shape] };
    CurveMarker {
        position,
        kind: MarkerKind::ScreenAsset { tip: true, asset, width_pt: 10., height_pt: 7., color: None },
    }
}

#[test]
fn screen_arrows_stop_at_the_notch_in_physical_units() {
    let mut s = scene(vec![], vec![]);
    let mut shaft = line(vec![-P::X, P::ZERO, P::new(1., 0., 2.)]);
    shaft.markers = vec![screen_tip(0.2, 0.), screen_tip(0.6, 1.)];
    shaft.vertex_colors =
        Some(vec![ColorRgba::rgb(1., 0., 0.), ColorRgba::rgb(0., 1., 0.), ColorRgba::rgb(0., 0., 1.)]);
    s.curves.push(shaft);
    for cam in [s.camera, CameraSpec::perspective(P::Z * 6., P::ZERO, 45.)] {
        s.camera = cam;
        let panel = s.render_2d(VP).unwrap();
        let seg = &panel.curves[0].segments[0];
        let first = cam.project_point(-P::X, VP).unwrap().0;
        let last = cam.project_point(P::new(1., 0., 2.), VP).unwrap().0;
        assert!((seg.points[0].distance(first) - 8.).abs() < 0.001);
        assert!((seg.points.last().unwrap().distance(last) - 4.).abs() < 0.001);
        assert_eq!(seg.colors.as_ref().unwrap().len(), seg.points.len());
        assert_eq!(panel.wrapped_polys.len(), 2);
    }
    s.curves[0].points = vec![P::ZERO, P::X * 0.04];
    s.curves[0].vertex_colors = None;
    s.curves[0].markers = vec![screen_tip(0.2, 1.)];
    let short = s.render_2d(VP).unwrap();
    assert!(short.curves.is_empty());
    assert_eq!(short.wrapped_polys.len(), 1);
}

#[test]
fn decal_clips_to_surviving_host_surface_after_boolean_cut() {
    let sphere = TriMesh3D::sphere(SphereSpec { center: P::ZERO, radius: 1.5, u_segs: 32, v_segs: 20 });
    let cutter = TriMesh3D::sphere(SphereSpec { center: P::new(0.0, 0.0, 1.35), radius: 0.9, u_segs: 24, v_segs: 16 });
    let cut = boolean_meshes(BoolOp::Difference, &sphere, &cutter).expect("boolean difference");
    let decal = wrap_asset_onto_host(
        sphere.primary_chart().unwrap(),
        UVRect { u_min: -1.5, u_max: 1.5, v_min: 0.1, v_max: 1.4 },
        WrapSpec { wrap_lift: 0.015, max_subdiv_step: 0.08 },
        &vector(),
        WrapStyle { back: None, ..Default::default() },
    )
    .unwrap();
    let mut node = sheet(0., 1., 1);
    node.mesh = cut;
    let mut s = scene(vec![node], vec![decal.into()]);
    s.camera = CameraSpec::perspective(P::new(0.0, 0.0, 6.0), P::ZERO, 35.0);
    let panel = s.render_2d(VP).unwrap();
    assert!(!panel.wrapped_polys.is_empty(), "surviving sphere region must still carry its decal");
    let center = s.camera.project_point(P::new(0.0, 0.0, 1.5), VP).unwrap().0;
    let probe =
        region_ring(&[V::new(-10., -10.), V::new(10., -10.), V::new(10., 10.), V::new(-10., 10.)].map(|v| v + center));
    let mut retained = 0.;
    for poly in &panel.wrapped_polys {
        let mut filled = Region2Data::empty();
        for contour in &poly.contours {
            filled = region_bool(RegionOp::Xor, &filled, &region_ring(contour));
        }
        retained += filled.signed_area().abs();
        assert!(region_bool(RegionOp::Intersect, &filled, &probe).is_empty());
    }
    assert!(retained > 1.);
    assert!(
        panel.wrapped_polys.iter().all(|poly| { poly.contours.iter().flatten().all(|pt| pt.distance(center) > 20.0) }),
        "decal must not float over the cut-away cavity where the host sphere was removed"
    );
}

fn region_ring(ring: &[V]) -> Region2Data {
    Region2Data {
        components: vec![ProfileRegion { outer: ring.iter().map(|v| v.to_array()).collect(), holes: vec![] }],
    }
}
