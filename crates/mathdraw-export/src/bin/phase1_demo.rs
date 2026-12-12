use std::env;
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};

use glam::DVec3;
use mathdraw_cas_worker::{CasRequest, CasResponse, CasWorkerClient};
use mathdraw_core::{
    intersect_implicit_surfaces, sweep_profile, CameraSpec, ColorRgba, Curve3D, CylinderSpec,
    LightingSpec, MaterialSpec, Profile2D, Scene3D, SceneMesh, ShadingMode, SphereSpec, SsiConfig,
    StrokeStyle, SweepOptions, TransparencyMode, TriMesh3D,
};
use mathdraw_export::{write_vector_pdf, ViewportPanel};

fn locate_cas_worker() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        let sibling = exe.with_file_name("mathdraw-cas-worker");
        if sibling.exists() {
            return sibling;
        }
    }
    PathBuf::from("mathdraw-cas-worker")
}

fn solve_viviani_ssi() -> (Vec<Vec<DVec3>>, Vec<DVec3>) {
    let eq1 = "x^2 + y^2 + z^2 == 4";
    let eq2 = "(x - 1)^2 + y^2 == 1";
    let mut client = CasWorkerClient::new(locate_cas_worker());
    let req = CasRequest::FindSsiSingularities {
        eq1: eq1.to_string(),
        eq2: eq2.to_string(),
    };

    let singularities: Vec<DVec3> = match client.query_with_timeout(&req) {
        Ok(CasResponse::Points { points }) => points.into_iter().map(DVec3::from_array).collect(),
        _ => Vec::new(),
    };

    let cfg = SsiConfig {
        bbox_min: DVec3::splat(-2.5),
        bbox_max: DVec3::splat(2.5),
        grid_res: 30,
        ..SsiConfig::default()
    };
    let branches = intersect_implicit_surfaces(eq1, eq2, &singularities, cfg)
        .expect("Viviani SSI solver must succeed");
    (branches, singularities)
}

fn build_ssi_viviani_scene(branches: &[Vec<DVec3>]) -> Scene3D {
    let sphere = TriMesh3D::sphere(SphereSpec {
        center: DVec3::ZERO,
        radius: 2.0,
        u_segs: 48,
        v_segs: 28,
    });
    let cyl = TriMesh3D::cylinder(
        CylinderSpec {
            center: DVec3::new(1.0, 0.0, 0.0),
            radius: 1.0,
            z_min: -2.4,
            z_max: 2.4,
            u_segs: 48,
            v_segs: 12,
            capped: false,
        },
        1,
    );

    let sphere_mat = MaterialSpec {
        base_color: ColorRgba::new(0.28, 0.54, 0.88, 0.42),
        specular: 0.25,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    };
    let cyl_mat = MaterialSpec {
        base_color: ColorRgba::new(0.90, 0.52, 0.22, 0.45),
        specular: 0.20,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    };

    let sil_sphere = StrokeStyle::solid(ColorRgba::new(0.14, 0.28, 0.52, 0.85), 0.75);
    let hid_sphere = StrokeStyle::dashed(ColorRgba::new(0.96, 0.86, 0.35, 0.92), 0.75, 3.2, 2.2);
    let sil_cyl = StrokeStyle::solid(ColorRgba::new(0.55, 0.28, 0.10, 0.80), 0.65);
    let hid_cyl = StrokeStyle::dashed(ColorRgba::new(0.96, 0.86, 0.35, 0.88), 0.65, 3.2, 2.2);

    let curves: Vec<Curve3D> = branches
        .iter()
        .map(|pts| Curve3D {
            points: pts.clone(),
            visible_stroke: StrokeStyle::solid(ColorRgba::rgb(0.84, 0.10, 0.14), 1.6),
            vertex_colors: None,
        markers: Vec::new(),
            hidden_stroke: Some(StrokeStyle::dashed(
                ColorRgba::new(0.84, 0.10, 0.14, 0.75),
                1.0,
                3.5,
                2.5,
            )),
        })
        .collect();

    Scene3D {
        meshes: vec![
            SceneMesh {
                mesh: sphere,
                material: sphere_mat,
                hidden_silhouette_stroke: Some(hid_sphere),
                silhouette_stroke: Some(sil_sphere),
            },
            SceneMesh {
                mesh: cyl,
                material: cyl_mat,
                hidden_silhouette_stroke: Some(hid_cyl),
                silhouette_stroke: Some(sil_cyl),
            },
        ],
        curves,
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        markers_3d: Vec::new(),
        overlays_2d: Vec::new(),
        wrapped_polys: Vec::new(),
        lighting: LightingSpec::default(),
        camera: CameraSpec::perspective(
            DVec3::new(6.8, -6.2, 3.8),
            DVec3::new(0.2, 0.0, 0.0),
            34.0,
        ),
        tuning: mathdraw_core::TuningSpec::default(),
    }
}

fn build_rmf_sweep_scene() -> Scene3D {
    let steps = 72;
    let pipe_spine: Vec<DVec3> = (0..=steps)
        .map(|i| {
            let u = -1.0 + 2.0 * (i as f64 / steps as f64);
            let a = u * 1.65 * PI;
            DVec3::new(-1.10 + 0.80 * a.sin(), 0.90 * a.cos(), 1.65 * u)
        })
        .collect();
    let ribbon_spine: Vec<DVec3> = (0..=steps)
        .map(|i| {
            let u = -1.0 + 2.0 * (i as f64 / steps as f64);
            let a = u * 1.15 * PI;
            DVec3::new(1.30 + 0.52 * a.cos(), 0.62 * a.sin(), 1.85 * u)
        })
        .collect();

    let pipe_mesh = sweep_profile(
        &pipe_spine,
        &Profile2D::circle(0.24, 28),
        SweepOptions { sweep_cap: true, ..SweepOptions::default() },
    );
    let ribbon_mesh = sweep_profile(
        &ribbon_spine,
        &Profile2D::arc(0.32, -PI * 0.42, PI * 0.42, 12),
        SweepOptions { sweep_cap: false, ..SweepOptions::default() },
    );

    let pipe_mat = MaterialSpec {
        base_color: ColorRgba::new(0.22, 0.56, 0.78, 1.0),
        specular: 0.32,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    };
    let ribbon_mat = MaterialSpec {
        base_color: ColorRgba::new(0.88, 0.38, 0.32, 0.82),
        specular: 0.22,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Gouraud,
    };

    Scene3D {
        meshes: vec![
            SceneMesh {
                mesh: pipe_mesh,
                material: pipe_mat,
                hidden_silhouette_stroke: Some(StrokeStyle::dashed(
                    ColorRgba::new(0.98, 0.90, 0.40, 0.92),
                    0.70,
                    3.2,
                    2.2,
                )),
                silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::rgb(0.10, 0.22, 0.34), 0.75)),
            },
            SceneMesh {
                mesh: ribbon_mesh,
                material: ribbon_mat,
                hidden_silhouette_stroke: Some(StrokeStyle::dashed(
                    ColorRgba::new(0.98, 0.90, 0.40, 0.88),
                    0.65,
                    3.2,
                    2.2,
                )),
                silhouette_stroke: Some(StrokeStyle::solid(ColorRgba::rgb(0.45, 0.16, 0.14), 0.65)),
            },
        ],
        curves: Vec::new(),
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        markers_3d: Vec::new(),
        overlays_2d: Vec::new(),
        wrapped_polys: Vec::new(),
        lighting: LightingSpec::default(),
        camera: CameraSpec::perspective(
            DVec3::new(5.7, -5.7, 3.0),
            DVec3::new(0.0, 0.0, 0.0),
            34.0,
        ),
        tuning: mathdraw_core::TuningSpec::default(),
    }
}

fn main() {
    let out_arg = env::args()
        .nth(1)
        .unwrap_or_else(|| "review/phase1_demo.pdf".to_string());
    let (branches, singularities) = solve_viviani_ssi();
    println!(
        "Phase 1 SSI: {} branch(es), {} Giac singularity(ies): {:?}",
        branches.len(),
        singularities.len(),
        singularities
    );

    let vp = (250.0, 230.0);
    let left_2d = build_ssi_viviani_scene(&branches).render_2d(vp);
    let right_2d = build_rmf_sweep_scene().render_2d(vp);

    let margin = 14.0_f32;
    let gap = 14.0_f32;
    let page_w = margin * 2.0 + vp.0 as f32 * 2.0 + gap;
    let page_h = margin * 2.0 + vp.1 as f32;

    let panels = [
        ViewportPanel {
            offset_x_pt: margin,
            offset_y_pt: margin,
            scene: &left_2d,
        },
        ViewportPanel {
            offset_x_pt: margin + vp.0 as f32 + gap,
            offset_y_pt: margin,
            scene: &right_2d,
        },
    ];

    let pdf_bytes = write_vector_pdf(page_w, page_h, &panels);
    let out_path = Path::new(&out_arg);
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).expect("failed to create output directory");
        }
    }
    fs::write(out_path, &pdf_bytes).expect("failed to write phase1_demo.pdf");
    println!("Generated Phase 1 demo PDF: {} ({} bytes)", out_arg, pdf_bytes.len());
}
