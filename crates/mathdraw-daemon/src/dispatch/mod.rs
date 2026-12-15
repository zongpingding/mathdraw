mod assets;
mod export;
mod geometry;
mod mapping;
mod operations;
mod raster;
mod render;
mod scene;

use mathdraw_cas_worker::CasWorkerClient;
use mathdraw_core::{FormulaBackend, GeomHandle, ParamSurfaceGrid};
use std::collections::HashSet;

use crate::cache::DaemonCache;
use crate::protocol::{RpcRequest, RpcResponse};

/// Dispatches a single RPC request against the shared DaemonCache and active session pins.
pub(super) fn dispatch_request(
    req: RpcRequest,
    cache: &mut DaemonCache,
    pins: &mut HashSet<GeomHandle>,
    cas_client: &mut CasWorkerClient,
) -> RpcResponse {
    use RpcRequest::*;
    match req {
        RequireProtocol { version: 2 } => RpcResponse::Ok,
        RequireProtocol { .. } => RpcResponse::Err {
            error: crate::protocol::EngineError::new("PROTOCOL_MISMATCH", "expected MathDraw protocol 2"),
        },
        RegisterPrimitive { spec } => geometry::register_primitive(spec, cache, pins),
        RegisterParamSurface { u_count, v_count, u_range, v_range, points, normals, u_periodic, v_periodic } => {
            geometry::register_param_surface(
                ParamSurfaceGrid { u_count, v_count, u_range, v_range, points, normals, u_periodic, v_periodic },
                cache,
                pins,
            )
        }
        TransformMesh { target, matrix } => geometry::transform_mesh(&target, matrix, cache, pins),
        RegisterCone(params) => geometry::register_cone(params, cache, pins),
        RegisterLoft { sections, u_segs, v_subdivs, closed_u, smooth_v } => {
            geometry::register_loft(&sections, u_segs, v_subdivs, closed_u, smooth_v, cache, pins)
        }
        RegisterPolyhedron { vertices, faces } => geometry::register_polyhedron(&vertices, &faces, cache, pins),
        RegisterRevolve { profile_rz, angle_range, u_segs, opts } => {
            geometry::register_revolve(&profile_rz, angle_range, u_segs, opts, cache, pins)
        }
        ExtrudeAsset { asset, height_world, extrusion } => {
            assets::extrude_asset(asset, height_world, extrusion, cache, pins)
        }
        RegisterRegion { outer, holes, extrusion } => {
            geometry::register_region(mathdraw_core::ProfileRegion { outer, holes }, extrusion, cache, pins)
        }
        BuildInstancedMesh { target, instances } => geometry::build_instanced_mesh(&target, &instances, cache, pins),
        ApplyScalarColormap { target, scalars, palette, range } => {
            geometry::apply_scalar_colormap(&target, &scalars, palette, range, cache, pins)
        }
        SetVertexColors { target, colors } => geometry::set_vertex_colors(&target, &colors, cache, pins),
        BoundingBox { target } => geometry::bounding_box(&target, cache, pins),

        CutByPlane { target, plane, solver, opts } => {
            operations::cut_by_plane(&target, plane, solver, opts, cache, pins)
        }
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

        FormulaLayout { backend, source } => assets::formula(backend, &source, false, cache, pins),
        FormulaAsset { backend, source } => assets::formula(backend, &source, true, cache, pins),
        TexLayout { source } => assets::formula(FormulaBackend::LaTeX, &source, false, cache, pins),
        TexAsset { source } => assets::formula(FormulaBackend::LaTeX, &source, true, cache, pins),
        TextLayout { text, font_size_pt, font_path, color, flatten_opts } => {
            assets::text_layout(&text, font_size_pt, font_path.as_deref(), color, flatten_opts, cache, pins)
        }
        ImportAsset { path, kind } => assets::import_asset(&path, &kind, cache, pins),
        ImportPdfDoc { path } => assets::import_pdf_doc(&path, cache, pins),
        ExtractPdfPage { doc, page } => assets::extract_pdf_page(doc, page, cache, pins),
        BuildPath2D { items } => assets::build_path2d(&items, cache, pins),
        ParseSvgPath { d, fill, stroke, flatten_opts } => {
            assets::parse_svg_path(&d, fill, stroke, flatten_opts, cache, pins)
        }
        ImportMesh3D { path, opts } => assets::import_mesh3d(&path, opts, cache, pins),

        ProjectPoint { camera, viewport_pt, point } => render::project_point(camera, viewport_pt, point),
        RenderRaster(r) => raster::render(r, cache, pins),
        Render2DOverlay { viewport_pt, layer } => render::render_2d_overlay(viewport_pt, &layer, cache, pins),
        RenderWith { viewport_pt, scene, options } => render::render_2d(viewport_pt, &scene, options, cache, pins),

        ExportPdf { path, diagram, tex_labels } => export::pdf(&path, &diagram, tex_labels.as_deref(), cache),
        ExportSvg { path, diagram } => export::svg(&path, &diagram, cache),
        ExportGlb { path, scene } => export::glb(&path, &scene, cache, pins),
        EndSession => {
            cache.unpin_session(pins);
            RpcResponse::Ok
        }
    }
}
