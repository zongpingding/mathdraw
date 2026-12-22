//! Run from the repository root with cargo run --release -p mathdraw-examples --example mug_to_torus
mod drawing;
mod fit;
mod surface;
use glam::DVec3 as P;
use mathdraw_core::{ColorRgba as C, Overlay2DLayer, OverlayNode, RenderedScene2D};
use mathdraw_export::{display_list::ResolvedPage, *};
use std::{f64::consts::TAU, fs, path::Path};
const BG: C = C::rgb(0.975, 0.966, 0.935);
fn ease(a: f64, b: f64, t: f64) -> f64 {
    let x = ((t - a) / (b - a)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn frame(s: &surface::Surface, t: f64) -> RenderedScene2D {
    let m = ease(0.09, 0.435, t) - ease(0.55, 0.895, t);
    let a = ease(0., 0.48, m);
    let b = ease(0.30, 1., m);
    let az = (-73. + 19. * (TAU * t).sin()).to_radians();
    let el = (29. + 10. * (TAU * t).sin() - 14. * b).to_radians();
    let right = P::new(-az.sin(), az.cos(), 0.);
    let eye = P::new(az.cos() * el.cos(), az.sin() * el.cos(), el.sin());
    let up = eye.cross(right);
    let points = s
        .points(a, b)
        .into_iter()
        .map(|p| {
            let p = p * (219. - 18. * b);
            P::new(480. + right.dot(p), 370. + up.dot(p), eye.dot(p))
        })
        .collect();
    let view = drawing::View::new(s, points);
    let mut scene = RenderedScene2D::empty((960., 720.));
    scene.tuning.panel_border_width_pt = 0.;
    scene.overlays_2d.push(Overlay2DLayer::from_nodes(view.draw(s).into_iter().map(OverlayNode::Path).collect()));
    scene
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new("review/mug-to-torus");
    fs::create_dir_all(dir)?;
    let s = surface::Surface::new();
    let fps = std::env::args().nth(1).map(|x| x.parse::<u32>()).transpose()?.unwrap_or(60);
    if !(1..=120).contains(&fps) {
        return Err("expected 1 to 120 frames per second".into());
    }
    let count = fps * 20;
    let file = dir.join("mug.mdva");
    let spec = MdvaSpec {
        expected_frames: count,
        fps_num: fps,
        fps_den: 1,
        coord_mode: CoordMode::I32PlanarDelta,
        coord_scale: 2.,
        playback_mode: PlaybackMode::Loop,
        export_policy: ExportPolicy::VectorOnly,
        compress_frames: true,
        page_background: BG,
        ..Default::default()
    };
    let mut w = MdvaFileWriter::create(&file, spec)?;
    // Bound memory to four frames and commit them in presentation order.
    for start in (0..count).step_by(4) {
        let frames = std::thread::scope(|scope| {
            let tasks: Vec<_> = (start..start + 4)
                .map(|f| {
                    let surface = &s;
                    scope.spawn(move || frame(surface, f as f64 / count as f64))
                })
                .collect();
            tasks.into_iter().map(|task| task.join().unwrap()).collect::<Vec<_>>()
        });
        for (f, scene) in (start..).zip(frames) {
            let panels = [ViewportPanel { scene: &scene, offset_x_pt: 0., offset_y_pt: 0. }];
            let page = ResolvedPage { width_pt: 960., height_pt: 720., background: BG, panels: &panels };
            if f % fps == 0 && matches!(f / fps, 0 | 5 | 6 | 7 | 10 | 15) {
                fs::write(dir.join(format!("{}.svg", f / fps)), write_vector_svg(960., 720., &panels))?;
            }
            w.push_frame(f, &page)?;
        }
    }
    println!("{:?}", w.finish()?);
    write_self_contained_html(&file, &dir.join("mug.html"), "Mug ↔ Torus")?;
    Ok(())
}
