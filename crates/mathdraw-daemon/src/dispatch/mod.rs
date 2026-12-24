mod assets;
pub(crate) mod export;
mod field3;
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
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use crate::cache::DaemonCache;
use crate::protocol::{RpcRequest, RpcResponse};

/// Shared thread-safe runtime state across all concurrent client connections.
pub(crate) struct DaemonShared {
    pub(crate) cache: Arc<Mutex<DaemonCache>>,
    pub(crate) cas_client: Arc<Mutex<CasWorkerClient>>,
    pub(crate) anims: Arc<export::AnimRegistry>,
    pub(crate) active_transform_jobs: Arc<AtomicUsize>,
}

impl DaemonShared {
    pub(crate) fn new(cache: DaemonCache, cas_client: CasWorkerClient) -> Self {
        Self {
            cache: Arc::new(Mutex::new(cache)),
            cas_client: Arc::new(Mutex::new(cas_client)),
            anims: Arc::new(export::AnimRegistry::default()),
            active_transform_jobs: Arc::new(AtomicUsize::new(0)),
        }
    }
}

/// Dispatches a single RPC request against the shared daemon runtime and active scope pins.
/// Heavy geometry, 3D rendering, 2D vectorization, and export paths release the cache lock
/// while executing compute so multiple client connections scale across CPU cores.
pub(super) fn dispatch_request(
    req: RpcRequest,
    shared: &DaemonShared,
    pins: &mut HashSet<GeomHandle>,
    anim: &mut export::AnimOwnership,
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

        // Lock-free concurrent heavy compute paths
        RegisterPolyhedron { vertices, faces } => {
            geometry::register_polyhedron_concurrent(&vertices, &faces, &shared.cache, pins)
        }
        UpdateMeshVertices { target, positions, vertex_colors } => geometry::update_mesh_vertices_concurrent(
            &target,
            &positions,
            vertex_colors.as_deref(),
            &shared.cache,
            pins,
        ),
        SetVertexColors { target, colors } => {
            geometry::set_vertex_colors_concurrent(&target, &colors, &shared.cache, pins)
        }
        MeshFromField3D { spec, level, boundary, values_le } => field3::mesh_from_field3_concurrent(
            spec,
            level,
            boundary,
            &values_le,
            &shared.active_transform_jobs,
            &shared.cache,
            pins,
        ),
        MeshFromImplicit { eq, spec, level, boundary, project_steps } => field3::mesh_from_implicit_concurrent(
            field3::ImplicitParams { eq: &eq, spec, level, boundary, project_steps },
            &shared.active_transform_jobs,
            &shared.cache,
            pins,
        ),
        MeshSignedDistance3D { target, sign_mode, query } => field3::mesh_signed_distance3_concurrent(
            &target,
            sign_mode,
            &query,
            &shared.active_transform_jobs,
            &shared.cache,
            pins,
        ),
        RenderWith { view, viewport_pt, scene } => {
            render::render_2d_concurrent(viewport_pt, &scene, &view, &shared.cache, pins)
        }
        TransformBox { diagram, spec } => {
            render::transform_box_concurrent(&diagram, &spec, &shared.active_transform_jobs, &shared.cache, pins)
        }
        StackBoxes { diagrams } => render::stack_boxes_concurrent(&diagrams, &shared.cache, pins),
        req @ (ExportPdf { .. }
        | ExportSvg { .. }
        | BeginAnim { .. }
        | PushAnimFrame { .. }
        | FinishAnim { .. }
        | AbortAnim { .. }) => dispatch_export_concurrent(req, shared, anim),
        EndSession => {
            anim.abort_owned(&shared.anims);
            shared.cache.lock().unwrap().unpin_session(pins);
            RpcResponse::Ok
        }

        // Remaining requests execute under the cache lock
        other => dispatch_locked(other, shared, pins),
    }
}

fn dispatch_locked(req: RpcRequest, shared: &DaemonShared, pins: &mut HashSet<GeomHandle>) -> RpcResponse {
    use RpcRequest::*;
    let mut cache = shared.cache.lock().unwrap();
    match req {
        req @ (RegisterPrimitive { .. }
        | RegisterParamSurface { .. }
        | TransformMesh { .. }
        | RegisterLoft { .. }
        | RegisterRevolve { .. }
        | BuildInstancedMesh { .. }
        | BoundingBox { .. }) => dispatch_geometry(req, &mut cache, pins),

        req @ (RegionFromPath { .. }
        | RegionFromAsset { .. }
        | RegionFromField { .. }
        | RegionBool { .. }
        | RegionComponents { .. }
        | RegionSign { .. }
        | RegionSignedDistance { .. }
        | RegisterRegion(_)
        | RegisterExtrude(_)) => dispatch_region2(req, &mut cache, pins),

        req @ (Split { .. }
        | BoolOp { .. }
        | ProjectMesh { .. }
        | UnwrapItems { .. }
        | WrapWith { .. }
        | IntersectCurveSurface { .. }
        | Sweep { .. }
        | IntersectSurfaces(_)) => {
            let mut cas = shared.cas_client.lock().unwrap();
            dispatch_operations(req, &mut cache, pins, &mut cas)
        }

        req @ (ShapeText { .. }
        | BuildPositionedGlyphRun { .. }
        | GetGlyphOutline { .. }
        | GetGlyphRunItems { .. }
        | GetRunOutlines { .. }
        | BuildGlyphRunAsset { .. }) => {
            text::dispatch(req, &mut cache, pins).unwrap_or_else(|error| RpcResponse::Err { error })
        }

        req @ (FormulaAsset { .. }
        | ImportAsset { .. }
        | ImportPdfDoc { .. }
        | ExtractPdfPage { .. }
        | BuildPath2D { .. }
        | ParseSvgPath { .. }
        | BuildPixelAsset(_)
        | ImportMesh3D { .. }) => dispatch_assets(req, &mut cache, pins),

        req @ (ProjectPoint { .. }
        | MeasureScene { .. }
        | PrepareScene { .. }
        | RenderPreparedFrame { .. }
        | MeasurePreparedFrame { .. }
        | Render2DOverlay { .. }) => dispatch_render(req, &mut cache, pins),

        ExportGlb { path, scene } => export::glb(&path, &scene, &mut cache, pins),
        _ => unreachable!(),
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
        RegisterRevolve { profile_rz, angle_range, u_segs, opts } => {
            geometry::register_revolve(&profile_rz, angle_range, u_segs, opts, cache, pins)
        }
        BuildInstancedMesh { target, instances } => geometry::build_instanced_mesh(&target, &instances, cache, pins),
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
        RegisterRegion(req) => region2::register_region_mesh(req.region, cache, pins),
        RegisterExtrude(req) => region2::register_extrude_mesh(req.region, req.extrusion, cache, pins),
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
        _ => unreachable!(),
    }
}

fn dispatch_export_concurrent(req: RpcRequest, shared: &DaemonShared, anim: &mut export::AnimOwnership) -> RpcResponse {
    use RpcRequest::*;
    match req {
        ExportPdf { path, diagram, pdf_spec } => {
            let resolved = export::collect_layout_panel_arcs(&diagram, &mut shared.cache.lock().unwrap());
            match resolved {
                Ok(r) => export::pdf_owned(&path, &r, &pdf_spec),
                Err(error) => RpcResponse::Err { error },
            }
        }
        ExportSvg { path, diagram } => {
            let resolved = export::collect_layout_panel_arcs(&diagram, &mut shared.cache.lock().unwrap());
            match resolved {
                Ok(r) => export::svg_owned(&path, &r),
                Err(error) => RpcResponse::Err { error },
            }
        }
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
            &shared.anims,
            anim,
        ),
        PushAnimFrame { anim_id, frame_idx, diagram } => {
            let resolved = export::collect_layout_panel_arcs(&diagram, &mut shared.cache.lock().unwrap());
            match resolved.and_then(|frame| shared.anims.push_frame(anim_id, frame_idx, frame)) {
                Ok(()) => RpcResponse::Ok,
                Err(error) => RpcResponse::Err { error },
            }
        }
        FinishAnim { anim_id } => export::finish_anim(anim_id, &shared.anims, anim),
        AbortAnim { anim_id } => export::abort_anim(anim_id, &shared.anims, anim),
        _ => unreachable!(),
    }
}
