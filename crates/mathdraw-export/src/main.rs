use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;

use glam::{DVec2, DVec3};
use mathdraw_core::{
    cut_by_plane, wrap_onto_cylinder, CameraSpec, ColorRgba, Curve3D, CutOptions, CylinderSpec,
    LightingSpec, MaterialSpec, Polygon2D, Scene3D, SceneMesh, SceneWrappedPoly, ShadingMode,
    StrokeStyle, TransparencyMode, TriMesh3D, UVRect, WrapOptions,
};
use mathdraw_export::{write_vector_pdf, ViewportPanel};

/// Samples Viviani's curve: r(t) = (1 + cos t, sin t, 2 sin(t/2)), t in [-2pi, 2pi],
/// lying on the intersection of x^2 + y^2 + z^2 = 4 and (x - 1)^2 + y^2 = 1.
fn sample_viviani_curve(samples: usize) -> Vec<DVec3> {
    (0..=samples)
        .map(|i| {
            let t = -2.0 * PI + (i as f64 / samples as f64) * (4.0 * PI);
            DVec3::new(1.0 + t.cos(), t.sin(), 2.0 * (0.5 * t).sin())
        })
        .collect()
}

/// Builds a crisp 2D glyph-like "V" polygon in normalized [0, 1]^2 for wrapOnto testing.
fn sample_badge_polygon_2d() -> Polygon2D {
    Polygon2D {
        holes: Vec::new(),
        exterior: vec![
            DVec2::new(0.05, 0.92),
            DVec2::new(0.24, 0.92),
            DVec2::new(0.50, 0.28),
            DVec2::new(0.76, 0.92),
            DVec2::new(0.95, 0.92),
            DVec2::new(0.58, 0.06),
            DVec2::new(0.42, 0.06),
        ],
    }
}

fn build_benchmark_scene(material: MaterialSpec) -> Scene3D {
    // 1. Parametric cylinder (x - 1)^2 + y^2 = 1, z in [-2.0, 2.0].
    let cyl = TriMesh3D::cylinder(
        CylinderSpec {
            center: DVec3::new(1.0, 0.0, 0.0),
            radius: 1.0,
            z_min: -2.0,
            z_max: 2.0,
            u_segs: 48,
            v_segs: 12,
            capped: true,
        },
        1,
    );

    // 2. LightCut plane split at z = 0.65 with capping; translate upper part by +0.65 Z.
    let cut = cut_by_plane(&cyl, [0.0, 0.0, 1.0, -0.65], CutOptions { cut_cap: true, ..CutOptions::default() });
    let cyl_lower = cut.lower;
    let cyl_upper = cut.upper.translate(DVec3::new(0.0, 0.0, 0.65));

    // 3. wrapOnto: map 2D vector polygon onto the front UV patch of cyl_lower.
    let wrapped = wrap_onto_cylinder(
        cyl_lower.host.as_ref().expect("cylinder has ParametricHost"),
        UVRect {
            u_min: 0.15,
            u_max: 1.25,
            v_min: -1.15,
            v_max: -0.15,
        },
        WrapOptions {
            wrap_lift: 0.015,
            max_subdiv_step: 0.04,
        },
        &sample_badge_polygon_2d(),
        ColorRgba::rgb(0.11, 0.14, 0.19),
        Some(ColorRgba::new(0.35, 0.38, 0.42, 0.30)),
    );

    // 4. Viviani curve with HLR solid-visible and dashed-hidden styles.
    let viviani = Curve3D {
        points: sample_viviani_curve(240),
        visible_stroke: StrokeStyle::solid(ColorRgba::new(0.80, 0.12, 0.18, 1.0), 1.55),
        vertex_colors: None,
        markers: Vec::new(),
            hidden_stroke: Some(StrokeStyle::dashed(
            ColorRgba::new(0.80, 0.12, 0.18, 0.42),
            1.10,
            3.0,
            2.2,
        )),
    };

    let sil_stroke = Some(StrokeStyle::solid(
        ColorRgba::new(0.14, 0.18, 0.24, 0.90),
        0.75,
    ));

    Scene3D {
        meshes: vec![
            SceneMesh {
                mesh: cyl_lower,
                material: material.clone(),
                silhouette_stroke: sil_stroke.clone(),
                hidden_silhouette_stroke: None,
            },
            SceneMesh {
                mesh: cyl_upper,
                material,
                silhouette_stroke: sil_stroke,
                hidden_silhouette_stroke: None,
            },
        ],
        curves: vec![viviani],
        wrapped_rasters: Vec::new(),
        labels: Vec::new(),
        markers_3d: Vec::new(),
        overlays_2d: Vec::new(),
        wrapped_polys: vec![SceneWrappedPoly { poly: wrapped }],
        lighting: LightingSpec {
            dir: DVec3::new(1.2, 1.0, 2.0).normalize(),
            ambient: 0.34,
            diffuse: 0.66,
        },
        camera: CameraSpec::perspective(
            DVec3::new(7.4, 5.4, 3.6),
            DVec3::new(0.95, 0.0, 0.32),
            35.0,
        ),
        tuning: mathdraw_core::TuningSpec::default(),
    }
}

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("review/vivianim0a.pdf"));

    // Left panel: Faceted + shared-edge deduplicated meshEdge + PerFacet transparency.
    let mat_faceted = MaterialSpec {
        base_color: ColorRgba::new(0.70, 0.78, 0.87, 0.56),
        specular: 0.18,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: Some(StrokeStyle::solid(
            ColorRgba::new(0.28, 0.36, 0.46, 0.36),
            0.28,
        )),
        transparency: TransparencyMode::PerFacet,
        shading: ShadingMode::Faceted,
    };

    // Right panel: smooth glass PerSheetGroup (Isolated Transparency Group + 0.12pt bevel).
    let mat_sheet_group = MaterialSpec {
        base_color: ColorRgba::new(0.70, 0.78, 0.87, 0.56),
        specular: 0.22,
        shininess: 24.0,
        crease_angle_deg: 32.0,
        cel_bands: None,
        mesh_edge: None,
        transparency: TransparencyMode::PerSheetGroup,
        shading: ShadingMode::Faceted,
    };

    let viewport_pt = (200.0, 220.0);
    let rendered_left = build_benchmark_scene(mat_faceted).render_2d(viewport_pt);
    let rendered_right = build_benchmark_scene(mat_sheet_group).render_2d(viewport_pt);

    let margin = 14.0_f32;
    let gap = 14.0_f32;
    let page_w = margin * 2.0 + 200.0 * 2.0 + gap;
    let page_h = margin * 2.0 + 220.0;

    let pdf_bytes = write_vector_pdf(
        page_w,
        page_h,
        &[
            ViewportPanel {
                offset_x_pt: margin,
                offset_y_pt: margin,
                scene: &rendered_left,
            },
            ViewportPanel {
                offset_x_pt: margin + 200.0 + gap,
                offset_y_pt: margin,
                scene: &rendered_right,
            },
        ],
    );

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).expect("failed to create output directory");
        }
    }
    fs::write(&out_path, &pdf_bytes).expect("failed to write output PDF");
    println!(
        "Generated M0a benchmark PDF: {} ({} bytes)",
        out_path.display(),
        pdf_bytes.len()
    );
}
