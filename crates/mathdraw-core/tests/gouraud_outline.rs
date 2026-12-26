//! Check the actual colour supplied to partially covered PDF pixels.
use glam::DVec2 as P;
use mathdraw_core::{clip_contour::build_smooth_clip_and_skirt, scene::ProjectedTri2D as Tri, ColorRgba};

fn grey(value: f32) -> ColorRgba {
    ColorRgba::rgb(value, value, value)
}

// The last covering triangle supplies the interpolated shading sample.
fn sample(tris: &[Tri], q: P) -> f64 {
    for tri in tris.iter().rev() {
        let [a, b, c] = tri.p;
        let area = (b - a).perp_dot(c - a);
        let u = (q - a).perp_dot(c - a) / area;
        let v = (b - a).perp_dot(q - a) / area;
        if u >= 0. && v >= 0. && u + v <= 1. {
            let [i, j, k] = tri.vertex_colors.map(|c| f64::from(c.r));
            return (1. - u - v) * i + u * j + v * k;
        }
    }
    panic!("no shading at {q:?}");
}

#[test]
fn grazing_contact_does_not_transfer_colour_across_a_vertex() {
    // The two surfaces share a point only. Every incident edge still owns its colour.
    let mut tris = vec![
        Tri::from_display([P::ZERO, P::X, P::Y], [grey(0.); 3]),
        Tri::from_display([P::ZERO, -P::X, -P::Y], [grey(1.); 3]),
    ];
    build_smooth_clip_and_skirt(&mut tris);
    assert!(sample(&tris, P::new(0.1, -0.005)) < 0.01);
    assert!(sample(&tris, P::new(-0.1, 0.005)) > 0.99);
}

#[test]
fn narrow_opening_preserves_both_nearby_rim_colours() {
    // Two opposing edges are closer than the support width. Check both
    // sides so neither path order can hide an incorrect colour overwrite.
    let p = P::new;
    let mut tris = vec![
        Tri::from_display([p(0., 0.), p(4., 0.), p(2., 2.)], [grey(0.); 3]),
        Tri::from_display([p(0., -0.12), p(4., -0.12), p(2., -2.)], [grey(1.); 3]),
    ];
    build_smooth_clip_and_skirt(&mut tris);
    assert!(sample(&tris, p(1.5, -0.01)) < 0.01);
    assert!(sample(&tris, p(1.5, -0.11)) > 0.99);
}

#[test]
fn straight_rim_keeps_a_highlight_between_two_dark_ends() {
    let p = P::new;
    let mut tris = vec![
        Tri::from_display([P::ZERO, P::X, P::Y], [grey(0.), grey(1.), grey(0.)]),
        Tri::from_display([P::X, p(2., 0.), P::Y], [grey(1.), grey(0.), grey(0.)]),
    ];
    build_smooth_clip_and_skirt(&mut tris);
    for x in [0.95, 1.05] {
        assert!(sample(&tris, p(x, -0.005)) > 0.9, "lost highlight near {x}");
    }
}
