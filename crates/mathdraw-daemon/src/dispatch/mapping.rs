use super::{
    geometry::resolve_geom_input,
    scene::{build_scene_from_ref, scene_inputs},
};
use crate::{
    cache::{hash_serde, DaemonCache, OpCacheKey},
    protocol::*,
};
use glam::DVec3;
use mathdraw_core::{
    unwrap_items, wrap_asset_onto_host, wrap_region_onto_host, Asset2D, Curve3D, GeomHandle, GeomInput, UVItem, UVRect,
    UVView, VectorShape2D, WrapSpec, WrapStyle,
};
use std::collections::HashSet;

fn unit(x: f32) -> bool {
    (0.0..=1.).contains(&x)
}
fn check_wrap(rect: UVRect, opts: RpcWrapSpec, style: WrapStyle) -> Result<(), EngineError> {
    if !unit(style.opacity) || !style.back.is_none_or(unit) || style.tint.is_some_and(|c| !unit(c.a)) {
        return Err(EngineError::new("INVALID_OPACITY", "opacity, back and tint alpha must be in [0,1]"));
    }
    let values = [rect.u_min, rect.u_max, rect.v_min, rect.v_max, opts.max_subdiv_step, opts.wrap_lift];
    if !values.iter().all(|x| x.is_finite())
        || rect.u_min == rect.u_max
        || rect.v_min == rect.v_max
        || opts.max_subdiv_step <= 0.
    {
        return Err(EngineError::new(
            "INVALID_WRAP",
            "expected finite parameters, nonempty rectangle and positive subdivision step",
        ));
    }
    Ok(())
}

fn missing() -> EngineError {
    EngineError::new("INVALID_HANDLE", "missing or mismatched mapping input")
}
fn chart_error(err: mathdraw_core::ChartError) -> EngineError {
    EngineError::new(err.code(), err.to_string())
}

pub(super) fn wrap(
    input: &GeomInput,
    rect: UVRect,
    opts: RpcWrapSpec,
    source: WrapSource,
    style: WrapStyle,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<RpcResponse, EngineError> {
    check_wrap(rect, opts, style)?;
    let (h, hash) = resolve_geom_input(input, cache, pins)?;
    let mut hashes = vec![hash];
    match &source {
        WrapSource::Asset { asset } => {
            hashes.push(cache.content_hash_of(*asset).ok_or_else(missing)?);
            cache.pin_handle(*asset, pins);
        }
        WrapSource::Region { region, .. } => {
            hashes.push(cache.content_hash_of(*region).ok_or_else(missing)?);
            cache.pin_handle(*region, pins);
        }
        WrapSource::Polygon { .. } => {}
    }
    let params_hash = hash_serde(&(&hashes, rect, opts, &source, style));
    let key = OpCacheKey { op_name: "wrap_with", input_hashes: hashes, params_hash };
    if let Some(ids) = cache.lookup_op(&key, pins) {
        return Ok(RpcResponse::Handle { handle: ids[0] });
    }
    let host = cache.get_mesh(h).ok_or_else(missing)?.primary_chart().map_err(chart_error)?.clone();
    let opts = WrapSpec { wrap_lift: opts.wrap_lift, max_subdiv_step: opts.max_subdiv_step };
    let decal = match source {
        WrapSource::Asset { asset } => {
            let src = cache.get_asset(asset).ok_or_else(missing)?;
            wrap_asset_onto_host(&host, rect, opts, src, style)
        }
        WrapSource::Polygon { points, color } => {
            if !unit(color.a) || points.len() < 3 || !points.iter().flatten().all(|v| v.is_finite()) {
                return Err(EngineError::new("INVALID_WRAP", "invalid polygon or source alpha"));
            }
            let shape = VectorShape2D { exterior: points, holes: vec![], fill: Some(color), stroke: None };
            let local = Asset2D::Vector { width_pt: 1., height_pt: 1., shapes: vec![shape] };
            wrap_asset_onto_host(&host, rect, opts, &local, style)
        }
        WrapSource::Region { region, color } => {
            if !unit(color.a) {
                return Err(EngineError::new("INVALID_WRAP", "invalid region source alpha"));
            }
            let src = cache.get_region2(region).ok_or_else(missing)?;
            wrap_region_onto_host(&host, rect, opts, src, color, style)
        }
    }
    .map_err(|e| EngineError::new(e.code(), e.to_string()))?;
    let handle = cache.insert_wrapped_asset(decal, params_hash, pins);
    cache.insert_op_result(key, vec![handle]);
    Ok(RpcResponse::Handle { handle })
}

fn resolve_items(
    items: &[UVItemRef],
    view: Option<&UVViewRef>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    hashes: &mut Vec<u64>,
) -> Result<Vec<UVItem>, EngineError> {
    let mut resolved = vec![];
    for item in items {
        let (value, ranks) = match item {
            UVItemRef::Decal { decal } => {
                hashes.push(cache.content_hash_of(*decal).ok_or_else(missing)?);
                cache.pin_handle(*decal, pins);
                let value = cache.get_wrapped_asset(*decal).ok_or_else(missing)?.clone();
                let n = view.map_or_else(
                    || vec![0],
                    |v| v.scene.decals.iter().enumerate().filter_map(|(i, h)| (h == decal).then_some(i)).collect(),
                );
                (UVItem::Decal(value), n)
            }
            UVItemRef::Curve { curve: c } => {
                let line = Curve3D {
                    points: c.points.iter().copied().map(DVec3::from_array).collect(),
                    visible_stroke: c.visible_stroke.clone(),
                    hidden_stroke: None,
                    engineering_lines: false,
                    vertex_colors: c.vertex_colors.clone(),
                    markers: vec![],
                };
                let n = view.map_or_else(
                    || vec![0],
                    |v| {
                        let id = hash_serde(c);
                        v.scene
                            .curves
                            .iter()
                            .enumerate()
                            .filter_map(|(i, x)| (id == hash_serde(x)).then_some(i + v.scene.decals.len()))
                            .collect()
                    },
                );
                (UVItem::Curve(line), n)
            }
        };
        if ranks.is_empty() {
            return Err(EngineError::new("MISSING_INSTANCE", "target absent from observation scene"));
        }
        if ranks.len() > 1 {
            return Err(EngineError::new("AMBIGUOUS_INSTANCE", "target occurs more than once in observation scene"));
        }
        resolved.push((ranks[0], value));
    }
    if view.is_some() {
        resolved.sort_by_key(|(rank, _)| *rank);
        resolved.dedup_by_key(|(rank, _)| *rank);
    }
    Ok(resolved.into_iter().map(|(_, item)| item).collect())
}

pub(super) fn unwrap(
    input: &GeomInput,
    items: &[UVItemRef],
    viewport: [f64; 2],
    view: Option<&UVViewRef>,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
) -> Result<RpcResponse, EngineError> {
    let valid = |vp: [f64; 2]| vp.iter().all(|v| v.is_finite() && *v > 0.);
    if !valid(viewport) || view.is_some_and(|v| !valid(v.viewport_pt)) {
        return Err(EngineError::new("INVALID_VIEWPORT", "expected positive finite viewport dimensions"));
    }
    let (h, hash) = resolve_geom_input(input, cache, pins)?;
    let mut hashes = vec![hash];
    let resolved = resolve_items(items, view, cache, pins, &mut hashes)?;
    let inputs = view.map(|v| scene_inputs(&v.scene, cache, pins)).transpose()?;
    if let Some(i) = &inputs {
        hashes.extend(&i.hashes);
    }
    let params_hash = hash_serde(&(&hashes, items, viewport, view));
    let key = OpCacheKey { op_name: "unwrap_items", input_hashes: hashes, params_hash };
    let response = |h: GeomHandle| RpcResponse::Diagram {
        diagram: Diagram2DRef::Panel { id: h.0, width_pt: viewport[0], height_pt: viewport[1] },
    };
    if let Some(ids) = cache.lookup_op(&key, pins) {
        return Ok(response(ids[0]));
    }
    let scene =
        view.zip(inputs).map(|(v, i)| build_scene_from_ref(&v.scene, Some(&v.view), cache, i.meshes)).transpose()?;
    let host = cache.get_mesh(h).ok_or_else(missing)?.primary_chart().map_err(chart_error)?;
    let observation = view.zip(scene.as_ref()).map(|(v, scene)| UVView {
        scene,
        viewport: v.viewport_pt.into(),
        options: v.view.render,
    });
    let panel = unwrap_items(host, &resolved, viewport.into(), observation)
        .map_err(|code| EngineError::new(code, "unable to recover target UV on this host"))?;
    let handle = cache.insert_panel(panel, params_hash, pins)?;
    cache.insert_op_result(key, vec![handle]);
    Ok(response(handle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathdraw_core::{ColorRgba, PrimitiveSpec};

    fn host(radius: f64) -> GeomInput {
        GeomInput::Inline(PrimitiveSpec::Cylinder {
            center: [0.; 3],
            radius,
            z_min: -1.,
            z_max: 1.,
            u_segs: 24,
            v_segs: 4,
            capped: true,
        })
    }
    const RECT: UVRect = UVRect { u_min: -1., u_max: 1., v_min: 0., v_max: 1. };
    const OPTS: RpcWrapSpec = RpcWrapSpec { wrap_lift: 0.015, max_subdiv_step: 0.1 };
    #[test]
    fn invalid_opacity_rejected_before_cache() {
        for x in [-0.01, f32::NAN, f32::INFINITY, 1.01] {
            for style in [
                WrapStyle { opacity: x, ..Default::default() },
                WrapStyle { back: Some(x), ..Default::default() },
                WrapStyle { tint: Some(ColorRgba::new(1., 0., 0., x)), ..Default::default() },
            ] {
                assert_eq!(check_wrap(RECT, OPTS, style).unwrap_err().code, "INVALID_OPACITY");
            }
        }
    }
    #[test]
    fn cache_distinguishes_style_item_order_and_host() {
        let mut cache = DaemonCache::new(Default::default());
        let mut pins = HashSet::new();
        let mut make = |opacity| {
            let source =
                WrapSource::Polygon { points: vec![[0., 0.], [1., 0.], [0., 1.]], color: ColorRgba::rgb(1., 0., 0.) };
            let style = WrapStyle { opacity, ..Default::default() };
            let RpcResponse::Handle { handle } =
                wrap(&host(1.), RECT, OPTS, source, style, &mut cache, &mut pins).unwrap()
            else {
                panic!()
            };
            handle
        };
        let a = make(0.5);
        assert_eq!(a, make(0.5));
        let b = make(1.);
        assert_ne!(a, b);
        let mut panel = |r, x, y| -> Result<_, EngineError> {
            let items = [UVItemRef::Decal { decal: x }, UVItemRef::Decal { decal: y }];
            let RpcResponse::Diagram { diagram: Diagram2DRef::Panel { id, .. } } =
                unwrap(&host(r), &items, [200., 150.], None, &mut cache, &mut pins)?
            else {
                panic!()
            };
            Ok(id)
        };
        let first = panel(1., a, b).unwrap();
        assert_eq!(first, panel(1., a, b).unwrap());
        assert_ne!(first, panel(1., b, a).unwrap());
        assert_eq!(panel(2., a, b).unwrap_err().code, "HOST_MISMATCH");
        assert_eq!(panel(1., a, GeomHandle(u64::MAX)).unwrap_err().code, "INVALID_HANDLE");
    }
}
