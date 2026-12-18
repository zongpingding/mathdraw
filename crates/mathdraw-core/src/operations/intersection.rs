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

pub(super) fn grid_plane_pair<'a>(
    a: &'a SurfaceInstance,
    b: &'a SurfaceInstance,
) -> Option<(&'a SurfaceInstance, &'a SurfaceInstance)> {
    match (a.geometry.as_ref(), b.geometry.as_ref()) {
        (SurfaceGeometry::SampledGrid(_), SurfaceGeometry::Plane { .. }) => Some((a, b)),
        (SurfaceGeometry::Plane { .. }, SurfaceGeometry::SampledGrid(_)) => Some((b, a)),
        _ => None,
    }
}

fn incident_cells(x: f64, range: (f64, f64), count: usize, periodic: bool) -> Vec<(usize, f64)> {
    let last = count - 1;
    let t = (x - range.0) / (range.1 - range.0) * last as f64;
    if !t.is_finite() || !(0.0..=last as f64).contains(&t) {
        return Vec::new();
    }
    if (t - t.round()).abs() > crate::tolerance::parametric::UV_SEAM_EPS {
        return vec![(t.floor() as usize, t.fract())];
    }
    let i = t.round() as usize;
    let left = (periodic || i > 0).then(|| ((i + last - 1) % last, 1.));
    let right = (periodic || i < last).then(|| (i % last, 0.));
    left.into_iter().chain(right).collect()
}

// An exact hit needs no Newton step. Check every incident cell, including
// periodic copies, so a fold or a tangent contact cannot authorize fitting.
fn regular_grid_hit(
    surface: &SurfaceInstance,
    uv: glam::DVec2,
    point: DVec3,
    normal: DVec3,
    cut: DVec3,
    cfg: LocalSolveConfig,
) -> bool {
    let SurfaceGeometry::SampledGrid(grid) = surface.geometry.as_ref() else { return false };
    let Some(chart) = &surface.chart else { return false };
    let us = incident_cells(uv.x, grid.u_range, grid.u_count, chart.u_periodic.is_some());
    let vs = incident_cells(uv.y, grid.v_range, grid.v_count, chart.v_periodic.is_some());
    let tangent = normal.cross(cut);
    if us.is_empty() || vs.is_empty() || tangent.length_squared() < cfg.min_sin2 {
        return false;
    }
    let mut reference = None;
    for &u in &us {
        for &v in &vs {
            let Some((p, du, dv)) = grid.cell_partials(u, v) else { return false };
            let Some(n) = surface.placement.to_world_normal(du.cross(dv)).try_normalize() else { return false };
            let direction = n.cross(cut);
            if !(surface.placement.to_world_point(p).distance(point) <= cfg.residual_tol
                && direction.length_squared() >= cfg.min_sin2
                && direction.dot(tangent) * n.dot(normal) > 0.
                && n.dot(*reference.get_or_insert(n)) >= crate::tolerance::angular::CREASE_NORMAL_COS)
            {
                return false;
            }
        }
    }
    true
}

/// Projects `p0` onto the local intersection curve of two evaluable `SurfaceInstance`s.
pub(crate) fn project_to_surface_pair(
    p0: DVec3,
    a: &SurfaceInstance,
    b: &SurfaceInstance,
    max_disp: f64,
) -> Option<DVec3> {
    let cfg = LocalSolveConfig::for_seam(max_disp);
    if let Some((grid, plane)) = grid_plane_pair(a, b) {
        let uv = grid.curve_uv(p0, None).ok()?;
        let (q, n) = grid.eval_uv(uv.x, uv.y)?;
        let cut = plane.eval_implicit_world(p0)?;
        if q.distance(p0) <= seam::ANALYTIC_CONVERGE_EPS && cut.f_world.abs() <= seam::ANALYTIC_CONVERGE_EPS {
            return (regular_grid_hit(grid, uv, p0, n, cut.grad_world, cfg)
                && on_support(grid, p0, cfg.residual_tol)
                && on_support(plane, p0, cfg.residual_tol))
            .then_some(p0);
        }
        return grid_plane_hit(grid, plane, uv, p0, max_disp).filter(|&p| on_support(plane, p, cfg.residual_tol));
    }
    if let Some(hit) = try_analytic_fast_path(p0, a, b, max_disp) {
        if let Some(ok) = verify_intersection_point(
            hit,
            p0,
            &mut |p| a.eval_implicit_world(p),
            &mut |p| b.eval_implicit_world(p),
            cfg,
        ) {
            return (on_support(a, ok, cfg.residual_tol) && on_support(b, ok, cfg.residual_tol)).then_some(ok);
        }
    }
    solve_normalized_pair(p0, |p| a.eval_implicit_world(p), |p| b.eval_implicit_world(p), cfg)
        .filter(|&p| on_support(a, p, cfg.residual_tol) && on_support(b, p, cfg.residual_tol))
}

pub(super) fn on_support(surface: &SurfaceInstance, p: DVec3, tol: f64) -> bool {
    if let SurfaceGeometry::Frustum { center, z_range, .. } = surface.geometry.as_ref() {
        let local = surface.placement.to_local_point(p) - *center;
        let z_tol = tol * surface.placement.inv.transpose().transform_vector3(DVec3::Z).length();
        if !local.is_finite() || local.z < z_range.0 - z_tol || local.z > z_range.1 + z_tol {
            return false;
        }
    }
    surface
        .chart
        .as_ref()
        .is_none_or(|chart| chart.clip_planes.iter().all(|&plane| crate::geometry::clip::distance(plane, p) >= -tol))
}

/// A triangulated grid can seed a bilinear solve only in the source cell.
/// Grid lines and periodic seams do not uniquely identify a derivative.
pub(super) fn grid_plane_hit(
    surface: &SurfaceInstance,
    plane: &SurfaceInstance,
    seed: glam::DVec2,
    start: DVec3,
    budget: f64,
) -> Option<DVec3> {
    use glam::DVec2;
    let SurfaceGeometry::SampledGrid(grid) = surface.geometry.as_ref() else { return None };
    let origin = DVec2::new(grid.u_range.0, grid.v_range.0);
    let range = DVec2::new(grid.u_range.1, grid.v_range.1) - origin;
    if grid.u_count < 2 || grid.v_count < 2 || grid.u_count.checked_mul(grid.v_count) != Some(grid.points.len()) {
        return None;
    }
    let size = DVec2::new((grid.u_count - 1) as f64, (grid.v_count - 1) as f64);
    let cell = |uv: DVec2| (uv - origin) * size / range;
    let base = cell(seed).floor();
    let guard = crate::tolerance::parametric::UV_SEAM_EPS;
    let cfg = LocalSolveConfig::for_seam(budget);
    let mut uv = seed;
    for _ in 0..cfg.max_iters {
        let tile = cell(uv);
        let delta = tile - base;
        if !tile.is_finite()
            || tile.min_element() < 0.
            || tile.cmpge(size).any()
            || delta.min_element() <= guard
            || delta.max_element() >= 1. - guard
        {
            return None;
        }
        let (q, du, dv) = grid.eval_bilinear_partials(uv.x, uv.y)?;
        let p = surface.placement.to_world_point(q);
        let a = surface.placement.mat.transform_vector3(du);
        let b = surface.placement.mat.transform_vector3(dv);
        let n = a.cross(b).try_normalize()?;
        let e = plane.eval_implicit_world(p)?;
        if n.cross(e.grad_world).length_squared() < cfg.min_sin2 {
            return None;
        }
        if e.f_world.abs() <= seam::ANALYTIC_CONVERGE_EPS {
            let recovered = surface.curve_uv(p, Some(seed)).ok()?;
            let offset = (cell(recovered) - tile).abs().max_element();
            let residual = surface.eval_uv(recovered.x, recovered.y)?.0.distance(p);
            return (offset <= guard
                && residual <= cfg.residual_tol
                && start.distance(p) <= budget
                && on_support(surface, p, cfg.residual_tol))
            .then_some(p);
        }
        let gradient = DVec2::new(a.dot(e.grad_world), b.dot(e.grad_world));
        uv -= gradient * (e.f_world / gradient.length_squared());
    }
    None
}

#[test]
fn bilinear_plane_respects_seed_cell_and_placement() {
    let m = crate::TriMesh3D::from_param_grid(crate::ParamSurfaceGrid {
        points: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 1.]],
        normals: vec![],
        u_count: 2,
        v_count: 2,
        u_range: (0., 1.),
        v_range: (0., 1.),
        u_periodic: false,
        v_periodic: false,
    })
    .translate(DVec3::Z)
    .unwrap();
    let surface = m.primary_chart().unwrap();
    let plane = SurfaceInstance::plane(DVec3::X, -0.5);
    let p = DVec3::new(0.5, 0.5, 1.5);
    let solve = |uv| grid_plane_hit(surface, &plane, uv, p, 0.4);
    assert_eq!(solve(glam::DVec2::splat(0.5)), Some(DVec3::new(0.5, 0.5, 1.25)));
    assert_eq!(solve(glam::DVec2::ZERO), None);
}

#[test]
fn grid_line_needs_a_regular_transverse_hit_on_both_sides() {
    let mesh = |z| {
        crate::TriMesh3D::from_param_grid(crate::ParamSurfaceGrid {
            points: vec![[0., 0., 0.], [1., 0., 0.], [2., 0., z], [0., 1., 0.], [1., 1., 0.], [2., 1., z]],
            normals: vec![[0., 0., 1.]; 6],
            u_count: 3,
            v_count: 2,
            u_range: (0., 2.),
            v_range: (0., 1.),
            u_periodic: false,
            v_periodic: false,
        })
    };
    let p = DVec3::new(1., 0.5, 0.);
    let plane = SurfaceInstance::plane(DVec3::Y, -0.5);
    let gentle = mesh(0.1);
    let grid = gentle.primary_chart().unwrap();
    assert_eq!(project_to_surface_pair(p, grid, &plane, 0.1), Some(p));
    let fold = mesh(2.);
    assert!(project_to_surface_pair(p, &plane, fold.primary_chart().unwrap(), 0.1).is_none());
    let tangent = SurfaceInstance::plane(DVec3::Z, 0.);
    assert!(project_to_surface_pair(p, grid, &tangent, 0.1).is_none());
}
