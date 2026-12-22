mod assets;
pub(crate) mod export;
mod geometry;
pub(crate) mod handles;
mod mapping;
mod operations;
pub(crate) mod prepared;
mod raster;
mod region2;
mod render;
mod scene;
mod text;

use mathdraw_cas_worker::CasWorkerClient;
use mathdraw_core::{GeomHandle, ParamSurfaceGrid};
use std::collections::HashSet;

use crate::cache::DaemonCache;
use crate::protocol::{RpcRequest, RpcResponse};

/// Dispatches a single RPC request against the shared DaemonCache and active scope pins.
pub(super) fn dispatch_request(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
    anim: &mut export::AnimSessionState,
) -> RpcResponse {
    use RpcRequest::*;
    match req {
        RequireProtocol { version } if version == crate::protocol::CORE_RPC_VERSION => RpcResponse::Ok,
        RequireProtocol { .. } => RpcResponse::Err {
            error: crate::protocol::EngineError::new(
                "PROTOCOL_MISMATCH",
                format!("expected MathDraw protocol {}", super::protocol::CORE_RPC_VERSION),
            ),
        },
        BeginScope | EndScope { .. } => RpcResponse::Ok,

        req @ (RegisterPrimitive { .. }
        | RegisterParamSurface { .. }
        | TransformMesh { .. }
        | RegisterLoft { .. }
        | RegisterPolyhedron { .. }
        | RegisterRevolve { .. }
        | BuildInstancedMesh { .. }
        | SetVertexColors { .. }
        | BoundingBox { .. }) => dispatch_geometry(req, cache, pins),

        req @ (RegionFromPath { .. }
        | RegionFromAsset { .. }
        | RegionFromField { .. }
        | RegionBool { .. }
        | RegionComponents { .. }
        | RegionSign { .. }
        | RegionSignedDistance { .. }
        | RegisterRegion { .. }) => dispatch_region2(req, cache, pins),

        req @ (Split { .. }
        | BoolOp { .. }
        | ProjectMesh { .. }
        | UnwrapItems { .. }
        | WrapWith { .. }
        | IntersectCurveSurface { .. }
        | Sweep { .. }
        | IntersectSurfaces(_)) => dispatch_operations(req, cache, pins, cas_client),

        req @ (ShapeText { .. }
        | BuildPositionedGlyphRun { .. }
        | GetGlyphOutline { .. }
        | GetGlyphRunItems { .. }
        | GetRunOutlines { .. }
        | BuildGlyphRunAsset { .. }) => {
            text::dispatch(req, cache, pins).unwrap_or_else(|error| RpcResponse::Err { error })
        }

        req @ (FormulaAsset { .. }
        | ImportAsset { .. }
        | ImportPdfDoc { .. }
        | ExtractPdfPage { .. }
        | BuildPath2D { .. }
        | ParseSvgPath { .. }
        | BuildPixelAsset(_)
        | ImportMesh3D { .. }) => dispatch_assets(req, cache, pins),

        req @ (ProjectPoint { .. }
        | MeasureScene { .. }
        | PrepareScene { .. }
        | RenderPreparedFrame { .. }
        | MeasurePreparedFrame { .. }
        | Render2DOverlay { .. }
        | TransformBox { .. }
        | StackBoxes { .. }
        | RenderWith { .. }) => dispatch_render(req, cache, pins),

        req @ (ExportPdf { .. }
        | ExportSvg { .. }
        | ExportGlb { .. }
        | BeginAnim { .. }
        | PushAnimFrame { .. }
        | FinishAnim { .. }
        | AbortAnim { .. }) => dispatch_export(req, cache, pins, anim),

        EndSession => {
            anim.abort_active();
            cache.unpin_session(pins);
            RpcResponse::Ok
        }
    }
}

fn dispatch_geometry(req: RpcRequest, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    use RpcRequest::*;
    match req {
        RegisterPrimitive { spec } => geometry::register_primitive(spec, cache, pins),
        RegisterParamSurface { u_count, v_count, u_range, v_range, points, normals, u_periodic, v_periodic } => {
            geometry::register_param_surface(
                ParamSurfaceGrid { u_count, v_count, u_range, v_range, points, normals, u_periodic, v_periodic },
                cache,
                pins,
            )
        }
        TransformMesh { target, matrix } => geometry::transform_mesh(&target, matrix, cache, pins),
        RegisterLoft { sections, u_segs, v_subdivs, closed_u, smooth_v } => {
            geometry::register_loft(&sections, u_segs, v_subdivs, closed_u, smooth_v, cache, pins)
        }
        RegisterPolyhedron { vertices, faces } => geometry::register_polyhedron(&vertices, &faces, cache, pins),
        RegisterRevolve { profile_rz, angle_range, u_segs, opts } => {
            geometry::register_revolve(&profile_rz, angle_range, u_segs, opts, cache, pins)
        }
        BuildInstancedMesh { target, instances } => geometry::build_instanced_mesh(&target, &instances, cache, pins),
        SetVertexColors { target, colors } => geometry::set_vertex_colors(&target, &colors, cache, pins),
        BoundingBox { target } => geometry::bounding_box(&target, cache, pins),
        _ => unreachable!(),
    }
}

fn dispatch_operations(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    use RpcRequest::*;
    match req {
        Split { target, cutter, spec } => operations::split(&target, &cutter, spec, cache, pins),
        BoolOp { bool_op, a, b, solver, crease_angle_deg } => {
            operations::bool_op(bool_op, &a, &b, solver, crease_angle_deg, cache, pins)
        }
        ProjectMesh { target, plane, dir } => operations::project_mesh(&target, plane, dir, cache, pins),
        UnwrapItems { host, items, viewport_pt, view } => {
            mapping::unwrap(&host, &items, viewport_pt, view.as_deref(), cache, pins)
                .unwrap_or_else(|error| RpcResponse::Err { error })
        }
        WrapWith { host, rect, opts, source, style } => mapping::wrap(&host, rect, opts, source, style, cache, pins)
            .unwrap_or_else(|error| RpcResponse::Err { error }),
        IntersectCurveSurface { curve, target } => operations::intersect_curve_surface(&curve, &target, cache, pins),
        Sweep { spine, tangents, profile, opts } => operations::sweep(&spine, &tangents, &profile, opts, cache, pins),
        IntersectSurfaces(params) => operations::intersect_surfaces(params, cache, pins, cas_client),
        _ => unreachable!(),
    }
}

fn dispatch_assets(req: RpcRequest, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    use RpcRequest::*;
    match req {
        FormulaAsset { backend, source } => assets::formula(backend, &source, cache, pins),
        ImportAsset { path, kind } => assets::import_asset(&path, &kind, cache, pins),
        ImportPdfDoc { path } => assets::import_pdf_doc(&path, cache, pins),
        ExtractPdfPage { doc, page } => assets::extract_pdf_page(doc, page, cache, pins),
        BuildPath2D { items } => assets::build_path2d(&items, cache, pins),
        ParseSvgPath { d, fill, stroke, flatten_opts } => {
            assets::parse_svg_path(&d, fill, stroke, flatten_opts, cache, pins)
        }
        BuildPixelAsset(req) => raster::build_pixel_asset(req, cache, pins),
        ImportMesh3D { path, opts } => assets::import_mesh3d(&path, opts, cache, pins),
        _ => unreachable!(),
    }
}

fn dispatch_region2(req: RpcRequest, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    use RpcRequest::*;
    match req {
        RegionFromPath { fill_rule, flatten, cmds } => region2::from_path(fill_rule, flatten, &cmds, cache, pins),
        RegionFromAsset { asset, height_world } => region2::from_asset(asset, height_world, cache, pins),
        RegionFromField { cols, rows, min, max, level, values_le } => {
            region2::from_field(mathdraw_core::Field2Spec { cols, rows, min, max }, level, &values_le, cache, pins)
        }
        RegionBool { region_op, a, b } => region2::bool_op(region_op, a, b, cache, pins),
        RegionComponents { region } => region2::components(region, cache),
        RegionSign { region, points } => region2::sign(region, &points, cache),
        RegionSignedDistance { region, points } => region2::signed_distance(region, &points, cache),
        RegisterRegion { region, extrusion } => region2::register_region_mesh(region, extrusion, cache, pins),
        _ => unreachable!(),
    }
}

fn dispatch_render(req: RpcRequest, cache: &mut DaemonCache, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    use RpcRequest::*;
    match req {
        ProjectPoint { camera, viewport_pt, point } => render::project_point(camera, viewport_pt, point),
        MeasureScene { camera, viewport_pt, scene } => render::measure_scene(camera, viewport_pt, &scene, cache, pins),
        PrepareScene { scene } => prepared::prepare(scene, cache, pins),
        RenderPreparedFrame { prepared: h, view, viewport_pt, updates } => {
            prepared::render(h, &updates, &view, viewport_pt, cache, pins)
        }
        MeasurePreparedFrame { prepared: h, camera, viewport_pt, updates } => {
            prepared::measure(h, &updates, camera, viewport_pt, cache)
        }
        Render2DOverlay { viewport_pt, layer } => render::render_2d_overlay(viewport_pt, &layer, cache, pins),
        TransformBox { diagram, spec } => render::transform_box(&diagram, &spec, cache, pins),
        StackBoxes { diagrams } => render::stack_boxes(&diagrams, cache, pins),
        RenderWith { view, viewport_pt, scene } => render::render_2d(viewport_pt, &scene, &view, cache, pins),
        _ => unreachable!(),
    }
}

fn dispatch_export(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    anim: &mut export::AnimSessionState,
) -> RpcResponse {
    use RpcRequest::*;
    match req {
        ExportPdf { path, diagram, pdf_spec } => export::pdf(&path, &diagram, &pdf_spec, cache),
        ExportSvg { path, diagram } => export::svg(&path, &diagram, cache),
        ExportGlb { path, scene } => export::glb(&path, &scene, cache, pins),
        BeginAnim {
            path,
            frame_count,
            fps_num,
            fps_den,
            coord_mode,
            coord_scale,
            playback_mode,
            export_policy,
            background,
            gop_size,
            predictive_paths,
        } => export::begin_anim(
            &path,
            frame_count,
            fps_num,
            fps_den,
            coord_mode,
            coord_scale,
            playback_mode,
            export_policy,
            background,
            gop_size,
            predictive_paths,
            anim,
        ),
        PushAnimFrame { anim_id, frame_idx, diagram } => {
            export::push_anim_frame(anim_id, frame_idx, &diagram, cache, anim)
        }
        FinishAnim { anim_id } => export::finish_anim(anim_id, anim),
        AbortAnim { anim_id } => export::abort_anim(anim_id, anim),
        _ => unreachable!(),
    }
}
