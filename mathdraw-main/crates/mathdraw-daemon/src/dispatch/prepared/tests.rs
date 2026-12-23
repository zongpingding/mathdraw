use super::*;
use crate::cache::DaemonCacheConfig;
use mathdraw_core::{ColorRgba, PrimitiveSpec, RenderSpec, ShadingMode, TransparencyMode};
use mathdraw_export::{write_vector_svg, ViewportPanel};

const VP: [f64; 2] = [120., 80.];

fn material() -> MaterialSpec {
    MaterialSpec {
        base_color: ColorRgba::new(0.24, 0.52, 0.75, 1.),
        back_color: None,
        specular: 0.1,
        shininess: 24.,
        crease_angle_deg: 32.,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    }
}

fn fixture() -> Scene3DRef {
    let node = SceneMeshRef {
        target: GeomInput::Inline(PrimitiveSpec::Sphere { center: [0.; 3], radius: 0.7, u_segs: 12, v_segs: 8 }),
        transform: DMat4::IDENTITY.to_cols_array(),
        material: material(),
        silhouette_stroke: None,
        hidden_silhouette_stroke: None,
    };
    let mut second = node.clone();
    second.transform = DMat4::from_translation(DVec3::X).to_cols_array();
    Scene3DRef {
        meshes: vec![node, second],
        curves: vec![],
        decals: vec![],
        labels: vec![],
        markers_3d: vec![],
        overlays_2d: vec![],
    }
}

fn view() -> ViewSpecRef {
    ViewSpecRef {
        camera: CameraRef {
            eye: [3., -4., 2.],
            target: [0.; 3],
            fov_y_deg: 38.,
            ortho_half_height: None,
            near: None,
            far: None,
        },
        lighting: LightingRef { dir: [0., 1., 2.], ambient: 0.4, diffuse: 0.6 },
        render: RenderSpec::default(),
        tuning: None,
    }
}

fn prepared(base: Scene3DRef, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> (GeomHandle, Vec<u64>) {
    let RpcResponse::Prepared { handle, nodes } = prepare(base, cache, pins) else {
        panic!("expected prepared scene");
    };
    (handle, nodes)
}

fn svg(response: RpcResponse, cache: &DaemonCache) -> String {
    let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } = response else {
        panic!("expected panel, got {response:?}");
    };
    let scene = cache.get_panel(GeomHandle(id)).unwrap();
    write_vector_svg(VP[0] as f32, VP[1] as f32, &[ViewportPanel { offset_x_pt: 0., offset_y_pt: 0., scene }])
}

#[test]
fn prepared_render_and_measure_match_static_requests_after_pose_and_opacity_changes() {
    let mut cache = DaemonCache::new(DaemonCacheConfig::default());
    let mut scene_pins = HashSet::new();
    let mut frame_pins = HashSet::new();
    let mut scene = fixture();
    let (h, ids) = prepared(scene.clone(), &mut cache, &mut scene_pins);
    assert_ne!(ids[0], ids[1]);
    let mut v = view();
    v.camera.eye = [3.9, -3.0, 2.5];
    let mat = MaterialSpec { base_color: ColorRgba::new(0.9, 0.2, 0.1, 0.55), ..material() };
    let transform = DMat4::from_translation(DVec3::Y).to_cols_array();
    let updates = [NodeUpdateRef { node: ids[1], material: Some(mat.clone()), transform: Some(transform) }];
    scene.meshes[1].transform = transform;
    scene.meshes[1].material = mat;

    let actual = render(h, &updates, &v, VP, &mut cache, &mut frame_pins);
    let expected = super::super::render::render_2d(VP, &scene, &v, &mut cache, &mut frame_pins);
    assert_eq!(svg(actual, &cache), svg(expected, &cache));
    let actual = measure(h, &updates, v.camera, VP, &mut cache);
    let expected = super::super::render::measure_scene(v.camera, VP, &scene, &mut cache, &mut frame_pins);
    assert_eq!(rmp_serde::to_vec_named(&actual).unwrap(), rmp_serde::to_vec_named(&expected).unwrap());
    let (other, _) = prepared(scene, &mut cache, &mut scene_pins);
    assert!(
        matches!(measure(other, &updates, v.camera, VP, &mut cache), RpcResponse::Err { error } if error.code == "INVALID_NODE")
    );
    let invalid_pose =
        NodeUpdateRef { transform: Some(DMat4::from_scale(DVec3::splat(2.)).to_cols_array()), ..updates[0].clone() };
    assert!(
        matches!(measure(h, &[invalid_pose], v.camera, VP, &mut cache), RpcResponse::Err { error } if error.code == "INVALID_TRANSFORM")
    );
    assert!(matches!(measure(h, &[], v.camera, VP, &mut cache), RpcResponse::SceneMeasure { .. }));
}

#[test]
fn prepared_dependencies_share_budget_and_frames_release_their_bytes() {
    let mut cache = DaemonCache::new(DaemonCacheConfig::default());
    let mut scenes = HashSet::new();
    let (first, _) = prepared(fixture(), &mut cache, &mut scenes);
    let one = cache.total_bytes();
    let a = cache.prepared(first).unwrap();
    assert_eq!(a.dependencies.len(), 1);
    let (second, _) = prepared(fixture(), &mut cache, &mut scenes);
    let b = cache.prepared(second).unwrap();
    assert_eq!(a.dependencies, b.dependencies);
    assert!(cache.total_bytes() < 2 * one);
    let before = cache.total_bytes();
    for _ in 0..12 {
        let mut frame_pins = HashSet::new();
        assert!(matches!(render(first, &[], &view(), VP, &mut cache, &mut frame_pins), RpcResponse::Diagram { .. }));
        assert!(cache.total_bytes() > before);
        cache.unpin_session(&mut frame_pins);
        assert_eq!(cache.total_bytes(), before);
    }
    cache.unpin_session(&mut scenes);
    assert!(cache.prepared(first).is_none());
    assert!(cache.prepared(second).is_none());
}

#[test]
fn budget_rejection_cleans_dependencies_and_a_larger_budget_allows_a_retry() {
    let mut pins = HashSet::new();
    let mut tiny = DaemonCache::new(DaemonCacheConfig { max_bytes: 1 });
    assert!(
        matches!(prepare(fixture(), &mut tiny, &mut pins), RpcResponse::Err { error } if error.code == "CACHE_BUDGET_EXCEEDED")
    );
    assert!(pins.is_empty());
    assert_eq!(tiny.total_bytes(), 0);
    let mut sized = DaemonCache::new(DaemonCacheConfig::default());
    prepared(fixture(), &mut sized, &mut pins);
    let mut frame_budget = DaemonCache::new(DaemonCacheConfig { max_bytes: sized.total_bytes() });
    let mut root = HashSet::new();
    let (h, _) = prepared(fixture(), &mut frame_budget, &mut root);
    let mut frame_pins = HashSet::new();
    assert!(matches!(render(h, &[], &view(), VP, &mut frame_budget, &mut frame_pins), RpcResponse::Err { error }
        if error.code == "CACHE_BUDGET_EXCEEDED"));
    assert!(frame_pins.is_empty());
    assert!(matches!(measure(h, &[], view().camera, VP, &mut frame_budget), RpcResponse::SceneMeasure { .. }));
}
