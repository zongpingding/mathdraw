use crate::expr::{Expr, NumericFunction, NumericWorkspace, ScalarFunction};
use crate::surface::{normalize_implicit_eval, ImplicitEval};
use crate::tolerance::{scalar, WorldTolerance};
use glam::DVec3;

/// Configuration for hybrid grid-seeded Gauss-Newton surface-surface intersection.
#[derive(Clone, Copy, Debug)]
pub struct SsiSpec {
    pub bbox_min: DVec3,
    pub bbox_max: DVec3,
    pub grid_res: usize,
    pub max_newton_iters: usize,
    pub tol: f64,
    pub max_trace_steps: usize,
}

impl Default for SsiSpec {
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

fn compile_xyz_expr(expr: &Expr) -> Result<NumericFunction, String> {
    let vars = vec!["x".to_string(), "y".to_string(), "z".to_string()];
    let sf = ScalarFunction::new(vars, expr.clone()).map_err(|e| e.to_string())?;
    sf.compile().map_err(|e| e.to_string())
}

fn eval_compiled_normalized(func: &NumericFunction, p: DVec3, ws: &mut NumericWorkspace) -> Option<ImplicitEval> {
    let j = func.eval_jet3_with(p, ws).ok()?;
    normalize_implicit_eval(j.val, j.grad)
}

fn gauss_newton_project_compiled(
    f1: &NumericFunction,
    f2: &NumericFunction,
    start: DVec3,
    max_iters: usize,
    tol: f64,
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
) -> Option<DVec3> {
    let cfg = crate::operations::intersection::LocalSolveConfig {
        max_iters,
        residual_tol: tol.max(crate::tolerance::seam::SSI_RESIDUAL_TOL_FLOOR),
        max_disp: f64::INFINITY,
        min_sin2: scalar::SSI_GRAM_DET_MIN,
    };
    crate::operations::intersection::solve_normalized_pair(
        start,
        |p| eval_compiled_normalized(f1, p, ws1),
        |p| eval_compiled_normalized(f2, p, ws2),
        cfg,
    )
}

/// Projects a 3D point onto F1(x) = 0 and F2(x) = 0 using the shared normalized Gauss-Newton solver.
pub fn gauss_newton_project(f1: &Expr, f2: &Expr, start: DVec3, max_iters: usize, tol: f64) -> Option<DVec3> {
    let c1 = compile_xyz_expr(f1).ok()?;
    let c2 = compile_xyz_expr(f2).ok()?;
    let mut ws1 = NumericWorkspace::for_function(&c1);
    let mut ws2 = NumericWorkspace::for_function(&c2);
    gauss_newton_project_compiled(&c1, &c2, start, max_iters, tol, &mut ws1, &mut ws2)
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
    if !corners.iter().all(|v| v.is_finite()) {
        return false;
    }
    let has_pos = corners.iter().any(|&v| v >= 0.0);
    let has_neg = corners.iter().any(|&v| v <= 0.0);
    has_pos && has_neg
}

fn sample_scalar_grid(func: &NumericFunction, cfg: SsiSpec, ws: &mut NumericWorkspace) -> Vec<f64> {
    let n = cfg.grid_res;
    let size = n + 1;
    let step = (cfg.bbox_max - cfg.bbox_min) / n as f64;
    let mut vals = Vec::with_capacity(size * size * size);
    for iz in 0..=n {
        let z = cfg.bbox_min.z + iz as f64 * step.z;
        for iy in 0..=n {
            let y = cfg.bbox_min.y + iy as f64 * step.y;
            for ix in 0..=n {
                let x = cfg.bbox_min.x + ix as f64 * step.x;
                let v = func.eval_with(&[x, y, z], ws).unwrap_or(f64::NAN);
                vals.push(v);
            }
        }
    }
    vals
}

struct VoxelField<'a> {
    f1: &'a NumericFunction,
    f2: &'a NumericFunction,
    v1: &'a [f64],
    v2: &'a [f64],
    cfg: SsiSpec,
}

fn try_seed_voxel(
    field: &VoxelField<'_>,
    ijk: [usize; 3],
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
    out: &mut Vec<DVec3>,
) {
    let [ix, iy, iz] = ijk;
    let cfg = field.cfg;
    let stride_y = cfg.grid_res + 1;
    let stride_z = stride_y * stride_y;
    if !cell_has_sign_change(field.v1, stride_y, stride_z, ix, iy, iz)
        || !cell_has_sign_change(field.v2, stride_y, stride_z, ix, iy, iz)
    {
        return;
    }

    let step = (cfg.bbox_max - cfg.bbox_min) / cfg.grid_res as f64;
    let center = cfg.bbox_min + DVec3::new(ix as f64 + 0.5, iy as f64 + 0.5, iz as f64 + 0.5) * step;
    let Some(pt) = gauss_newton_project_compiled(field.f1, field.f2, center, cfg.max_newton_iters, cfg.tol, ws1, ws2)
    else {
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

fn collect_ssi_seeds(
    f1: &NumericFunction,
    f2: &NumericFunction,
    cfg: SsiSpec,
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
) -> Vec<DVec3> {
    let v1 = sample_scalar_grid(f1, cfg, ws1);
    let v2 = sample_scalar_grid(f2, cfg, ws2);
    let field = VoxelField { f1, f2, v1: &v1, v2: &v2, cfg };
    let mut seeds = Vec::new();
    for iz in 0..cfg.grid_res {
        for iy in 0..cfg.grid_res {
            for ix in 0..cfg.grid_res {
                try_seed_voxel(&field, [ix, iy, iz], ws1, ws2, &mut seeds);
            }
        }
    }
    seeds
}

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
    (0.0..=1.0).contains(&t_max).then_some(curr + d * t_max)
}

fn in_bbox(p: DVec3, bmin: DVec3, bmax: DVec3) -> bool {
    p.x >= bmin.x && p.x <= bmax.x && p.y >= bmin.y && p.y <= bmax.y && p.z >= bmin.z && p.z <= bmax.z
}

fn boundary_root(
    f: &NumericFunction,
    g: &NumericFunction,
    mut x: DVec3,
    cfg: &SsiSpec,
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
) -> Option<DVec3> {
    let gap = (x - cfg.bbox_min).abs().min((x - cfg.bbox_max).abs());
    let i = (0..3).min_by(|&i, &j| gap[i].total_cmp(&gap[j]))?;
    let (u, v) = ((i + 1) % 3, (i + 2) % 3);
    x[i] =
        if (x[i] - cfg.bbox_min[i]).abs() < (x[i] - cfg.bbox_max[i]).abs() { cfg.bbox_min[i] } else { cfg.bbox_max[i] };
    for _ in 0..cfg.max_newton_iters {
        let a = eval_compiled_normalized(f, x, ws1)?;
        let b = eval_compiled_normalized(g, x, ws2)?;
        if a.f_world.abs().max(b.f_world.abs()) <= cfg.tol {
            break;
        }
        let det = a.grad_world[u] * b.grad_world[v] - a.grad_world[v] * b.grad_world[u];
        if !det.is_finite() || det.abs() <= scalar::SSI_GRAM_DET_MIN {
            return None;
        }
        x[u] += (b.f_world * a.grad_world[v] - a.f_world * b.grad_world[v]) / det;
        x[v] += (a.f_world * b.grad_world[u] - b.f_world * a.grad_world[u]) / det;
        if !x.is_finite() {
            return None;
        }
    }
    if !in_bbox(x, cfg.bbox_min, cfg.bbox_max) {
        return None;
    }
    let a = eval_compiled_normalized(f, x, ws1)?;
    let b = eval_compiled_normalized(g, x, ws2)?;
    (a.f_world.abs() <= cfg.tol && b.f_world.abs() <= cfg.tol).then_some(x)
}

struct SsiTraceCtx<'a> {
    f1: &'a NumericFunction,
    f2: &'a NumericFunction,
    step_len: f64,
    singularities: &'a [DVec3],
    cfg: &'a SsiSpec,
}

impl SsiTraceCtx<'_> {
    fn tangent(&self, p: DVec3, ws1: &mut NumericWorkspace, ws2: &mut NumericWorkspace) -> Option<DVec3> {
        let a = eval_compiled_normalized(self.f1, p, ws1)?;
        let b = eval_compiled_normalized(self.f2, p, ws2)?;
        let cross = a.grad_world.cross(b.grad_world);
        (cross.length_squared() >= scalar::SSI_GRAM_DET_MIN).then_some(cross)
    }

    fn advance(
        &self,
        curr: DVec3,
        direction: DVec3,
        mut step: f64,
        ws1: &mut NumericWorkspace,
        ws2: &mut NumericWorkspace,
    ) -> Option<(DVec3, DVec3, f64)> {
        let tol = self.cfg.tol.max(crate::tolerance::seam::SSI_RESIDUAL_TOL_FLOOR);
        for _ in 0..=scalar::SSI_STEP_HALVINGS {
            let guess = curr + direction * step;
            let projected =
                gauss_newton_project_compiled(self.f1, self.f2, guess, self.cfg.max_newton_iters, tol, ws1, ws2);
            if let Some(next) = projected.filter(|p| p.distance(guess) <= step * scalar::SSI_CORRECTION_RATIO) {
                let cross = self.tangent(next, ws1, ws2)?;
                // Residual alone cannot distinguish a tiny regular loop from an
                // isolated contact. Require a resolved transverse displacement.
                if step * cross.length() <= tol * scalar::SSI_RESOLUTION_FACTOR {
                    return None;
                }
                let tangent = cross.normalize();
                let alignment = tangent.dot(direction);
                if alignment.abs() >= scalar::SSI_TURN_COS_MIN {
                    return Some((next, tangent * alignment.signum(), step));
                }
            }
            step *= 0.5;
        }
        None
    }
}

fn trace_branch_dir(
    ctx: &SsiTraceCtx<'_>,
    start: DVec3,
    init_dir: DVec3,
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
) -> Vec<DVec3> {
    let mut pts = Vec::new();
    let mut curr = start;
    let mut dir = init_dir;
    let mut step = ctx.step_len;

    for _ in 0..ctx.cfg.max_trace_steps {
        let Some((next, tangent, accepted)) = ctx.advance(curr, dir, step, ws1, ws2) else { break };
        if let Some(&sing) = ctx.singularities.iter().find(|s| s.distance(next) < accepted * scalar::SSI_ANCHOR_RATIO) {
            pts.push(sing);
            break;
        }
        if !in_bbox(next, ctx.cfg.bbox_min, ctx.cfg.bbox_max) {
            if let Some(edge_pt) = clip_step_to_bbox(curr, next, ctx.cfg.bbox_min, ctx.cfg.bbox_max)
                .and_then(|x| boundary_root(ctx.f1, ctx.f2, x, ctx.cfg, ws1, ws2))
            {
                pts.push(edge_pt);
            }
            break;
        }

        // Close on the first aligned return from behind the starting normal
        // plane. Do not append an overshooting point and retrace a chord.
        let offset = next - start;
        if pts.len() >= 2
            && (curr - start).dot(init_dir) < 0.0
            && offset.length() < accepted * scalar::SSI_CLOSE_RATIO
            && tangent.dot(init_dir) >= scalar::SSI_TURN_COS_MIN
        {
            if offset.dot(init_dir) < 0.0 && offset.length() > accepted * scalar::SSI_CORRECTION_RATIO {
                pts.push(next);
            }
            pts.push(start);
            break;
        }
        pts.push(next);
        curr = next;
        dir = tangent;
        step = (accepted * 2.0).min(ctx.step_len);
    }
    pts
}

fn pick_unvisited_seed(seeds: &[DVec3], visited: &[bool], singularities: &[DVec3], step: f64) -> Option<usize> {
    for (idx, &p) in seeds.iter().enumerate() {
        if !visited[idx] && singularities.iter().all(|s| s.distance(p) > step * 1.5) {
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

fn point_satisfies_surface(func: &NumericFunction, p: DVec3, tol: f64, ws: &mut NumericWorkspace) -> bool {
    let Ok(j) = func.eval_jet3_with(p, ws) else {
        return false;
    };
    if let Some(ev) = normalize_implicit_eval(j.val, j.grad) {
        ev.f_world.abs() <= tol
    } else {
        j.grad == DVec3::ZERO && j.val == 0.0
    }
}

fn validate_single_singularity(
    point: [f64; 3],
    c1: &NumericFunction,
    c2: &NumericFunction,
    tol: f64,
    ws1: &mut NumericWorkspace,
    ws2: &mut NumericWorkspace,
) -> Result<(), String> {
    if !point.iter().all(|v| v.is_finite()) {
        return Err("invalid singularity candidate: non-finite coordinates".into());
    }
    let p = DVec3::from_array(point);
    let j1 = c1.eval_jet3_with(p, ws1).map_err(|_| "invalid singularity candidate: f1 domain/derivative error")?;
    let j2 = c2.eval_jet3_with(p, ws2).map_err(|_| "invalid singularity candidate: f2 domain/derivative error")?;
    let e1 = normalize_implicit_eval(j1.val, j1.grad);
    let e2 = normalize_implicit_eval(j2.val, j2.grad);

    match (e1, e2) {
        (Some(a), Some(b)) => {
            if a.f_world.abs() > tol || b.f_world.abs() > tol {
                return Err("invalid singularity candidate: surface residual exceeds tolerance".into());
            }
            let sin2 = a.grad_world.cross(b.grad_world).length_squared();
            let rank_tol_sq = scalar::SSI_GRAM_DET_MIN;
            if !sin2.is_finite() || sin2 > rank_tol_sq {
                return Err("invalid singularity candidate: regular transverse intersection point".into());
            }
            Ok(())
        }
        (a_opt, b_opt) => {
            let a_ok = match a_opt {
                Some(a) => a.f_world.abs() <= tol,
                None => j1.grad == DVec3::ZERO && j1.val == 0.0,
            };
            let b_ok = match b_opt {
                Some(b) => b.f_world.abs() <= tol,
                None => j2.grad == DVec3::ZERO && j2.val == 0.0,
            };
            if a_ok && b_ok {
                Ok(())
            } else {
                Err("invalid singularity candidate: degenerate residual or non-finite gradient".into())
            }
        }
    }
}

/// Validates and deduplicates symbolic SSI singularity candidates against parsed implicit equations.
/// Regular points are checked via scale-invariant normalized world residual and rank deficiency
/// `||n1 x n2||^2 <= SSI_GRAM_DET_MIN`. Exact zero-gradient points are handled in a
/// separate degenerate branch verifying zero value without fabricating a unit normal.
pub fn validate_ssi_singularity_candidates(
    points: Vec<[f64; 3]>,
    f1: &Expr,
    f2: &Expr,
    tol: f64,
) -> Result<Vec<[f64; 3]>, String> {
    if points.len() > 4096 {
        return Err("too many candidates".into());
    }
    if !tol.is_finite() || tol <= 0.0 {
        return Err("invalid singularity tolerance".into());
    }
    let c1 = compile_xyz_expr(f1)?;
    let c2 = compile_xyz_expr(f2)?;
    let mut ws1 = NumericWorkspace::for_function(&c1);
    let mut ws2 = NumericWorkspace::for_function(&c2);
    let mut accepted = Vec::new();
    for point in points {
        validate_single_singularity(point, &c1, &c2, tol, &mut ws1, &mut ws2)?;
        if !accepted.iter().any(|q: &[f64; 3]| (0..3).all(|i| (q[i] - point[i]).abs() <= tol)) {
            accepted.push(point);
        }
    }
    Ok(accepted)
}

/// Computes multi-branch algebraic surface-surface intersection curves from implicit equation strings.
pub fn intersect_implicit_surfaces(
    eq1: &str,
    eq2: &str,
    singularities: &[DVec3],
    cfg: SsiSpec,
) -> Result<Vec<Vec<DVec3>>, String> {
    let f1 = Expr::parse_implicit(eq1)?;
    let f2 = Expr::parse_implicit(eq2)?;
    intersect_implicit_exprs(&f1, &f2, singularities, cfg)
}

/// Computes multi-branch algebraic surface-surface intersection curves from parsed `Expr` ASTs.
pub fn intersect_implicit_exprs(
    f1: &Expr,
    f2: &Expr,
    singularities: &[DVec3],
    cfg: SsiSpec,
) -> Result<Vec<Vec<DVec3>>, String> {
    cfg.validate()?;
    let c1 = compile_xyz_expr(f1)?;
    let c2 = compile_xyz_expr(f2)?;
    let mut ws1 = NumericWorkspace::for_function(&c1);
    let mut ws2 = NumericWorkspace::for_function(&c2);

    let anchors: Vec<_> = singularities
        .iter()
        .copied()
        .filter(|&x| {
            in_bbox(x, cfg.bbox_min, cfg.bbox_max)
                && point_satisfies_surface(&c1, x, cfg.tol, &mut ws1)
                && point_satisfies_surface(&c2, x, cfg.tol, &mut ws2)
        })
        .collect();
    let singularities = &anchors[..];
    let seeds = collect_ssi_seeds(&c1, &c2, cfg, &mut ws1, &mut ws2);
    if seeds.is_empty() {
        return Ok(Vec::new());
    }

    let step_len = (cfg.bbox_max - cfg.bbox_min).length() / (cfg.grid_res as f64 * 4.0);
    let mut visited = vec![false; seeds.len()];
    let mut branches = Vec::new();
    let trace_ctx = SsiTraceCtx { f1: &c1, f2: &c2, step_len, singularities, cfg: &cfg };

    while let Some(seed_idx) = pick_unvisited_seed(&seeds, &visited, singularities, step_len) {
        let start = seeds[seed_idx];
        visited[seed_idx] = true;

        let Some(tangent) = trace_ctx.tangent(start, &mut ws1, &mut ws2) else { continue };
        let t0 = tangent.normalize();
        let fwd = trace_branch_dir(&trace_ctx, start, t0, &mut ws1, &mut ws2);
        let is_closed = fwd.last() == Some(&start);
        let mut branch = Vec::new();
        if !is_closed {
            let mut bwd = trace_branch_dir(&trace_ctx, start, -t0, &mut ws1, &mut ws2);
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

impl SsiSpec {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=128).contains(&self.grid_res)
            || self.max_newton_iters == 0
            || self.max_trace_steps == 0
            || !self.bbox_min.is_finite()
            || !self.bbox_max.is_finite()
            || !self.bbox_min.cmplt(self.bbox_max).all()
            || self.tol <= 0.0
            || !self.tol.is_finite()
        {
            return Err("invalid SSI bounds, resolution or tolerance".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sphere_pair(distance: f64, span: f64, res: usize, tol: f64) -> Vec<Vec<DVec3>> {
        let cfg = SsiSpec {
            bbox_min: DVec3::splat(-span),
            bbox_max: DVec3::splat(span),
            grid_res: res,
            max_newton_iters: if tol == 1e-10 { 12 } else { 14 },
            tol,
            max_trace_steps: 4000,
        };
        let h = distance / 2.0;
        intersect_implicit_surfaces(&format!("x^2+y^2+(z+{h})^2-1"), &format!("x^2+y^2+(z-{h})^2-1"), &[], cfg).unwrap()
    }

    #[test]
    fn near_tangent_loops_close_once_in_order() {
        for (d, span, res, tol) in [(1.9999, 2.5, 24, 1e-10), (1.999999, 1.2, 96, 1e-8), (1.9999, 0.03, 24, 1e-8)] {
            let branches = sphere_pair(d, span, res, tol);
            assert_eq!(branches.len(), 1);
            let br = &branches[0];
            assert_eq!(br.first(), br.last());
            let mut turns = 0.0;
            let mut length = 0.0;
            for pair in br.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                turns += a.cross(b).z.atan2(a.dot(b)).abs();
                length += a.distance(b);
                assert!(a.z.abs() <= tol);
                assert!((a.length_squared() + d * d / 4.0 - 1.0).abs() <= 2.1 * tol);
            }
            assert!((turns - std::f64::consts::TAU).abs() < 1e-8);
            assert!((length / (std::f64::consts::TAU * (1.0 - d * d / 4.0).sqrt()) - 1.0).abs() < 0.005);
        }
    }

    #[test]
    fn numerical_contact_does_not_trace_spurious_loops() {
        for d in [2.0, 2.000001] {
            for (span, tol) in [(1.2, 1e-8), (0.003, 1e-8), (2.5, 1e-10)] {
                assert!(sphere_pair(d, span, 24, tol).is_empty());
            }
        }
    }

    #[test]
    fn viviani_ssi_converges_to_exact_equations_and_anchors_singularity() {
        let eq1 = "x^2 + y^2 + z^2 == 4";
        let eq2 = "(x - 1)^2 + y^2 == 1";
        let sing = [DVec3::new(2.0, 0.0, 0.0)];
        let branches = intersect_implicit_surfaces(eq1, eq2, &sing, SsiSpec::default()).expect("SSI should succeed");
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
