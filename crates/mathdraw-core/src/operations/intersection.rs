//! Unified local 2-surface intersection solver shared by boundary refinement and SSI.

use glam::DVec3;

use crate::surface::{ImplicitEval, SurfaceGeometry, SurfaceInstance};
use crate::tolerance::seam;

/// Configuration for local 2-surface intersection projection.
#[derive(Clone, Copy, Debug)]
pub struct LocalSolveConfig {
    pub max_iters: usize,
    pub residual_tol: f64,
    pub max_disp: f64,
    pub min_sin2: f64,
}

impl LocalSolveConfig {
    pub fn for_seam(max_disp: f64) -> Self {
        Self { max_iters: 10, residual_tol: seam::ANALYTIC_CONVERGE_EPS * 100.0, max_disp, min_sin2: 0.0064 }
    }
}

/// Solves `ea(p) = 0` and `eb(p) = 0` using normalized-residual damped Gauss-Newton
/// with backtracking line search, condition-number guard, displacement budget, and
/// mandatory final residual re-evaluation.
pub(crate) fn solve_normalized_pair<FA, FB>(
    p0: DVec3,
    mut eval_a: FA,
    mut eval_b: FB,
    cfg: LocalSolveConfig,
) -> Option<DVec3>
where
    FA: FnMut(DVec3) -> Option<ImplicitEval>,
    FB: FnMut(DVec3) -> Option<ImplicitEval>,
{
    let mut p = p0;
    for _ in 0..cfg.max_iters {
        let ea = eval_a(p)?;
        let eb = eval_b(p)?;
        let res = ea.f_world.abs().max(eb.f_world.abs());
        if res <= cfg.residual_tol * 0.01 {
            break;
        }
        let step = gauss_newton_step(ea, eb, cfg.min_sin2)?;
        let next = damped_step(p, p0, step, res, &mut eval_a, &mut eval_b, cfg.max_disp)?;
        p = next;
    }
    verify_intersection_point(p, p0, &mut eval_a, &mut eval_b, cfg)
}

fn verify_intersection_point<FA, FB>(
    p: DVec3,
    p0: DVec3,
    eval_a: &mut FA,
    eval_b: &mut FB,
    cfg: LocalSolveConfig,
) -> Option<DVec3>
where
    FA: FnMut(DVec3) -> Option<ImplicitEval>,
    FB: FnMut(DVec3) -> Option<ImplicitEval>,
{
    if !p.is_finite() || p.distance(p0) > cfg.max_disp {
        return None;
    }
    let ea = eval_a(p)?;
    let eb = eval_b(p)?;
    let final_res = ea.f_world.abs().max(eb.f_world.abs());
    let sin2 = ea.grad_world.cross(eb.grad_world).length_squared();
    (final_res <= cfg.residual_tol && sin2 >= cfg.min_sin2 * 0.25).then_some(p)
}

fn gauss_newton_step(ea: ImplicitEval, eb: ImplicitEval, min_sin2: f64) -> Option<DVec3> {
    let c = ea.grad_world.dot(eb.grad_world);
    let det = 1.0 - c * c;
    if !det.is_finite() || det < min_sin2 {
        return None;
    }
    let alpha = (-ea.f_world + c * eb.f_world) / det;
    let beta = (-eb.f_world + c * ea.f_world) / det;
    let step = ea.grad_world * alpha + eb.grad_world * beta;
    step.is_finite().then_some(step)
}

fn damped_step<FA, FB>(
    p: DVec3,
    p0: DVec3,
    raw_step: DVec3,
    cur_res: f64,
    eval_a: &mut FA,
    eval_b: &mut FB,
    max_disp: f64,
) -> Option<DVec3>
where
    FA: FnMut(DVec3) -> Option<ImplicitEval>,
    FB: FnMut(DVec3) -> Option<ImplicitEval>,
{
    let mut scale = 1.0;
    let len = raw_step.length();
    if max_disp.is_finite() && len > max_disp {
        scale = max_disp / len;
    }
    for _ in 0..5 {
        let cand = p + raw_step * scale;
        scale *= 0.5;
        if !cand.is_finite() || cand.distance(p0) > max_disp {
            continue;
        }
        let (Some(ea), Some(eb)) = (eval_a(cand), eval_b(cand)) else { continue };
        let next_res = ea.f_world.abs().max(eb.f_world.abs());
        if next_res < cur_res || next_res <= seam::ANALYTIC_CONVERGE_EPS {
            return Some(cand);
        }
    }
    None
}

/// Analytic closest-point projection onto the circle formed by a unit-scale Sphere and a Plane.
fn analytic_sphere_plane(
    p0: DVec3,
    sphere_center: DVec3,
    radius: f64,
    plane_n: DVec3,
    plane_d: f64,
    max_disp: f64,
) -> Option<DVec3> {
    let n = plane_n.normalize_or_zero();
    let dist_center = n.dot(sphere_center) + plane_d;
    let r2 = radius * radius - dist_center * dist_center;
    if r2 <= seam::SPHERE_PLANE_MIN_RADIUS_SQ_RATIO * radius * radius {
        return None;
    }
    let circle_r = r2.sqrt();
    let circle_center = sphere_center - n * dist_center;
    let v_plane = (p0 - circle_center) - n * (p0 - circle_center).dot(n);
    let radial = v_plane.normalize_or_zero();
    if radial.length_squared() < 0.5 {
        return None;
    }
    let point = circle_center + radial * circle_r;
    if !point.is_finite() || point.distance(p0) > max_disp {
        return None;
    }
    Some(point)
}

fn try_analytic_fast_path(p0: DVec3, a: &SurfaceInstance, b: &SurfaceInstance, max_disp: f64) -> Option<DVec3> {
    if !a.placement.is_identity() || !b.placement.is_identity() {
        return None;
    }
    match (a.geometry.as_ref(), b.geometry.as_ref()) {
        (SurfaceGeometry::Sphere { center, radius }, SurfaceGeometry::Plane { normal, d })
        | (SurfaceGeometry::Plane { normal, d }, SurfaceGeometry::Sphere { center, radius }) => {
            analytic_sphere_plane(p0, *center, *radius, *normal, *d, max_disp)
        }
        _ => None,
    }
}

/// Projects `p0` onto the local intersection curve of two evaluable `SurfaceInstance`s.
pub(crate) fn project_to_surface_pair(
    p0: DVec3,
    a: &SurfaceInstance,
    b: &SurfaceInstance,
    max_disp: f64,
) -> Option<DVec3> {
    let cfg = LocalSolveConfig::for_seam(max_disp);
    if let Some(hit) = try_analytic_fast_path(p0, a, b, max_disp) {
        if let Some(ok) = verify_intersection_point(
            hit,
            p0,
            &mut |p| a.eval_implicit_world(p),
            &mut |p| b.eval_implicit_world(p),
            cfg,
        ) {
            return Some(ok);
        }
    }
    solve_normalized_pair(p0, |p| a.eval_implicit_world(p), |p| b.eval_implicit_world(p), cfg)
}
