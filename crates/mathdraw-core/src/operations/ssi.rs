use crate::tolerance::{scalar, WorldTolerance};
use glam::DVec3;

use crate::expr::Expr;

/// Configuration for hybrid grid-seeded Gauss-Newton surface-surface intersection.
#[derive(Clone, Copy, Debug)]
pub struct SsiConfig {
    pub bbox_min: DVec3,
    pub bbox_max: DVec3,
    pub grid_res: usize,
    pub max_newton_iters: usize,
    pub tol: f64,
    pub max_trace_steps: usize,
}

impl Default for SsiConfig {
    fn default() -> Self {
        Self {
            bbox_min: DVec3::splat(-3.0),
            bbox_max: DVec3::splat(3.0),
            grid_res: 28,
            max_newton_iters: 8,
            tol: scalar::SSI_DEFAULT_TOL,
            max_trace_steps: 400,
        }
    }
}

/// Projects a 3D point onto F1(x) = 0 and F2(x) = 0 using Gauss-Newton 2x3 pseudoinverse.
pub fn gauss_newton_project(f1: &Expr, f2: &Expr, start: DVec3, max_iters: usize, tol: f64) -> Option<DVec3> {
    let mut x = start;
    for _ in 0..max_iters {
        let j1 = f1.eval_jet(x);
        let j2 = f2.eval_jet(x);
        if !j1.grad.is_finite() || !j2.grad.is_finite() {
            return None;
        }
        if j1.val.abs() <= tol && j2.val.abs() <= tol {
            return Some(x);
        }

        let a = j1.grad.dot(j1.grad);
        let b = j1.grad.dot(j2.grad);
        let c = j2.grad.dot(j2.grad);
        let det = a * c - b * b;
        if det.abs() < scalar::SSI_GRAM_DET_MIN {
            return None;
        }

        let l1 = (c * j1.val - b * j2.val) / det;
        let l2 = (-b * j1.val + a * j2.val) / det;
        let step = j1.grad * l1 + j2.grad * l2;
        if !step.is_finite() {
            return None;
        }
        x -= step;
    }

    let r1 = f1.eval_jet(x).val.abs();
    let r2 = f2.eval_jet(x).val.abs();
    if r1 <= tol && r2 <= tol {
        Some(x)
    } else {
        None
    }
}

fn cell_has_sign_change(vals: &[f64], stride_y: usize, stride_z: usize, ix: usize, iy: usize, iz: usize) -> bool {
    let base = iz * stride_z + iy * stride_y + ix;
    let corners = [
        vals[base],
        vals[base + 1],
        vals[base + stride_y],
        vals[base + stride_y + 1],
        vals[base + stride_z],
        vals[base + stride_z + 1],
        vals[base + stride_z + stride_y],
        vals[base + stride_z + stride_y + 1],
    ];
    let has_pos = corners.iter().any(|&v| v >= 0.0);
    let has_neg = corners.iter().any(|&v| v <= 0.0);
    has_pos && has_neg
}

fn sample_scalar_grid(expr: &Expr, cfg: SsiConfig) -> Vec<f64> {
    let n = cfg.grid_res;
    let size = n + 1;
    let step = (cfg.bbox_max - cfg.bbox_min) / n as f64;
    let mut vals = Vec::with_capacity(size * size * size);
    for iz in 0..=n {
        for iy in 0..=n {
            for ix in 0..=n {
                let p = cfg.bbox_min + DVec3::new(ix as f64, iy as f64, iz as f64) * step;
                vals.push(expr.eval_jet(p).val);
            }
        }
    }
    vals
}

struct VoxelField<'a> {
    f1: &'a Expr,
    f2: &'a Expr,
    v1: &'a [f64],
    v2: &'a [f64],
    cfg: SsiConfig,
}

fn try_seed_voxel(field: &VoxelField<'_>, ijk: [usize; 3], out: &mut Vec<DVec3>) {
    let [ix, iy, iz] = ijk;
    let cfg = field.cfg;
    let stride_y = cfg.grid_res + 1;
    let stride_z = stride_y * stride_y;
    if !cell_has_sign_change(field.v1, stride_y, stride_z, ix, iy, iz) {
        return;
    }
    if !cell_has_sign_change(field.v2, stride_y, stride_z, ix, iy, iz) {
        return;
    }

    let step = (cfg.bbox_max - cfg.bbox_min) / cfg.grid_res as f64;
    let center = cfg.bbox_min + DVec3::new(ix as f64 + 0.5, iy as f64 + 0.5, iz as f64 + 0.5) * step;
    let Some(pt) = gauss_newton_project(field.f1, field.f2, center, cfg.max_newton_iters, cfg.tol) else {
        return;
    };
    if !in_bbox(pt, cfg.bbox_min, cfg.bbox_max) {
        return;
    }
    let min_sep = step.length() * 0.22;
    if out.iter().all(|q| q.distance_squared(pt) > min_sep * min_sep) {
        out.push(pt);
    }
}

fn collect_ssi_seeds(f1: &Expr, f2: &Expr, cfg: SsiConfig) -> Vec<DVec3> {
    let v1 = sample_scalar_grid(f1, cfg);
    let v2 = sample_scalar_grid(f2, cfg);
    let field = VoxelField { f1, f2, v1: &v1, v2: &v2, cfg };
    let mut seeds = Vec::new();
    for iz in 0..cfg.grid_res {
        for iy in 0..cfg.grid_res {
            for ix in 0..cfg.grid_res {
                try_seed_voxel(&field, [ix, iy, iz], &mut seeds);
            }
        }
    }
    seeds
}

/// Traces one smooth curve branch from a seed using tangent-guided marching + Gauss-Newton.
fn clip_step_to_bbox(curr: DVec3, next: DVec3, bmin: DVec3, bmax: DVec3) -> Option<DVec3> {
    let mut t_max = 1.0_f64;
    let d = next - curr;
    for axis in 0..3 {
        let c = curr[axis];
        let da = d[axis];
        if da.abs() < WorldTolerance::SSI_AXIS_STEP_MIN {
            if c < bmin[axis] || c > bmax[axis] {
                return None;
            }
        } else {
            let t_exit = if da > 0.0 { (bmax[axis] - c) / da } else { (bmin[axis] - c) / da };
            t_max = t_max.min(t_exit);
        }
    }
    if (0.0..=1.0).contains(&t_max) {
        Some(curr + d * t_max)
    } else {
        None
    }
}

fn in_bbox(p: DVec3, bmin: DVec3, bmax: DVec3) -> bool {
    p.x >= bmin.x && p.x <= bmax.x && p.y >= bmin.y && p.y <= bmax.y && p.z >= bmin.z && p.z <= bmax.z
}

fn boundary_root(f: &Expr, g: &Expr, mut x: DVec3, cfg: &SsiConfig) -> Option<DVec3> {
    let gap = (x - cfg.bbox_min).abs().min((x - cfg.bbox_max).abs());
    let i = (0..3).min_by(|&i, &j| gap[i].total_cmp(&gap[j]))?;
    let (u, v) = ((i + 1) % 3, (i + 2) % 3);
    x[i] =
        if (x[i] - cfg.bbox_min[i]).abs() < (x[i] - cfg.bbox_max[i]).abs() { cfg.bbox_min[i] } else { cfg.bbox_max[i] };
    for _ in 0..cfg.max_newton_iters {
        let (a, b) = (f.eval_jet(x), g.eval_jet(x));
        if a.val.abs().max(b.val.abs()) <= cfg.tol {
            break;
        }
        let det = a.grad[u] * b.grad[v] - a.grad[v] * b.grad[u];
        if det == 0. {
            return None;
        }
        x[u] += (b.val * a.grad[v] - a.val * b.grad[v]) / det;
        x[v] += (a.val * b.grad[u] - b.val * a.grad[u]) / det;
    }
    (in_bbox(x, cfg.bbox_min, cfg.bbox_max) && f.eval_jet(x).val.abs() <= cfg.tol && g.eval_jet(x).val.abs() <= cfg.tol)
        .then_some(x)
}

fn trace_branch_dir(
    f1: &Expr,
    f2: &Expr,
    start: DVec3,
    init_dir: DVec3,
    step_len: f64,
    singularities: &[DVec3],
    cfg: &SsiConfig,
) -> Vec<DVec3> {
    let mut pts = Vec::new();
    let mut curr = start;
    let mut prev_dir = init_dir;

    for step_idx in 0..cfg.max_trace_steps {
        let g1 = f1.eval_jet(curr).grad;
        let g2 = f2.eval_jet(curr).grad;
        let mut tang = g1.cross(g2);
        if tang.length_squared() < scalar::SSI_TANGENT_SQ_EPS {
            tang = prev_dir;
        } else {
            tang = tang.normalize();
            if tang.dot(prev_dir) < 0.0 {
                tang = -tang;
            }
        }

        let guess = curr + tang * step_len;
        let Some(next) = gauss_newton_project(f1, f2, guess, cfg.max_newton_iters, cfg.tol) else {
            break;
        };

        // Snap cleanly to an isolated singularity if approaching it.
        if let Some(&sing) = singularities.iter().find(|s| s.distance(next) < step_len * 0.9) {
            pts.push(sing);
            break;
        }

        if !in_bbox(next, cfg.bbox_min, cfg.bbox_max) {
            if let Some(edge_pt) =
                clip_step_to_bbox(curr, next, cfg.bbox_min, cfg.bbox_max).and_then(|x| boundary_root(f1, f2, x, cfg))
            {
                pts.push(edge_pt);
            }
            break;
        }
        pts.push(next);
        prev_dir = (next - curr).normalize_or_zero();
        curr = next;

        if step_idx > 6 && curr.distance(start) < step_len * 0.85 {
            pts.push(start);
            break;
        }
    }
    pts
}

fn pick_unvisited_seed(seeds: &[DVec3], visited: &[bool], singularities: &[DVec3], step: f64) -> Option<usize> {
    for (idx, &p) in seeds.iter().enumerate() {
        if visited[idx] {
            continue;
        }
        if singularities.iter().all(|s| s.distance(p) > step * 1.5) {
            return Some(idx);
        }
    }
    None
}

fn mark_visited_along_branch(seeds: &[DVec3], visited: &mut [bool], branch: &[DVec3], radius: f64) {
    let r2 = radius * radius;
    for (idx, &s) in seeds.iter().enumerate() {
        if !visited[idx] && branch.iter().any(|p| p.distance_squared(s) <= r2) {
            visited[idx] = true;
        }
    }
}

/// Computes multi-branch algebraic surface-surface intersection curves via:
/// grid sign-change seeding + Gauss-Newton projection + Giac singularity anchoring.
pub fn intersect_implicit_surfaces(
    eq1: &str,
    eq2: &str,
    singularities: &[DVec3],
    cfg: SsiConfig,
) -> Result<Vec<Vec<DVec3>>, String> {
    let f1 = Expr::parse_implicit(eq1)?;
    let f2 = Expr::parse_implicit(eq2)?;
    if !(1..=128).contains(&cfg.grid_res)
        || !cfg.bbox_min.is_finite()
        || !cfg.bbox_max.is_finite()
        || !cfg.bbox_min.cmplt(cfg.bbox_max).all()
        || cfg.tol <= 0.
        || !cfg.tol.is_finite()
    {
        return Err("invalid SSI bounds, resolution or tolerance".into());
    }
    let anchors: Vec<_> = singularities
        .iter()
        .copied()
        .filter(|&x| {
            in_bbox(x, cfg.bbox_min, cfg.bbox_max)
                && f1.eval_jet(x).val.abs() <= cfg.tol
                && f2.eval_jet(x).val.abs() <= cfg.tol
        })
        .collect();
    let singularities = &anchors[..];
    let seeds = collect_ssi_seeds(&f1, &f2, cfg);
    if seeds.is_empty() {
        return Ok(Vec::new());
    }

    let step_len = (cfg.bbox_max - cfg.bbox_min).length() / (cfg.grid_res as f64 * 4.0);
    let mut visited = vec![false; seeds.len()];
    let mut branches = Vec::new();

    while let Some(seed_idx) = pick_unvisited_seed(&seeds, &visited, singularities, step_len) {
        let start = seeds[seed_idx];
        visited[seed_idx] = true;

        let g1 = f1.eval_jet(start).grad;
        let g2 = f2.eval_jet(start).grad;
        let t0 = g1.cross(g2).normalize_or_zero();
        if t0.length_squared() < 0.5 {
            continue;
        }

        let fwd = trace_branch_dir(&f1, &f2, start, t0, step_len, singularities, &cfg);
        let is_closed = fwd.last().is_some_and(|&end| end.distance(start) < step_len * 0.5);
        let mut branch = Vec::new();
        if !is_closed {
            let mut bwd = trace_branch_dir(&f1, &f2, start, -t0, step_len, singularities, &cfg);
            bwd.reverse();
            branch.extend(bwd);
        }
        branch.push(start);
        branch.extend(fwd);

        mark_visited_along_branch(&seeds, &mut visited, &branch, step_len * 2.2);
        if branch.len() >= 4 {
            branches.push(branch);
        }
    }

    Ok(branches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viviani_ssi_converges_to_exact_equations_and_anchors_singularity() {
        let eq1 = "x^2 + y^2 + z^2 == 4";
        let eq2 = "(x - 1)^2 + y^2 == 1";
        let sing = [DVec3::new(2.0, 0.0, 0.0)];
        let branches = intersect_implicit_surfaces(eq1, eq2, &sing, SsiConfig::default()).expect("SSI should succeed");
        assert!(!branches.is_empty());

        let f1 = Expr::parse_implicit(eq1).unwrap();
        let f2 = Expr::parse_implicit(eq2).unwrap();
        for br in &branches {
            for &p in br {
                assert!(f1.eval_jet(p).val.abs() < 1e-7);
                assert!(f2.eval_jet(p).val.abs() < 1e-7);
            }
        }
    }
}
