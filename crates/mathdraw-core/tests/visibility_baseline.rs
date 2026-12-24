//! Stage A1 minimal visibility ground-truth regression tests with an
//! independent brute-force point-sampling reference evaluator.
use glam::{DVec2, DVec3};
use mathdraw_core::scene::{ProjectedMesh2D, ProjectedTri2D, RenderedScene2D, Scene3D, SceneMesh};
use mathdraw_core::solids::build_polyhedron;
use mathdraw_core::MeshEdge;
use mathdraw_core::{
    CameraSpec, ColorRgba, LightingSpec, MaterialSpec, RenderSpec, ShadingMode, StrokeStyle, TransparencyMode,
    TuningSpec,
};

fn solid_mat(r: f32, g: f32, b: f32, a: f32, shading: ShadingMode) -> MaterialSpec {
    MaterialSpec {
        base_color: ColorRgba::new(r, g, b, a),
        back_color: None,
        specular: 0.0,
        shininess: 16.0,
        crease_angle_deg: 30.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading,
    }
}

fn empty_scene(cam: CameraSpec) -> Scene3D {
    Scene3D {
        meshes: Vec::new(),
        curves: Vec::new(),
        decals: Vec::new(),
        labels: Vec::new(),
        markers_3d: Vec::new(),
        overlays_2d: Vec::new(),
        lighting: LightingSpec::default(),
        camera: cam,
        tuning: TuningSpec::default(),
    }
}

fn add_quad_mesh(scene: &mut Scene3D, pts: [DVec3; 4], mat: MaterialSpec) {
    let mesh = build_polyhedron(&pts, &[vec![0, 1, 2, 3]]).unwrap();
    scene.meshes.push(SceneMesh { mesh, material: mat, silhouette_stroke: None, hidden_silhouette_stroke: None });
}

fn add_two_quad_mesh(scene: &mut Scene3D, q1: [DVec3; 4], q2: [DVec3; 4], mat: MaterialSpec) {
    let verts = [q1[0], q1[1], q1[2], q1[3], q2[0], q2[1], q2[2], q2[3]];
    let mesh = build_polyhedron(&verts, &[vec![0, 1, 2, 3], vec![4, 5, 6, 7]]).unwrap();
    scene.meshes.push(SceneMesh { mesh, material: mat, silhouette_stroke: None, hidden_silhouette_stroke: None });
}

fn bary_2d(p: DVec2, tri: [DVec2; 3]) -> Option<DVec3> {
    let area = (tri[1] - tri[0]).perp_dot(tri[2] - tri[0]);
    if area.abs() < 1e-12 {
        return None;
    }
    let v = p - tri[0];
    let b = v.perp_dot(tri[2] - tri[0]) / area;
    let c = (tri[1] - tri[0]).perp_dot(v) / area;
    let a = 1.0 - b - c;
    if a >= -1e-6 && b >= -1e-6 && c >= -1e-6 {
        Some(DVec3::new(a, b, c))
    } else {
        None
    }
}

/// Independent reference evaluator: inspects all rendered triangles ignoring
/// painter order and picks the nearest triangle at `pt` by interpolated depth_key.
fn color_tag(c: ColorRgba) -> (u8, u8, u8) {
    ((c.r * 10.0).round() as u8, (c.g * 10.0).round() as u8, (c.b * 10.0).round() as u8)
}

fn reference_front_color(rendered: &RenderedScene2D, pt: DVec2) -> Option<((u8, u8, u8), f64)> {
    let mut best: Option<((u8, u8, u8), f64)> = None;
    for m in &rendered.meshes {
        for tri in m.back_tris.iter().chain(&m.front_tris) {
            let Some(w) = bary_2d(pt, tri.p) else { continue };
            let dk = w.dot(tri.depth_key);
            if best.is_none_or(|(_, bdk)| dk > bdk) {
                best = Some((color_tag(m.material.base_color), dk));
            }
        }
    }
    best
}

/// Painter-order evaluator: walks rendered meshes back-to-front (back_tris then front_tris)
/// and returns the last opaque triangle covering `pt`.
fn painter_front_color(rendered: &RenderedScene2D, pt: DVec2) -> Option<(u8, u8, u8)> {
    let mut top = None;
    for m in &rendered.meshes {
        if m.material.base_color.a < 1.0 {
            continue;
        }
        for tri in m.back_tris.iter().chain(&m.front_tris) {
            if bary_2d(pt, tri.p).is_some() {
                top = Some(color_tag(m.material.base_color));
            }
        }
    }
    top
}

fn all_tris_finite(meshes: &[ProjectedMesh2D]) -> bool {
    meshes.iter().all(|m| {
        m.front_tris.iter().chain(&m.back_tris).all(|t: &ProjectedTri2D| {
            t.p.iter().all(|p| p.is_finite()) && t.depth.is_finite() && t.depth_key.is_finite()
        })
    })
}

/// Scenario 1: Mesh A has a far sheet and a near sheet sandwiching Mesh B.
/// Mesh-level graph has a 2-cycle (A <-> B), but face-level graph is a DAG.
#[test]
fn a1_mesh_cycle_face_dag_sandwich() {
    let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 3.0);
    let mut scene = empty_scene(cam);
    // Mesh 0 (A): far quad at z = -2 covering x in [-2, 0.5], near quad at z = +2 covering x in [0.5, 2]
    let a_far = [
        DVec3::new(-2.0, -1.0, -2.0),
        DVec3::new(0.5, -1.0, -2.0),
        DVec3::new(0.5, 1.0, -2.0),
        DVec3::new(-2.0, 1.0, -2.0),
    ];
    let a_near =
        [DVec3::new(0.5, -1.0, 2.0), DVec3::new(2.0, -1.0, 2.0), DVec3::new(2.0, 1.0, 2.0), DVec3::new(0.5, 1.0, 2.0)];
    add_two_quad_mesh(&mut scene, a_far, a_near, solid_mat(0.8, 0.2, 0.2, 1.0, ShadingMode::Faceted));
    // Mesh 1 (B): middle quad at z = 0 spanning x in [-1.5, 1.5]
    let b_mid = [
        DVec3::new(-1.5, -0.8, 0.0),
        DVec3::new(1.5, -0.8, 0.0),
        DVec3::new(1.5, 0.8, 0.0),
        DVec3::new(-1.5, 0.8, 0.0),
    ];
    add_quad_mesh(&mut scene, b_mid, solid_mat(0.2, 0.6, 0.8, 1.0, ShadingMode::Faceted));

    let vp = (200.0, 200.0);
    let rendered = scene.render_with(vp, RenderSpec::default()).unwrap();
    assert!(all_tris_finite(&rendered.meshes));
    // Left overlap (x < 0): B (mesh 1) is in front of A_far (mesh 0).
    let pt_left = DVec2::new(75.0, 100.0);
    assert_eq!(painter_front_color(&rendered, pt_left), Some((2, 6, 8)));
    assert_eq!(reference_front_color(&rendered, pt_left).map(|x| x.0), Some((2, 6, 8)));
    // Right overlap (x > 0.5): A_near (mesh 0) is in front of B (mesh 1).
    let pt_right = DVec2::new(135.0, 100.0);
    assert_eq!(painter_front_color(&rendered, pt_right), Some((8, 2, 2)));
    assert_eq!(reference_front_color(&rendered, pt_right).map(|x| x.0), Some((8, 2, 2)));
}

/// Scenario 2: Two intersecting opaque quads swap winner across the intersection line.
#[test]
fn a1_two_crossing_quads_swap_winner() {
    let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 2.5);
    let mut scene = empty_scene(cam);
    // Mesh 0: tilted z = +x
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-1.5, -1.0, -1.5),
            DVec3::new(1.5, -1.0, 1.5),
            DVec3::new(1.5, 1.0, 1.5),
            DVec3::new(-1.5, 1.0, -1.5),
        ],
        solid_mat(0.8, 0.2, 0.2, 1.0, ShadingMode::Faceted),
    );
    // Mesh 1: tilted z = -x
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-1.5, -1.0, 1.5),
            DVec3::new(1.5, -1.0, -1.5),
            DVec3::new(1.5, 1.0, -1.5),
            DVec3::new(-1.5, 1.0, 1.5),
        ],
        solid_mat(0.2, 0.5, 0.9, 1.0, ShadingMode::Faceted),
    );
    let vp = (200.0, 200.0);
    let rendered = scene.render_with(vp, RenderSpec::default()).unwrap();
    // At x < 0 (left of center), Mesh 1 is nearer; at x > 0 (right of center), Mesh 0 is nearer.
    let pt_left = DVec2::new(70.0, 100.0);
    let pt_right = DVec2::new(130.0, 100.0);
    assert_eq!(painter_front_color(&rendered, pt_left), Some((2, 5, 9)));
    assert_eq!(painter_front_color(&rendered, pt_right), Some((8, 2, 2)));
}

/// Scenario 3: Three disjoint sloped strips forming an A -> B -> C -> A cyclic overlap.
#[test]
fn a1_three_strip_cyclic_occlusion() {
    let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 3.0);
    let mut scene = empty_scene(cam);
    // Strip A (red): high on left (above C), low on right (below B)
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-1.5, 0.4, 1.0),
            DVec3::new(1.5, 0.4, -1.0),
            DVec3::new(1.5, 1.0, -1.0),
            DVec3::new(-1.5, 1.0, 1.0),
        ],
        solid_mat(0.9, 0.2, 0.2, 1.0, ShadingMode::Faceted),
    );
    // Strip B (green): high at top-right (above A), low at bottom (below C)
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(0.4, 1.2, 1.0),
            DVec3::new(1.1, 1.2, 1.0),
            DVec3::new(0.3, -1.2, -1.0),
            DVec3::new(-0.4, -1.2, -1.0),
        ],
        solid_mat(0.2, 0.8, 0.2, 1.0, ShadingMode::Faceted),
    );
    // Strip C (blue): high at bottom (above B), low at top-left (below A)
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-0.3, -1.2, 1.0),
            DVec3::new(0.4, -1.2, 1.0),
            DVec3::new(-0.4, 1.2, -1.0),
            DVec3::new(-1.1, 1.2, -1.0),
        ],
        solid_mat(0.2, 0.2, 0.9, 1.0, ShadingMode::Faceted),
    );
    let vp = (240.0, 240.0);
    let rendered = scene.render_with(vp, RenderSpec::default()).unwrap();
    // Map world (x, y) -> screen (120 + 40*x, 120 + 40*y) for half_height = 3.0 on 240x240.
    let to_screen = |x: f64, y: f64| DVec2::new(120.0 + 40.0 * x, 120.0 + 40.0 * y);
    // Overlap A vs C at (-0.65, 0.7): A (red) wins
    let p_ac = to_screen(-0.65, 0.7);
    assert_eq!(painter_front_color(&rendered, p_ac), Some((9, 2, 2)));
    assert_eq!(reference_front_color(&rendered, p_ac).map(|x| x.0), Some((9, 2, 2)));
    // Overlap B vs A at (0.65, 0.7): B (green) wins
    let p_ba = to_screen(0.65, 0.7);
    assert_eq!(painter_front_color(&rendered, p_ba), Some((2, 8, 2)));
    assert_eq!(reference_front_color(&rendered, p_ba).map(|x| x.0), Some((2, 8, 2)));
    // Overlap C vs B at (0.0, -0.8): C (blue) wins
    let p_cb = to_screen(0.0, -0.8);
    assert_eq!(painter_front_color(&rendered, p_cb), Some((2, 2, 9)));
    assert_eq!(reference_front_color(&rendered, p_cb).map(|x| x.0), Some((2, 2, 9)));
}

/// Scenario 5: Coplanar, near-coplanar, and near-plane clipped quads are deterministic and finite.
#[test]
fn a1_coplanar_and_near_plane_determinism() {
    let cam = CameraSpec::perspective(DVec3::new(0.0, 0.0, 5.0), DVec3::ZERO, 40.0);
    let mut scene = empty_scene(cam);
    // Two coplanar overlapping quads at z = 0
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-1.0, -1.0, 0.0),
            DVec3::new(1.0, -1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 0.0),
        ],
        solid_mat(0.7, 0.3, 0.3, 1.0, ShadingMode::Faceted),
    );
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-0.5, -0.5, 0.0),
            DVec3::new(1.5, -0.5, 0.0),
            DVec3::new(1.5, 1.5, 0.0),
            DVec3::new(-0.5, 1.5, 0.0),
        ],
        solid_mat(0.3, 0.7, 0.3, 1.0, ShadingMode::Faceted),
    );
    // Quad crossing camera near plane (z from 1.0 to 6.0)
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-0.5, -1.5, 1.0),
            DVec3::new(0.5, -1.5, 1.0),
            DVec3::new(0.5, -1.5, 6.0),
            DVec3::new(-0.5, -1.5, 6.0),
        ],
        solid_mat(0.3, 0.3, 0.7, 1.0, ShadingMode::Faceted),
    );
    let vp = (200.0, 200.0);
    let r1 = scene.render_with(vp, RenderSpec::default()).unwrap();
    let r2 = scene.render_with(vp, RenderSpec::default()).unwrap();
    assert!(all_tris_finite(&r1.meshes));
    assert_eq!(r1.meshes.len(), r2.meshes.len());
    for (a, b) in r1.meshes.iter().zip(&r2.meshes) {
        assert_eq!(a.front_tris.len(), b.front_tris.len());
        assert_eq!(a.back_tris.len(), b.back_tris.len());
    }
}

/// Scenario 6: Translucent sphere + opaque back-facing wall + explicit mesh edges.
#[test]
fn a1_mixed_translucent_sphere_and_opaque_wall() {
    let cam = CameraSpec::orthographic(DVec3::new(0.0, -8.0, 2.0), DVec3::ZERO, 3.0);
    let mut scene = empty_scene(cam);
    let sph = build_polyhedron(
        &[
            DVec3::new(-1.0, -1.0, -1.0),
            DVec3::new(1.0, -1.0, -1.0),
            DVec3::new(1.0, 1.0, -1.0),
            DVec3::new(-1.0, 1.0, -1.0),
            DVec3::new(-1.0, -1.0, 1.0),
            DVec3::new(1.0, -1.0, 1.0),
            DVec3::new(1.0, 1.0, 1.0),
            DVec3::new(-1.0, 1.0, 1.0),
        ],
        &[vec![0, 3, 2, 1], vec![4, 5, 6, 7], vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![2, 3, 7, 6], vec![3, 0, 4, 7]],
    )
    .unwrap();
    let mut sph_mat = solid_mat(0.2, 0.5, 0.9, 0.35, ShadingMode::Gouraud);
    sph_mat.transparency = TransparencyMode::PerFacet;
    scene.meshes.push(SceneMesh {
        mesh: sph,
        material: sph_mat,
        silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::new(0.1, 0.2, 0.5, 0.8), 0.5)),
        hidden_silhouette_stroke: None,
    });
    let mut wall_mat = solid_mat(0.8, 0.75, 0.65, 1.0, ShadingMode::Faceted);
    wall_mat.mesh_edge = Some(MeshEdge::TriangleEdges(StrokeStyle::solid(ColorRgba::new(0.1, 0.1, 0.1, 1.0), 0.3)));
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-2.0, 0.5, -2.0),
            DVec3::new(2.0, 0.5, -2.0),
            DVec3::new(2.0, 0.5, 2.0),
            DVec3::new(-2.0, 0.5, 2.0),
        ],
        wall_mat,
    );
    let rendered = scene.render_with((200.0, 200.0), RenderSpec::default()).unwrap();
    assert!(all_tris_finite(&rendered.meshes));
    let has_translucent = rendered.meshes.iter().any(|m| m.material.base_color.a < 1.0);
    let has_edges = rendered.meshes.iter().any(|m| !m.front_mesh_edges.is_empty() || !m.back_mesh_edges.is_empty());
    assert!(has_translucent);
    assert!(has_edges);
}

/// Scenario 7: Degenerate tiny-area quad does not crash or poison subsequent renders.
#[test]
fn a1_degenerate_input_recovers_cleanly() {
    let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 2.0);
    let mut scene = empty_scene(cam);
    add_quad_mesh(
        &mut scene,
        [DVec3::ZERO, DVec3::new(1e-9, 0.0, 0.0), DVec3::new(1e-9, 1e-9, 0.0), DVec3::new(0.0, 1e-9, 0.0)],
        solid_mat(0.5, 0.5, 0.5, 1.0, ShadingMode::Faceted),
    );
    let r1 = scene.render_with((160.0, 160.0), RenderSpec::default()).unwrap();
    assert!(all_tris_finite(&r1.meshes));
    // Subsequent valid render succeeds cleanly.
    add_quad_mesh(
        &mut scene,
        [
            DVec3::new(-1.0, -1.0, 0.0),
            DVec3::new(1.0, -1.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 0.0),
        ],
        solid_mat(0.2, 0.8, 0.2, 1.0, ShadingMode::Faceted),
    );
    let r2 = scene.render_with((160.0, 160.0), RenderSpec::default()).unwrap();
    assert!(all_tris_finite(&r2.meshes));
    assert_eq!(painter_front_color(&r2, DVec2::new(80.0, 80.0)), Some((2, 8, 2)));
}

/// Stage D regression: adding 100 distant unrelated opaque quads must not change
/// the number of split triangles produced for two crossing quads.
#[test]
fn d_unrelated_distant_faces_do_not_increase_crossing_splits() {
    let build_scene = |extra_quads: usize| -> RenderedScene2D {
        let cam = CameraSpec::orthographic(DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO, 20.0);
        let mut scene = empty_scene(cam);
        add_quad_mesh(
            &mut scene,
            [
                DVec3::new(-1.5, -1.0, -1.5),
                DVec3::new(1.5, -1.0, 1.5),
                DVec3::new(1.5, 1.0, 1.5),
                DVec3::new(-1.5, 1.0, -1.5),
            ],
            solid_mat(0.8, 0.2, 0.2, 1.0, ShadingMode::Faceted),
        );
        add_quad_mesh(
            &mut scene,
            [
                DVec3::new(-1.5, -1.0, 1.5),
                DVec3::new(1.5, -1.0, -1.5),
                DVec3::new(1.5, 1.0, -1.5),
                DVec3::new(-1.5, 1.0, 1.5),
            ],
            solid_mat(0.2, 0.5, 0.9, 1.0, ShadingMode::Faceted),
        );
        for k in 0..extra_quads {
            let ox = 4.0 + (k % 10) as f64 * 1.4;
            let oy = -6.0 + (k / 10) as f64 * 1.4;
            add_quad_mesh(
                &mut scene,
                [
                    DVec3::new(ox, oy, 0.0),
                    DVec3::new(ox + 0.8, oy, 0.0),
                    DVec3::new(ox + 0.8, oy + 0.8, 0.0),
                    DVec3::new(ox, oy + 0.8, 0.0),
                ],
                solid_mat(0.4, 0.4, 0.4, 1.0, ShadingMode::Faceted),
            );
        }
        scene.render_with((200.0, 200.0), RenderSpec::default()).unwrap()
    };

    let count_crossing = |r: &RenderedScene2D| -> usize {
        r.meshes
            .iter()
            .filter(|m| {
                let tag = color_tag(m.material.base_color);
                tag == (8, 2, 2) || tag == (2, 5, 9)
            })
            .map(|m| m.front_tris.len() + m.back_tris.len())
            .sum()
    };

    let r0 = build_scene(0);
    let r100 = build_scene(100);
    assert_eq!(count_crossing(&r0), count_crossing(&r100));
    let pt_left = DVec2::new(96.0, 100.0);
    let pt_right = DVec2::new(104.0, 100.0);
    assert_eq!(painter_front_color(&r0, pt_left), Some((2, 5, 9)));
    assert_eq!(painter_front_color(&r100, pt_left), Some((2, 5, 9)));
    assert_eq!(painter_front_color(&r0, pt_right), Some((8, 2, 2)));
    assert_eq!(painter_front_color(&r100, pt_right), Some((8, 2, 2)));
}
