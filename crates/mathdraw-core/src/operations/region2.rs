//! Regularized 2D point-set regions with boolean ops, path/asset/field constructors, and extrusion.

use std::collections::HashMap;

use glam::DVec2;
use i_overlay::core::fill_rule::FillRule as IoFillRule;
use i_overlay::core::overlay_rule::OverlayRule as IoOverlayRule;
use i_overlay::float::overlay::FloatOverlay;
use serde::{Deserialize, Serialize};

use crate::geometry::tolerance::{region2 as tol, WorldTolerance};
use crate::{Asset2D, AssetFlattenSpec, ExtrudeSpec, MeshVertex, PathCmd, ProfileRegion, TriMesh3D};

/// Winding rule for interpreting raw 2D paths into a regularized region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// Set-theoretic boolean operation on two regularized 2D regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegionOp {
    Union,
    Intersect,
    Difference,
    Xor,
}

/// Point-in-region classification relative to a regularized 2D region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointClass {
    Outside,
    Boundary,
    Inside,
}

impl PointClass {
    pub fn to_u8(self) -> u8 {
        match self {
            Self::Outside => 0,
            Self::Boundary => 1,
            Self::Inside => 2,
        }
    }
}

/// Regularized 2D region stored as canonical components (math Y-up: outer CCW, holes CW).
/// Empty set is represented by `components: vec![]`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Region2Data {
    pub components: Vec<ProfileRegion>,
}

impl Region2Data {
    pub fn empty() -> Self {
        Self { components: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    pub fn signed_area(&self) -> f64 {
        let mut total = 0.0;
        for comp in &self.components {
            total += 0.5 * double_signed_area(&comp.outer);
            for h in &comp.holes {
                total += 0.5 * double_signed_area(h);
            }
        }
        total
    }
}

/// Regular Cartesian grid specification for 2D scalar field sublevel extraction.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Field2Spec {
    pub cols: usize,
    pub rows: usize,
    pub min: [f64; 2],
    pub max: [f64; 2],
}

fn to_io_fill(rule: FillRule) -> IoFillRule {
    match rule {
        FillRule::NonZero => IoFillRule::NonZero,
        FillRule::EvenOdd => IoFillRule::EvenOdd,
    }
}

fn to_io_overlay(op: RegionOp) -> IoOverlayRule {
    match op {
        RegionOp::Union => IoOverlayRule::Union,
        RegionOp::Intersect => IoOverlayRule::Intersect,
        RegionOp::Difference => IoOverlayRule::Difference,
        RegionOp::Xor => IoOverlayRule::Xor,
    }
}

fn double_signed_area(ring: &[[f64; 2]]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let o = ring[0];
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        sum += (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    }
    sum
}

fn bounds_of_rings<'a>(rings: impl Iterator<Item = &'a [[f64; 2]]>) -> Option<([f64; 2], [f64; 2])> {
    let mut lo = [f64::INFINITY, f64::INFINITY];
    let mut hi = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut any = false;
    for ring in rings {
        for &[x, y] in ring {
            lo[0] = lo[0].min(x);
            lo[1] = lo[1].min(y);
            hi[0] = hi[0].max(x);
            hi[1] = hi[1].max(y);
            any = true;
        }
    }
    any.then_some((lo, hi))
}

fn shift_rings(rings: &[Vec<[f64; 2]>], origin: [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    rings.iter().map(|r| r.iter().map(|&[x, y]| [x - origin[0], y - origin[1]]).collect()).collect()
}

fn canonicalize_ring(mut ring: Vec<[f64; 2]>, origin: [f64; 2], is_hole: bool, area_min: f64) -> Option<Vec<[f64; 2]>> {
    for p in &mut ring {
        p[0] += origin[0];
        p[1] += origin[1];
    }
    let area2 = double_signed_area(&ring);
    if ring.len() < 3 || !area2.is_finite() || area2.abs() <= area_min {
        return None;
    }
    if (area2 < 0.0) != is_hole {
        ring.reverse();
    }
    Some(ring)
}

fn shapes_to_region2(shapes: Vec<Vec<Vec<[f64; 2]>>>, origin: [f64; 2], scale: f64) -> Region2Data {
    let area_min = (scale * scale).max(1.0) * tol::RING_DOUBLE_AREA_REL_MIN;
    let mut components = Vec::with_capacity(shapes.len());
    for shape in shapes {
        let mut iter = shape.into_iter();
        let Some(raw_outer) = iter.next() else {
            continue;
        };
        let Some(outer) = canonicalize_ring(raw_outer, origin, false, area_min) else {
            continue;
        };
        let holes = iter.filter_map(|raw| canonicalize_ring(raw, origin, true, area_min)).collect();
        components.push(ProfileRegion { outer, holes });
    }
    Region2Data { components }
}

fn validate_path_cmds(cmds: &[PathCmd]) -> Result<f64, String> {
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = DVec2::splat(f64::NEG_INFINITY);
    let mut touch = |x: f64, y: f64| -> Result<(), String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("non-finite path coordinate".into());
        }
        let p = DVec2::new(x, y);
        lo = lo.min(p);
        hi = hi.max(p);
        Ok(())
    };
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo { x, y } | PathCmd::LineTo { x, y } => touch(x, y)?,
            PathCmd::QuadTo { x1, y1, x, y } => {
                touch(x1, y1)?;
                touch(x, y)?;
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                touch(x1, y1)?;
                touch(x2, y2)?;
                touch(x, y)?;
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, x, y, .. } => {
                if !rx.is_finite() || !ry.is_finite() || !x_rot_deg.is_finite() {
                    return Err("non-finite arc parameter".into());
                }
                touch(x, y)?;
            }
            PathCmd::Close => {}
        }
    }
    if !lo.x.is_finite() {
        return Ok(1.0);
    }
    Ok((hi - lo).length().max(1.0))
}

fn push_point(ring: &mut Vec<[f64; 2]>, p: DVec2, dedup_sq: f64) {
    if let Some(&last) = ring.last() {
        if DVec2::from_array(last).distance_squared(p) <= dedup_sq {
            return;
        }
    }
    ring.push(p.to_array());
}

fn flatten_cubic(pts: [DVec2; 4], chord_tol: f64, dedup_sq: f64, depth: u8, out: &mut Vec<[f64; 2]>) {
    let [p0, p1, p2, p3] = pts;
    let chord = p3 - p0;
    let len_sq = chord.length_squared();
    let flat = if len_sq <= dedup_sq {
        (p1 - p0).length().max((p2 - p0).length()) <= chord_tol
    } else {
        let inv_len = len_sq.sqrt().recip();
        let d1 = chord.perp_dot(p1 - p0).abs() * inv_len;
        let d2 = chord.perp_dot(p2 - p0).abs() * inv_len;
        d1.max(d2) <= chord_tol
    };
    if flat || depth >= 10 {
        push_point(out, p3, dedup_sq);
        return;
    }
    let m01 = (p0 + p1) * 0.5;
    let m12 = (p1 + p2) * 0.5;
    let m23 = (p2 + p3) * 0.5;
    let m012 = (m01 + m12) * 0.5;
    let m123 = (m12 + m23) * 0.5;
    let mid = (m012 + m123) * 0.5;
    flatten_cubic([p0, m01, m012, mid], chord_tol, dedup_sq, depth + 1, out);
    flatten_cubic([mid, m123, m23, p3], chord_tol, dedup_sq, depth + 1, out);
}

fn flatten_arc(
    ends: [DVec2; 2],
    radii: DVec2,
    x_rot_deg: f64,
    flags: (bool, bool),
    steps: usize,
    dedup_sq: f64,
    out: &mut Vec<[f64; 2]>,
) {
    let [p0, p1] = ends;
    let (large_arc, sweep) = flags;
    let mut rx = radii.x.abs();
    let mut ry = radii.y.abs();
    if rx < tol::ARC_MIN_LEN || ry < tol::ARC_MIN_LEN || p0.distance(p1) < tol::ARC_MIN_LEN {
        push_point(out, p1, dedup_sq);
        return;
    }
    let (sp, cp) = x_rot_deg.to_radians().sin_cos();
    let d = (p0 - p1) * 0.5;
    let x1p = cp * d.x + sp * d.y;
    let y1p = -sp * d.x + cp * d.y;
    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = (rx * rx * y1p * y1p + ry * ry * x1p * x1p).max(tol::ARC_DENOM_MIN);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);
    let mid = (p0 + p1) * 0.5;
    let center = DVec2::new(cp * cxp - sp * cyp + mid.x, sp * cxp + cp * cyp + mid.y);

    let v1 = DVec2::new((x1p - cxp) / rx, (y1p - cyp) / ry);
    let v2 = DVec2::new((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let t1 = v1.y.atan2(v1.x);
    let mut dt = v2.y.atan2(v2.x) - t1;
    if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    } else if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    }
    let segs = ((dt.abs() / (std::f64::consts::FRAC_PI_2)) * (steps.max(4) as f64)).ceil() as usize;
    let segs = segs.clamp(4, 256);
    for i in 1..=segs {
        let (sa, ca) = (t1 + dt * (i as f64) / (segs as f64)).sin_cos();
        let (lx, ly) = (rx * ca, ry * sa);
        let wp = DVec2::new(cp * lx - sp * ly + center.x, sp * lx + cp * ly + center.y);
        push_point(out, wp, dedup_sq);
    }
}

fn finish_subpath(sub: &mut Vec<[f64; 2]>, dedup_sq: f64, rings: &mut Vec<Vec<[f64; 2]>>) {
    if sub.len() > 1 && DVec2::from_array(sub[0]).distance_squared(DVec2::from_array(*sub.last().unwrap())) <= dedup_sq
    {
        sub.pop();
    }
    if sub.len() >= 3 {
        rings.push(std::mem::take(sub));
    } else {
        sub.clear();
    }
}

fn flatten_path_to_rings(cmds: &[PathCmd], flatten: AssetFlattenSpec, scale: f64) -> Vec<Vec<[f64; 2]>> {
    let steps = flatten.curve_steps.max(1);
    let chord_tol = (scale * tol::CURVE_CHORD_REL_TOL / (steps as f64 / 10.0)).max(tol::CURVE_CHORD_MIN_TOL);
    let dedup_eps = scale * tol::POINT_DEDUP_REL_EPS;
    let dedup_sq = dedup_eps * dedup_eps;
    let mut rings = Vec::new();
    let mut sub = Vec::new();
    let mut cur = DVec2::ZERO;
    let mut start = DVec2::ZERO;
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo { x, y } => {
                finish_subpath(&mut sub, dedup_sq, &mut rings);
                cur = DVec2::new(x, y);
                start = cur;
                sub.push([x, y]);
            }
            PathCmd::LineTo { x, y } => {
                cur = DVec2::new(x, y);
                push_point(&mut sub, cur, dedup_sq);
            }
            PathCmd::QuadTo { x1, y1, x, y } => {
                let q = DVec2::new(x1, y1);
                let p2 = DVec2::new(x, y);
                let c1 = cur + (q - cur) * (2.0 / 3.0);
                let c2 = p2 + (q - p2) * (2.0 / 3.0);
                flatten_cubic([cur, c1, c2, p2], chord_tol, dedup_sq, 0, &mut sub);
                cur = p2;
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                let p3 = DVec2::new(x, y);
                flatten_cubic([cur, DVec2::new(x1, y1), DVec2::new(x2, y2), p3], chord_tol, dedup_sq, 0, &mut sub);
                cur = p3;
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, large_arc, sweep, x, y } => {
                let end = DVec2::new(x, y);
                flatten_arc([cur, end], DVec2::new(rx, ry), x_rot_deg, (large_arc, sweep), steps, dedup_sq, &mut sub);
                cur = end;
            }
            PathCmd::Close => {
                finish_subpath(&mut sub, dedup_sq, &mut rings);
                cur = start;
            }
        }
    }
    finish_subpath(&mut sub, dedup_sq, &mut rings);
    rings
}

pub(crate) fn regularize_rings(rings: &[Vec<[f64; 2]>], fill_rule: FillRule) -> Region2Data {
    let Some((lo, hi)) = bounds_of_rings(rings.iter().map(Vec::as_slice)) else {
        return Region2Data::empty();
    };
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let scale = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).max(1.0);
    let shifted = shift_rings(rings, origin);
    let refs: Vec<&[[f64; 2]]> = shifted.iter().map(Vec::as_slice).collect();
    let shapes = FloatOverlay::with_subj(&refs).overlay(IoOverlayRule::Subject, to_io_fill(fill_rule));
    shapes_to_region2(shapes, origin, scale)
}

/// Builds a regularized 2D region from arbitrary `PathCmd` subpaths (implicitly closing open paths).
pub fn region_from_path(
    fill_rule: FillRule,
    flatten: AssetFlattenSpec,
    cmds: &[PathCmd],
) -> Result<Region2Data, String> {
    let scale = validate_path_cmds(cmds)?;
    let rings = flatten_path_to_rings(cmds, flatten, scale);
    if rings.is_empty() {
        return Ok(Region2Data::empty());
    }
    Ok(regularize_rings(&rings, fill_rule))
}

/// Extracts filled vector contours of a vector `Asset2D` scaled to `height_world` as a `Region2Data`.
pub fn region_from_asset(height_world: f64, asset: &Asset2D) -> Result<Region2Data, String> {
    if let Asset2D::Text(text) = asset {
        return region_from_asset(height_world, &text.geometry(AssetFlattenSpec::default())?);
    }
    let Asset2D::Vector { width_pt, height_pt, shapes } = asset else {
        return Err("raster assets have no vector contours".into());
    };
    let width = height_world * width_pt / height_pt;
    if !height_world.is_finite() || height_world <= 0.0 || !width.is_finite() || width <= 0.0 {
        return Err("invalid vector asset dimensions".into());
    }
    let scale_ring =
        |pts: &Vec<[f64; 2]>| -> Vec<[f64; 2]> { pts.iter().map(|&[x, y]| [x * width, y * height_world]).collect() };
    let mut acc = Region2Data::empty();
    for shape in shapes.iter().filter(|s| s.fill.is_some()) {
        let mut shape_rings = Vec::new();
        if shape.exterior.len() >= 3 {
            shape_rings.push(scale_ring(&shape.exterior));
        }
        for hole in &shape.holes {
            if hole.len() >= 3 {
                shape_rings.push(scale_ring(hole));
            }
        }
        if shape_rings.is_empty() {
            continue;
        }
        let single = regularize_rings(&shape_rings, FillRule::EvenOdd);
        acc = if acc.is_empty() { single } else { region_bool(RegionOp::Union, &acc, &single) };
    }
    Ok(acc)
}

fn collect_region_rings(region: &Region2Data) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for comp in &region.components {
        out.push(comp.outer.clone());
        out.extend(comp.holes.iter().cloned());
    }
    out
}

/// Performs an exact 2D regularized set operation (`Union`, `Intersect`, `Difference`, `Xor`).
pub fn region_bool(op: RegionOp, a: &Region2Data, b: &Region2Data) -> Region2Data {
    match op {
        RegionOp::Intersect if a.is_empty() || b.is_empty() => return Region2Data::empty(),
        RegionOp::Difference if a.is_empty() => return Region2Data::empty(),
        RegionOp::Difference if b.is_empty() => return a.clone(),
        RegionOp::Union | RegionOp::Xor if a.is_empty() => return b.clone(),
        RegionOp::Union | RegionOp::Xor if b.is_empty() => return a.clone(),
        _ => {}
    }
    let rings_a = collect_region_rings(a);
    let rings_b = collect_region_rings(b);
    let Some((lo, hi)) = bounds_of_rings(rings_a.iter().chain(rings_b.iter()).map(Vec::as_slice)) else {
        return Region2Data::empty();
    };
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let scale = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).max(1.0);
    let shift_a = shift_rings(&rings_a, origin);
    let shift_b = shift_rings(&rings_b, origin);
    let subj: Vec<&[[f64; 2]]> = shift_a.iter().map(Vec::as_slice).collect();
    let clip: Vec<&[[f64; 2]]> = shift_b.iter().map(Vec::as_slice).collect();
    let shapes = FloatOverlay::with_subj_and_clip(&subj, &clip).overlay(to_io_overlay(op), IoFillRule::EvenOdd);
    shapes_to_region2(shapes, origin, scale)
}

fn interp_edge(p0: [f64; 2], p1: [f64; 2], v0: f64, v1: f64) -> [f64; 2] {
    let denom = v0 - v1;
    let t = if denom == 0.0 || !denom.is_finite() { 0.5 } else { (v0 / denom).clamp(0.0, 1.0) };
    [p0[0] + t * (p1[0] - p0[0]), p0[1] + t * (p1[1] - p0[1])]
}

fn emit_boundary_side(
    segs: &mut Vec<([f64; 2], [f64; 2])>,
    a: [f64; 2],
    b: [f64; 2],
    va: f64,
    vb: f64,
    cross: [f64; 2],
) {
    match (va <= 0.0, vb <= 0.0) {
        (true, true) => segs.push((a, b)),
        (true, false) => segs.push((a, cross)),
        (false, true) => segs.push((cross, b)),
        (false, false) => {}
    }
}

fn emit_cell_iso(
    segs: &mut Vec<([f64; 2], [f64; 2])>,
    mask: u8,
    vc: f64,
    eb: [f64; 2],
    er: [f64; 2],
    et: [f64; 2],
    el: [f64; 2],
) {
    match mask {
        0 | 15 => {}
        1 => segs.push((eb, el)),
        2 => segs.push((er, eb)),
        3 => segs.push((er, el)),
        4 => segs.push((et, er)),
        5 if vc <= 0.0 => {
            segs.push((et, el));
            segs.push((eb, er));
        }
        5 => {
            segs.push((eb, el));
            segs.push((et, er));
        }
        6 => segs.push((et, eb)),
        7 => segs.push((et, el)),
        8 => segs.push((el, et)),
        9 => segs.push((eb, et)),
        10 if vc <= 0.0 => {
            segs.push((el, eb));
            segs.push((er, et));
        }
        10 => {
            segs.push((er, eb));
            segs.push((el, et));
        }
        11 => segs.push((er, et)),
        12 => segs.push((el, er)),
        13 => segs.push((eb, er)),
        14 => segs.push((el, eb)),
        _ => {}
    }
}

fn cell_valid(vals: &[f64], cols: usize, c: usize, r: usize) -> bool {
    let i0 = r * cols + c;
    let i1 = (r + 1) * cols + c;
    vals[i0].is_finite() && vals[i0 + 1].is_finite() && vals[i1].is_finite() && vals[i1 + 1].is_finite()
}

fn collect_field_segments(spec: Field2Spec, vals: &[f64]) -> Vec<([f64; 2], [f64; 2])> {
    let dx = (spec.max[0] - spec.min[0]) / ((spec.cols - 1) as f64);
    let dy = (spec.max[1] - spec.min[1]) / ((spec.rows - 1) as f64);
    let (nx, ny) = (spec.cols - 1, spec.rows - 1);
    let mut segs = Vec::new();
    for r in 0..ny {
        let y0 = spec.min[1] + (r as f64) * dy;
        let y1 = if r + 1 == ny { spec.max[1] } else { y0 + dy };
        for c in 0..nx {
            if !cell_valid(vals, spec.cols, c, r) {
                continue;
            }
            let x0 = spec.min[0] + (c as f64) * dx;
            let x1 = if c + 1 == nx { spec.max[0] } else { x0 + dx };
            let (v00, v10) = (vals[r * spec.cols + c], vals[r * spec.cols + c + 1]);
            let (v01, v11) = (vals[(r + 1) * spec.cols + c], vals[(r + 1) * spec.cols + c + 1]);
            let mask = ((v00 <= 0.0) as u8)
                | (((v10 <= 0.0) as u8) << 1)
                | (((v11 <= 0.0) as u8) << 2)
                | (((v01 <= 0.0) as u8) << 3);
            if mask == 0 {
                continue;
            }
            let (bl, br, tr, tl) = ([x0, y0], [x1, y0], [x1, y1], [x0, y1]);
            let eb = interp_edge(bl, br, v00, v10);
            let er = interp_edge(br, tr, v10, v11);
            let et = interp_edge(tl, tr, v01, v11);
            let el = interp_edge(bl, tl, v00, v01);
            emit_cell_iso(&mut segs, mask, 0.25 * (v00 + v10 + v11 + v01), eb, er, et, el);
            if r == 0 || !cell_valid(vals, spec.cols, c, r - 1) {
                emit_boundary_side(&mut segs, bl, br, v00, v10, eb);
            }
            if c + 1 == nx || !cell_valid(vals, spec.cols, c + 1, r) {
                emit_boundary_side(&mut segs, br, tr, v10, v11, er);
            }
            if r + 1 == ny || !cell_valid(vals, spec.cols, c, r + 1) {
                emit_boundary_side(&mut segs, tr, tl, v11, v01, et);
            }
            if c == 0 || !cell_valid(vals, spec.cols, c - 1, r) {
                emit_boundary_side(&mut segs, tl, bl, v01, v00, el);
            }
        }
    }
    segs
}

fn chain_directed_segments(segs: &[([f64; 2], [f64; 2])], origin: [f64; 2], scale: f64) -> Vec<Vec<[f64; 2]>> {
    let step = (scale * tol::FIELD_CHAIN_QUANT_REL_EPS).max(tol::CURVE_CHORD_MIN_TOL);
    let qkey = |p: [f64; 2]| -> (i64, i64) {
        (((p[0] - origin[0]) / step).round() as i64, ((p[1] - origin[1]) / step).round() as i64)
    };
    let mut adj: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(segs.len());
    for (idx, &(a, b)) in segs.iter().enumerate() {
        if qkey(a) != qkey(b) {
            adj.entry(qkey(a)).or_default().push(idx);
        }
    }
    let mut used = vec![false; segs.len()];
    let mut loops = Vec::new();
    for start_idx in 0..segs.len() {
        if used[start_idx] || qkey(segs[start_idx].0) == qkey(segs[start_idx].1) {
            continue;
        }
        used[start_idx] = true;
        let start_k = qkey(segs[start_idx].0);
        let mut ring = vec![segs[start_idx].0, segs[start_idx].1];
        let mut cur_k = qkey(segs[start_idx].1);
        while cur_k != start_k {
            let Some(cands) = adj.get(&cur_k) else {
                break;
            };
            let Some(&next_idx) = cands.iter().find(|&&i| !used[i]) else {
                break;
            };
            used[next_idx] = true;
            cur_k = qkey(segs[next_idx].1);
            if cur_k != start_k {
                ring.push(segs[next_idx].1);
            }
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    loops
}

/// Extracts the closed regularized sublevel set `f(x, y) <= level` from a row-major little-endian f64 grid.
pub fn region_from_field(spec: Field2Spec, level: f64, values_le: &[u8]) -> Result<Region2Data, String> {
    const MAX_FIELD_BYTES: usize = 128 * 1024 * 1024;
    if spec.cols < 2 || spec.rows < 2 {
        return Err("field requires at least 2x2 grid samples".into());
    }
    if !spec.min[0].is_finite()
        || !spec.min[1].is_finite()
        || !spec.max[0].is_finite()
        || !spec.max[1].is_finite()
        || !level.is_finite()
        || spec.max[0] <= spec.min[0]
        || spec.max[1] <= spec.min[1]
    {
        return Err("invalid field bounds or level".into());
    }
    let count = spec.cols.checked_mul(spec.rows).ok_or("field grid size overflow")?;
    let expected = count.checked_mul(8).ok_or("field byte size overflow")?;
    if expected > MAX_FIELD_BYTES {
        return Err("field buffer exceeds 128 MiB limit".into());
    }
    if values_le.len() != expected {
        return Err(format!("field buffer length mismatch: expected {expected}, got {}", values_le.len()));
    }
    let vals: Vec<f64> = values_le.as_chunks::<8>().0.iter().map(|&chunk| f64::from_le_bytes(chunk) - level).collect();
    let segs = collect_field_segments(spec, &vals);
    if segs.is_empty() {
        return Ok(Region2Data::empty());
    }
    let origin = [(spec.min[0] + spec.max[0]) * 0.5, (spec.min[1] + spec.max[1]) * 0.5];
    let scale = (spec.max[0] - spec.min[0]).hypot(spec.max[1] - spec.min[1]).max(1.0);
    let loops = chain_directed_segments(&segs, origin, scale);
    if loops.is_empty() {
        return Ok(Region2Data::empty());
    }
    Ok(regularize_rings(&loops, FillRule::NonZero))
}

fn dist_sq_point_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq == 0.0 {
        return p.distance_squared(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance_squared(a + ab * t)
}

fn ring_ray_crossings(ring: &[[f64; 2]], p: DVec2, eps_sq: f64) -> Option<usize> {
    let n = ring.len();
    let mut crossings = 0usize;
    for i in 0..n {
        let a = DVec2::from_array(ring[i]);
        let b = DVec2::from_array(ring[(i + 1) % n]);
        if dist_sq_point_segment(p, a, b) <= eps_sq {
            return None;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x - a.x < (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            crossings += 1;
        }
    }
    Some(crossings)
}

fn classify_single_point(region: &Region2Data, p: DVec2, lo: DVec2, hi: DVec2, eps: f64) -> PointClass {
    if !p.is_finite() || p.x < lo.x - eps || p.x > hi.x + eps || p.y < lo.y - eps || p.y > hi.y + eps {
        return PointClass::Outside;
    }
    let eps_sq = eps * eps;
    let mut crossings = 0usize;
    for comp in &region.components {
        for ring in std::iter::once(&comp.outer).chain(&comp.holes) {
            let Some(c) = ring_ray_crossings(ring, p, eps_sq) else {
                return PointClass::Boundary;
            };
            crossings += c;
        }
    }
    if crossings % 2 == 1 {
        PointClass::Inside
    } else {
        PointClass::Outside
    }
}

/// Batch-classifies 2D points as `Inside`, `Boundary`, or `Outside` relative to a `Region2Data`.
pub fn region_sign(region: &Region2Data, points: &[[f64; 2]]) -> Vec<PointClass> {
    if region.is_empty() {
        return vec![PointClass::Outside; points.len()];
    }
    let Some((lo_arr, hi_arr)) = bounds_of_rings(region.components.iter().map(|c| c.outer.as_slice())) else {
        return vec![PointClass::Outside; points.len()];
    };
    let lo = DVec2::from_array(lo_arr);
    let hi = DVec2::from_array(hi_arr);
    let eps = (hi - lo).length().max(1.0) * tol::BOUNDARY_REL_EPS;
    points.iter().map(|&xy| classify_single_point(region, DVec2::from_array(xy), lo, hi, eps)).collect()
}

#[derive(Clone, Copy)]
struct Seg2 {
    a: DVec2,
    b: DVec2,
    min: DVec2,
    max: DVec2,
    mid: DVec2,
}

#[derive(Clone, Copy)]
struct BvhNode2 {
    min: DVec2,
    max: DVec2,
    first: usize,
    second: usize,
    is_leaf: bool,
}

#[inline]
fn aabb_dist_sq(p: DVec2, min: DVec2, max: DVec2) -> f64 {
    let dx = (min.x - p.x).max(0.0).max(p.x - max.x);
    let dy = (min.y - p.y).max(0.0).max(p.y - max.y);
    dx * dx + dy * dy
}

fn build_seg_bvh(segs: &mut [Seg2], start: usize, end: usize, nodes: &mut Vec<BvhNode2>) -> usize {
    const LEAF_MAX: usize = 8;
    let mut bmin = DVec2::splat(f64::INFINITY);
    let mut bmax = DVec2::splat(f64::NEG_INFINITY);
    for seg in &segs[start..end] {
        bmin = bmin.min(seg.min);
        bmax = bmax.max(seg.max);
    }
    let count = end - start;
    let idx = nodes.len();
    if count <= LEAF_MAX {
        nodes.push(BvhNode2 { min: bmin, max: bmax, first: start, second: end, is_leaf: true });
        return idx;
    }
    let extent = bmax - bmin;
    let split_x = extent.x >= extent.y;
    let mid_idx = start + count / 2;
    segs[start..end].select_nth_unstable_by(mid_idx - start, |u, v| {
        let ku = if split_x { u.mid.x } else { u.mid.y };
        let kv = if split_x { v.mid.x } else { v.mid.y };
        ku.total_cmp(&kv)
    });
    nodes.push(BvhNode2 { min: bmin, max: bmax, first: 0, second: 0, is_leaf: false });
    let left = build_seg_bvh(segs, start, mid_idx, nodes);
    let right = build_seg_bvh(segs, mid_idx, end, nodes);
    nodes[idx].first = left;
    nodes[idx].second = right;
    idx
}

fn bvh_min_dist_sq(segs: &[Seg2], nodes: &[BvhNode2], p: DVec2) -> f64 {
    if nodes.is_empty() {
        return f64::INFINITY;
    }
    let mut best = f64::INFINITY;
    let mut stack = [0usize; 64];
    let mut sp = 1usize;
    stack[0] = 0;
    while sp > 0 {
        sp -= 1;
        let node = nodes[stack[sp]];
        if aabb_dist_sq(p, node.min, node.max) >= best {
            continue;
        }
        if node.is_leaf {
            for seg in &segs[node.first..node.second] {
                let d2 = dist_sq_point_segment(p, seg.a, seg.b);
                if d2 < best {
                    best = d2;
                }
            }
        } else {
            let dl = aabb_dist_sq(p, nodes[node.first].min, nodes[node.first].max);
            let dr = aabb_dist_sq(p, nodes[node.second].min, nodes[node.second].max);
            // Push farther child first so closer child is popped first
            if dl < dr {
                if dr < best && sp < stack.len() {
                    stack[sp] = node.second;
                    sp += 1;
                }
                if dl < best && sp < stack.len() {
                    stack[sp] = node.first;
                    sp += 1;
                }
            } else {
                if dl < best && sp < stack.len() {
                    stack[sp] = node.first;
                    sp += 1;
                }
                if dr < best && sp < stack.len() {
                    stack[sp] = node.second;
                    sp += 1;
                }
            }
        }
    }
    best
}

/// Batch-evaluates the exact signed Euclidean distance from 2D query points to a `Region2Data`
/// boundary (negative inside, zero on boundary, positive outside; `+inf` for empty regions, `NaN`
/// for non-finite query points). Uses a 2D AABB-tree BVH for O(log |E|) per-point queries.
pub fn region_signed_distance(region: &Region2Data, points: &[[f64; 2]]) -> Vec<f64> {
    if region.is_empty() {
        return points
            .iter()
            .map(|&[x, y]| if x.is_finite() && y.is_finite() { f64::INFINITY } else { f64::NAN })
            .collect();
    }
    let Some((lo_arr, hi_arr)) = bounds_of_rings(region.components.iter().map(|c| c.outer.as_slice())) else {
        return points
            .iter()
            .map(|&[x, y]| if x.is_finite() && y.is_finite() { f64::INFINITY } else { f64::NAN })
            .collect();
    };
    let mut segs = Vec::new();
    for comp in &region.components {
        for ring in std::iter::once(&comp.outer).chain(&comp.holes) {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            for i in 0..n {
                let a = DVec2::from_array(ring[i]);
                let b = DVec2::from_array(ring[(i + 1) % n]);
                segs.push(Seg2 { a, b, min: a.min(b), max: a.max(b), mid: (a + b) * 0.5 });
            }
        }
    }
    if segs.is_empty() {
        return points
            .iter()
            .map(|&[x, y]| if x.is_finite() && y.is_finite() { f64::INFINITY } else { f64::NAN })
            .collect();
    }
    let seg_count = segs.len();
    let mut nodes = Vec::with_capacity(seg_count / 2 + 1);
    build_seg_bvh(&mut segs, 0, seg_count, &mut nodes);

    let lo = DVec2::from_array(lo_arr);
    let hi = DVec2::from_array(hi_arr);
    let eps = (hi - lo).length().max(1.0) * tol::BOUNDARY_REL_EPS;
    let eps_sq = eps * eps;

    points
        .iter()
        .map(|&xy| {
            let p = DVec2::from_array(xy);
            if !p.is_finite() {
                return f64::NAN;
            }
            let d2 = bvh_min_dist_sq(&segs, &nodes, p);
            if d2 <= eps_sq {
                return 0.0;
            }
            let dist = d2.sqrt();
            match classify_single_point(region, p, lo, hi, eps) {
                PointClass::Inside => -dist,
                PointClass::Boundary => 0.0,
                PointClass::Outside => dist,
            }
        })
        .collect()
}

fn check_mesh_budget(vertices: usize) -> Result<(), String> {
    const MAX_BYTES: usize = 256 * 1024 * 1024;
    let stride = std::mem::size_of::<MeshVertex>() + 2 * std::mem::size_of::<[usize; 3]>();
    if vertices > MAX_BYTES / stride {
        return Err("expanded region exceeds the 256 MiB geometry budget".into());
    }
    Ok(())
}

/// Triangulates or extrudes every component of a `Region2Data` into a unified `TriMesh3D`.
/// An empty `Region2Data` returns a valid empty `TriMesh3D`.
pub fn mesh_from_region(region: &Region2Data, extrusion: Option<ExtrudeSpec>) -> Result<TriMesh3D, String> {
    if let Some(spec) = extrusion {
        if !spec.height.is_finite() || spec.height < WorldTolerance::EXTRUDE_HEIGHT_MIN || spec.v_segs == 0 {
            return Err("expected positive extrusion height and subdivisions".into());
        }
    }
    let mut mesh = TriMesh3D::new();
    let mut topo = Vec::new();
    let mut next_topo = 0u32;
    for comp in &region.components {
        let part = comp.mesh(extrusion)?;
        let base = mesh.vertices.len();
        check_mesh_budget(base + part.vertices.len())?;
        let part_tcount = part.topology.topo_count(part.vertices.len()) as u32;
        for vi in 0..part.vertices.len() {
            topo.push(part.topology_id(vi) + next_topo);
        }
        next_topo += part_tcount;
        mesh.vertices.extend(part.vertices);
        mesh.indices.extend(part.indices.into_iter().map(|f| f.map(|i| i + base)));
    }
    if !topo.is_empty() {
        mesh.topology = crate::geometry::topology::TopologyMap::Indexed(topo);
    }
    Ok(mesh)
}
