use glam::{DVec2 as V, DVec3 as P};
use mathdraw_core::*;
use std::sync::Arc;

const VP: (f64, f64) = (240., 200.);
const RECT: UVRect = UVRect { u_min: 0., u_max: 1., v_min: 0., v_max: 1. };
fn sheet(z: f64, alpha: f32, id: u64) -> SceneMesh {
    let mesh = TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count: 2,
            v_count: 2,
            u_range: (0., 1.),
            v_range: (0., 1.),
            points: vec![[-1., -1., z], [1., -1., z], [-1., 1., z], [1., 1., z]],
            normals: vec![[0., 0., 1.]; 4],
            u_periodic: false,
            v_periodic: false,
        },
        id,
    );
    let material = MaterialSpec {
        base_color: ColorRgba::new(1., 0., 0., alpha),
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
        image: RasterImage2D { width: 2, height: 1, rgba: vec![0, 0, 255, 0, 255, 0, 0, 128] },
    }
}
fn decal(host: &ParametricHost, asset: &Asset2D, rect: UVRect) -> Arc<Decal> {
    wrap_asset_onto_host(host, rect, Default::default(), asset, WrapStyle { opacity: 0.4, ..Default::default() }).into()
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
        markers: vec![],
        vertex_colors: None,
    }
}

#[test]
fn alpha_endpoints_and_curve_policies() {
    for a in [0., 0.1, 0.5, 0.95, 0.9989, 0.999, 0.9991, 1.] {
        let mut s = scene(vec![sheet(1., a, 1)], vec![]);
        s.curves.push(line(vec![-P::X * 0.5, P::X * 0.5]));
        let hidden = s.render_2d(VP);
        let solid =
            s.render_with(VP, RenderOptions { curve_visibility: LineVisibility::OpaqueOnly, ..Default::default() });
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
    let host = base.mesh.host.as_ref().unwrap();
    let a = decal(host, &vector(), RECT);
    let b = decal(host, &raster(), RECT);
    let items = [UVItem::Decal(a.clone()), UVItem::Decal(b.clone())];
    let s = scene(vec![sheet(1., 0.5, 9), sheet(2., 0.5, 2)], vec![a, b]);
    let render = s.render_2d(VP);
    assert_eq!(render.paint.len(), 2);
    assert!(render.paint.iter().all(|p| p.before == 2 && p.opacity == 0.4));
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
    let host = base.mesh.host.as_ref().unwrap();
    let d = decal(host, &vector(), RECT);
    let items = [UVItem::Decal(d.clone())];
    let mut wall = sheet(1., 1., 2);
    wall.mesh = wall.mesh.translate(P::X);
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
    assert_eq!(unwrap_items(other.mesh.host.as_ref().unwrap(), &items, VP, None).unwrap_err(), "HOST_MISMATCH");
}

#[test]
fn periodic_seam_is_split_for_vector_raster_and_colored_curve() {
    let host = ParametricHost::cylinder(1, [0.; 3], 1., (-1., 1.));
    let rect = UVRect { u_min: 2.8, u_max: 3.4, v_min: -0.6, v_max: 0.6 };
    let mut c = line(vec![host.eval_uv(2.9, 0.).0, host.eval_uv(-2.9, 0.).0]);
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
    let host = base.mesh.host.as_ref().unwrap();
    let style = WrapStyle { opacity: 0.4, back: Some(0.5), tint: Some(ColorRgba::new(0., 1., 0., 0.5)) };
    let d = wrap_asset_onto_host(host, RECT, Default::default(), &vector(), style);
    let mut s = scene(vec![], vec![d.into()]);
    s.camera = CameraSpec::orthographic(-P::Z * 6., P::ZERO, 2.);
    let back = s.render_2d(VP);
    assert_eq!(back.paint[0].opacity, 0.1);
    assert_eq!(back.wrapped_polys[0].color.a, 0.5);
    assert_eq!(back.wrapped_polys[0].color.g, 1.);
    assert!(!back.wrapped_polys[0].front_facing);
    s.meshes.push(sheet(-1., 1., 8));
    assert!(s.render_2d(VP).paint.is_empty());
}

#[test]
fn noncoplanar_decals_use_depth_and_coplanar_decals_keep_order() {
    for dz in [0., 1.] {
        let a = sheet(0., 1., 3);
        let b = sheet(dz, 1., 4);
        let far = decal(a.mesh.host.as_ref().unwrap(), &vector(), RECT);
        let near = decal(b.mesh.host.as_ref().unwrap(), &raster(), RECT);
        let mut s = scene(vec![], vec![near, far]);
        let p = s.render_2d(VP);
        assert_eq!(matches!(p.paint[0].ink, Ink::Raster(_)), dz == 0.);
        s.decals.reverse();
        assert!(matches!(s.render_2d(VP).paint[0].ink, Ink::Polys(_)));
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
        cover.mesh = cover.mesh.scale(P::splat(1.2));
        let mut s = scene(vec![base, cover], vec![]);
        let count = |p: &RenderedScene2D| p.meshes.iter().map(|m| m.smooth_silhouettes.len()).sum::<usize>();
        let before = count(&s.render_2d(VP));
        assert!(before > 0);
        s.meshes[0].hidden_silhouette_stroke = Some(style);
        assert_eq!(count(&s.render_2d(VP)), before);
        let hidden =
            s.render_with(VP, RenderOptions { outline_visibility: LineVisibility::HiddenLine, ..Default::default() });
        assert_eq!(count(&hidden), 0);
        assert!(hidden.meshes.iter().any(|m| !m.hidden_smooth_silhouettes.is_empty()));
    }
}

#[test]
fn ambiguous_curve_uv_reports_poles_and_folded_cells() {
    let sphere = ParametricHost::sphere(2, [0.; 3], 1.);
    let curve = [UVItem::Curve(line(vec![P::Z, P::X]))];
    assert_eq!(unwrap_items(&sphere, &curve, VP, None).unwrap_err(), "AMBIGUOUS_UV");
    let host = TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count: 3,
            v_count: 2,
            u_range: (0., 2.),
            v_range: (0., 1.),
            points: vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [0., 1., 0.]],
            normals: vec![[0., 0., 1.]; 6],
            u_periodic: false,
            v_periodic: false,
        },
        9,
    )
    .host
    .unwrap();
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
    let host = TriMesh3D::from_param_grid(
        ParamSurfaceGrid {
            u_count: 61,
            v_count: 37,
            u_range: (-PI, PI),
            v_range: (-PI, PI),
            points,
            normals: vec![],
            u_periodic: true,
            v_periodic: true,
        },
        8,
    )
    .host
    .unwrap();
    assert!(host.eval_uv(PI + 0.17, -PI - 0.2).0.distance(host.eval_uv(-PI + 0.17, PI - 0.2).0) < 1e-8);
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
    let host = base.mesh.host.as_ref().unwrap();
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
        let p = s.render_2d(VP);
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
    let host = base.mesh.host.as_ref().unwrap();
    let mut d = decal(host, &vector(), RECT);
    let shifted = host.with_transform(glam::DMat4::from_translation(P::X));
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
        let panel = s.render_2d(VP);
        let outline = &panel.meshes[0].smooth_silhouettes;
        let hits = outline.iter().flat_map(|b| [b.p0, b.p3]).filter(|p| p.distance(apex) < 1e-6).count();
        assert_eq!(hits, 2, "both outline generators must meet at the apex, eye={cam:?}");
    }
}

#[test]
fn smooth_cone_and_marker_outlines_meet_at_the_true_pole() {
    let tip = P::Z * 2.;
    let marker = markers::build_curve_cone_mesh(tip, P::Z, 0.1, 0.42, ColorRgba::rgb(1., 0.9, 0.));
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
        let head = markers::build_curve_cone_mesh(tip, direction, 0.10, 0.42, marker.material.base_color);
        assert_pole_outline(head, tip);
    }
}

#[test]
fn curve_on_an_intersection_is_not_layered_behind_its_own_support() {
    let mut s = scene(vec![sheet(0.002, 0.5, 1), sheet(1., 0.4, 2)], vec![]);
    let mut c = line(vec![-P::X * 0.75, P::X * 0.75]);
    c.hidden_stroke = Some(StrokeStyle::dashed(ColorRgba::rgb(1., 0., 0.), 1., 3., 2.));
    s.curves.push(c);
    let panel = s.render_2d(VP);
    assert_eq!(panel.paint.len(), 1);
    assert_eq!(panel.paint[0].before, 3);
}

#[test]
fn uv_curve_splits_at_occluder_edges_without_scene_curves() {
    let host = sheet(0., 1., 1).mesh.host.unwrap();
    let mut blocker = sheet(1., 1., 2);
    blocker.mesh = blocker.mesh.scale(P::new(0.25, 1., 1.));
    let s = scene(vec![blocker], vec![]);
    let items = [UVItem::Curve(line(vec![-P::X, P::X]))];
    let panel = unwrap_items(&host, &items, VP, Some(view(&s))).unwrap();
    assert_eq!(panel.curves.len(), 1);
    let segments = &panel.curves[0].segments;
    assert_eq!(segments.len(), 2);
    let gap = segments[1].points[0].x - segments[0].points.last().unwrap().x;
    assert!((gap - (VP.0 - 32.) * 0.25).abs() < 1e-6);
}
