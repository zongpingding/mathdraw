use crate::dispatch::prepared::PreparedScene;
use crate::protocol::EngineError;
use mathdraw_core::text::{FontInstance, FontSpec, GlyphRun};
use mathdraw_core::StampContent;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};

use mathdraw_core::scene::RenderedScene2D;
use mathdraw_core::{Asset2D, GeomHandle, PdfDocData, Region2Data, TriMesh3D, WrappedAsset3D, WrappedPolygon3D};

/// Content-addressed operator cache key persisting across ghcid reloads.
#[derive(Hash, Eq, PartialEq, Clone, Debug)]
pub struct OpCacheKey {
    pub op_name: &'static str,
    pub input_hashes: Vec<u64>,
    pub params_hash: u64,
}

/// Cache-level ledger entry for a deduplicated shared `Arc` allocation.
#[derive(Clone, Copy, Debug)]
struct SharedResourceEntry {
    bytes: usize,
    ref_count: usize,
}

/// Metadata tracking own vs shared memory footprint, session pinning, and LRU recency.
#[derive(Clone, Debug)]
pub struct CacheEntryMeta {
    pub handle: GeomHandle,
    pub own_bytes: usize,
    pub shared_keys: Vec<usize>,
    pub pin_count: u32,
    pub last_used_tick: u64,
}

/// Byte-budgeted LRU cache configuration (defaults to 512 MB per docs/ARCHITECTURE.md).
#[derive(Clone, Copy, Debug)]
pub struct DaemonCacheConfig {
    pub max_bytes: usize,
}

impl Default for DaemonCacheConfig {
    fn default() -> Self {
        Self { max_bytes: 512 * 1024 * 1024 }
    }
}

#[derive(Clone, Debug)]
pub struct CachedCurveBranches {
    pub branches: Vec<Vec<[f64; 3]>>,
    pub singularities: Vec<[f64; 3]>,
    pub backend: String,
    pub completeness: mathdraw_cas_worker::Completeness,
}

pub enum CachedPayload {
    Run(Arc<GlyphRun>),
    Mesh(std::sync::Arc<TriMesh3D>),
    WrappedAsset(std::sync::Arc<mathdraw_core::Decal>),
    Asset2D(Asset2D),
    PdfDoc(PdfDocData),
    RenderedPanel(Arc<RenderedScene2D>),
    CurveBranches(CachedCurveBranches),
    Region2(Region2Data),
    Prepared(std::sync::Arc<PreparedScene>),
    FramePanel(Arc<RenderedScene2D>),
}

pub struct DaemonCache {
    config: DaemonCacheConfig,
    next_handle: u64,
    tick: u64,
    own_bytes_total: usize,
    shared_bytes_total: usize,
    font_pool: HashMap<[u8; 32], Weak<FontInstance>>,
    recent_file: Weak<FontInstance>,
    shared_ledger: HashMap<usize, SharedResourceEntry>,
    entries: HashMap<GeomHandle, CachedPayload>,
    meta: HashMap<GeomHandle, CacheEntryMeta>,
    handle_hashes: HashMap<GeomHandle, u64>,
    op_index: HashMap<OpCacheKey, Vec<GeomHandle>>,
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish() & (u64::MAX >> 1)
}

pub(crate) fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    match rmp_serde::to_vec(val) {
        Ok(bytes) => hash_bytes(&bytes),
        Err(_) => {
            // High-bit hashes are uncacheable. Never alias an encodable key or a later failure.
            use std::sync::atomic::{AtomicU64, Ordering};
            static NONCE: AtomicU64 = AtomicU64::new(1 << 63);
            NONCE.fetch_add(1, Ordering::Relaxed)
        }
    }
}

fn estimate_mesh_own_bytes(mesh: &TriMesh3D) -> usize {
    let v_bytes = mesh.vertices.len() * std::mem::size_of::<mathdraw_core::MeshVertex>();
    let i_bytes = mesh.indices.len() * std::mem::size_of::<[usize; 3]>();
    let c_bytes = mesh.vertex_colors.as_ref().map_or(0, |c| c.len() * std::mem::size_of::<[f32; 3]>());
    // Include approximate BVH overhead factor plus own metadata; shared Arc surfaces are tracked in shared_ledger.
    (v_bytes + i_bytes + c_bytes + mesh.grid_edges.as_ref().map_or(0, Vec::len))
        .saturating_mul(2)
        .saturating_add(mesh.estimated_own_metadata_bytes())
        .max(256)
}

fn estimate_wrapped_bytes(poly: &WrappedPolygon3D) -> usize {
    let v_bytes =
        bytes(&poly.vertices_3d) + bytes(&poly.normals_3d) + bytes(&poly.uv_vertices) + bytes(&poly.boundary_loop);
    let t_bytes = bytes(&poly.triangles);
    (v_bytes + t_bytes).max(128)
}

fn estimate_wrapped_asset_bytes(wa: &WrappedAsset3D) -> usize {
    match wa {
        WrappedAsset3D::Polys(ps) => ps.iter().map(estimate_wrapped_bytes).sum::<usize>().max(128),
        WrappedAsset3D::Raster(r) => (bytes(&r.image.rgba)
            + bytes(&r.vertices_3d)
            + bytes(&r.normals_3d)
            + bytes(&r.uv_norm)
            + bytes(&r.triangles))
        .max(256),
    }
}

fn estimate_asset_bytes(a: &Asset2D) -> usize {
    match a {
        Asset2D::Text(_) => size_of::<Asset2D>(),
        Asset2D::Vector { shapes, .. } => shapes_bytes(shapes).max(256),
        Asset2D::Raster { image, .. } => image.rgba.len().max(256),
    }
}

fn estimate_region2_bytes(r: &Region2Data) -> usize {
    let pts: usize = r.components.iter().map(|c| c.outer.len() + c.holes.iter().map(Vec::len).sum::<usize>()).sum();
    (pts * 16 + r.components.len() * 64).max(128)
}

fn estimate_branches_bytes(res: &CachedCurveBranches) -> usize {
    let pts: usize = res.branches.iter().map(|b| b.len()).sum();
    ((pts + res.singularities.len()) * 24).max(128)
}

fn bytes<T>(items: &Vec<T>) -> usize {
    items.capacity() * std::mem::size_of::<T>()
}

fn shapes_bytes(shapes: &Vec<mathdraw_core::VectorShape2D>) -> usize {
    bytes(shapes)
        + shapes
            .iter()
            .map(|s| bytes(&s.exterior) + bytes(&s.holes) + s.holes.iter().map(bytes).sum::<usize>())
            .sum::<usize>()
}

fn paint_bytes(items: &Vec<mathdraw_core::Paint>) -> usize {
    bytes(items)
        + items
            .iter()
            .map(|p| match &p.ink {
                mathdraw_core::Ink::Group(children) => paint_bytes(children),
                _ => 0,
            })
            .sum::<usize>()
}

fn estimate_panel_bytes(p: &RenderedScene2D) -> usize {
    let mut size = std::mem::size_of_val(p)
        + bytes(&p.meshes)
        + paint_bytes(&p.paint)
        + bytes(&p.curves)
        + bytes(&p.wrapped_rasters)
        + bytes(&p.labels)
        + bytes(&p.wrapped_polys)
        + bytes(&p.overlays_2d);
    for m in &p.meshes {
        size += m
            .silhouette_stroke
            .iter()
            .chain(&m.hidden_silhouette_stroke)
            .chain(m.material.mesh_edge.iter().map(|e| e.style()))
            .map(|s| bytes(&s.dash_pt))
            .sum::<usize>();
        size += bytes(&m.front_tris)
            + bytes(&m.back_tris)
            + bytes(&m.front_mesh_edges)
            + bytes(&m.back_mesh_edges)
            + m.smooth_silhouettes.heap_bytes()
            + m.hidden_smooth_silhouettes.heap_bytes()
            + bytes(&m.front_clip_contours)
            + bytes(&m.back_clip_contours);
        for c in m.front_clip_contours.iter().chain(&m.back_clip_contours) {
            size += bytes(&c.points);
        }
    }
    for c in &p.curves {
        size += bytes(&c.visible_stroke.dash_pt)
            + bytes(&c.segments)
            + bytes(&c.visible_clip)
            + c.visible_clip.iter().map(|r| bytes(&r.points)).sum::<usize>();
        for seg in &c.segments {
            size += bytes(&seg.points) + seg.colors.as_ref().map_or(0, bytes);
        }
    }
    for poly in p.labels.iter().chain(&p.wrapped_polys) {
        size += bytes(&poly.tris) + bytes(&poly.contours) + poly.contours.iter().map(bytes).sum::<usize>();
    }
    let mut images = std::collections::HashSet::new();
    for r in &p.wrapped_rasters {
        if images.insert(r.rgb.as_ptr()) {
            size += r.rgb.len() + r.alpha.len();
        }
        size += bytes(&r.clip_rings) + r.clip_rings.iter().map(bytes).sum::<usize>();
    }
    for layer in &p.overlays_2d {
        size += overlay_layer_bytes(layer);
    }
    size.max(256)
}

fn shared_run(run: &Arc<GlyphRun>, shared: &mut HashMap<usize, usize>) {
    let font = &run.font;
    let key = Arc::as_ptr(run) as usize;
    let alloc = size_of::<GlyphRun>() + bytes(&run.items) + run.text.as_ref().map_or(0, String::capacity);
    shared.insert(key, alloc);
    shared.insert(Arc::as_ptr(font) as usize, size_of::<FontInstance>() + bytes(&font.key().axes));
    shared.insert(font.bytes().as_ptr() as usize, font.bytes().len());
}

fn overlay_layer_bytes(layer: &mathdraw_core::Overlay2DLayer) -> usize {
    let mut size = bytes(&layer.nodes) + layer.clip_cmds.as_ref().map_or(0, bytes);
    for node in &layer.nodes {
        size += match node {
            mathdraw_core::OverlayNode::Path(item) => {
                bytes(&item.cmds) + item.stroke.as_ref().map_or(0, |s| bytes(&s.dash_pt))
            }
            mathdraw_core::OverlayNode::Stamp(stamp) => match &stamp.content {
                StampContent::Vector(v) => shapes_bytes(v),
                StampContent::Text(_) => 0,
                StampContent::Raster(r) => {
                    size_of_val(&**r)
                        + r.rgb.len()
                        + r.alpha.len()
                        + bytes(&r.clip_rings)
                        + r.clip_rings.iter().map(bytes).sum::<usize>()
                }
            },
            mathdraw_core::OverlayNode::TriBatch(tris) => bytes(tris),
            mathdraw_core::OverlayNode::Group(child) => overlay_layer_bytes(child),
        };
    }
    size
}

fn collect_shared_overlay(layer: &mathdraw_core::Overlay2DLayer, shared: &mut HashMap<usize, usize>) {
    for node in &layer.nodes {
        match node {
            mathdraw_core::OverlayNode::Stamp(stamp) => {
                if let StampContent::Text(t) = &stamp.content {
                    shared_run(&t.run, shared);
                }
            }
            mathdraw_core::OverlayNode::Group(child) => collect_shared_overlay(child, shared),
            _ => {}
        }
    }
}

fn shared_panel(panel: &RenderedScene2D) -> HashMap<usize, usize> {
    let mut shared = HashMap::new();
    for layer in &panel.overlays_2d {
        collect_shared_overlay(layer, &mut shared);
    }
    shared
}

impl DaemonCache {
    pub fn font(&mut self, spec: &FontSpec) -> Result<Arc<FontInstance>, EngineError> {
        let previous = self.recent_file.upgrade();
        let font = FontInstance::load_reusing(spec, previous.as_deref())?;
        let shared = self.intern_font(font);
        if spec.path.is_some() {
            self.recent_file = Arc::downgrade(&shared);
        }
        Ok(shared)
    }

    fn intern_font(&mut self, font: FontInstance) -> Arc<FontInstance> {
        let id = font.key().fingerprint();
        if let Some(existing) = self.font_pool.get(&id).and_then(Weak::upgrade) {
            return existing;
        }
        self.font_pool.retain(|_, weak| weak.strong_count() > 0);
        let shared = self.font_pool.values().filter_map(Weak::upgrade).find(|f| f.key().digest == font.key().digest);
        let font = Arc::new(font.share_bytes(shared.as_deref()));
        self.font_pool.insert(id, Arc::downgrade(&font));
        font
    }

    pub fn run(&self, h: GeomHandle) -> Result<Arc<GlyphRun>, EngineError> {
        match self.entries.get(&h) {
            Some(CachedPayload::Run(r)) => Ok(r.clone()),
            _ => Err(EngineError::new("INVALID_HANDLE", "expected live GlyphRun")),
        }
    }

    fn insert_budgeted(
        &mut self,
        payload: CachedPayload,
        own: usize,
        shared: HashMap<usize, usize>,
        hash: u64,
        pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        // Evicting the last older owner may change the incremental cost.
        loop {
            let extra =
                shared.iter().filter(|(k, _)| !self.shared_ledger.contains_key(*k)).map(|(_, b)| *b).sum::<usize>();
            let need = own.saturating_add(extra);
            if self.total_bytes().saturating_add(need) <= self.config.max_bytes {
                break;
            }
            self.reserve(need)?;
        }
        Ok(self.insert_payload_with_shared(payload, own, shared.into_iter().collect(), hash, pins))
    }

    pub fn insert_run(
        &mut self,
        run: Arc<GlyphRun>,
        hash: u64,
        pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        let mut shared = HashMap::new();
        shared_run(&run, &mut shared);
        self.insert_budgeted(CachedPayload::Run(run), size_of::<CachedPayload>(), shared, hash, pins)
    }

    pub fn insert_text_asset(
        &mut self,
        run: &Arc<GlyphRun>,
        color: mathdraw_core::ColorRgba,
        hash: u64,
        pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        let mut shared = HashMap::new();
        shared_run(run, &mut shared);
        self.insert_budgeted(CachedPayload::Asset2D(run.asset(color)), size_of::<CachedPayload>(), shared, hash, pins)
    }

    pub fn new(config: DaemonCacheConfig) -> Self {
        Self {
            config,
            next_handle: 1,
            tick: 0,
            own_bytes_total: 0,
            shared_bytes_total: 0,
            font_pool: HashMap::new(),
            recent_file: Weak::new(),
            shared_ledger: HashMap::new(),
            entries: HashMap::new(),
            meta: HashMap::new(),
            handle_hashes: HashMap::new(),
            op_index: HashMap::new(),
        }
    }

    pub(crate) fn profile_residency(&self, root: usize, local: usize) {
        eprintln!(
            "profile entries={} own_bytes={} shared_bytes={} root_pins={root} local_pins={local}",
            self.entries.len(),
            self.own_bytes_total,
            self.shared_bytes_total
        );
    }

    pub fn total_bytes(&self) -> usize {
        self.own_bytes_total.saturating_add(self.shared_bytes_total)
    }

    #[cfg(test)]
    pub fn own_bytes(&self) -> usize {
        self.own_bytes_total
    }

    #[cfg(test)]
    pub fn shared_bytes(&self) -> usize {
        self.shared_bytes_total
    }

    #[cfg(test)]
    pub fn pinned_over_budget_bytes(&self) -> usize {
        self.total_bytes().saturating_sub(self.config.max_bytes)
    }

    pub fn content_hash_of(&self, handle: GeomHandle) -> Option<u64> {
        self.handle_hashes.get(&handle).copied()
    }

    pub fn get_mesh(&mut self, handle: GeomHandle) -> Option<&TriMesh3D> {
        self.touch(handle);
        self.peek_mesh(handle)
    }

    pub fn mesh_arc(&self, h: GeomHandle) -> Option<std::sync::Arc<TriMesh3D>> {
        match self.entries.get(&h)? {
            CachedPayload::Mesh(m) => Some(m.clone()),
            _ => None,
        }
    }
    pub fn peek_mesh(&self, handle: GeomHandle) -> Option<&TriMesh3D> {
        match self.entries.get(&handle) {
            Some(CachedPayload::Mesh(m)) => Some(m),
            _ => None,
        }
    }

    pub fn get_wrapped_asset(&mut self, handle: GeomHandle) -> Option<&std::sync::Arc<mathdraw_core::Decal>> {
        self.touch(handle);
        match self.entries.get(&handle) {
            Some(CachedPayload::WrappedAsset(a)) => Some(a),
            _ => None,
        }
    }

    pub fn get_asset(&mut self, handle: GeomHandle) -> Option<&Asset2D> {
        self.touch(handle);
        self.asset_ref(handle)
    }

    pub fn asset_ref(&self, handle: GeomHandle) -> Option<&Asset2D> {
        match self.entries.get(&handle) {
            Some(CachedPayload::Asset2D(a)) => Some(a),
            _ => None,
        }
    }

    pub fn get_pdf_doc(&mut self, handle: GeomHandle) -> Option<&PdfDocData> {
        self.touch(handle);
        match self.entries.get(&handle) {
            Some(CachedPayload::PdfDoc(d)) => Some(d),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn get_panel(&self, handle: GeomHandle) -> Option<&RenderedScene2D> {
        match self.entries.get(&handle) {
            Some(CachedPayload::RenderedPanel(p) | CachedPayload::FramePanel(p)) => Some(p.as_ref()),
            _ => None,
        }
    }

    pub fn panel_arc(&self, handle: GeomHandle) -> Option<Arc<RenderedScene2D>> {
        match self.entries.get(&handle) {
            Some(CachedPayload::RenderedPanel(p) | CachedPayload::FramePanel(p)) => Some(Arc::clone(p)),
            _ => None,
        }
    }

    pub fn get_region2(&mut self, handle: GeomHandle) -> Option<&Region2Data> {
        self.touch(handle);
        self.peek_region2(handle)
    }

    pub fn peek_region2(&self, handle: GeomHandle) -> Option<&Region2Data> {
        match self.entries.get(&handle) {
            Some(CachedPayload::Region2(r)) => Some(r),
            _ => None,
        }
    }

    pub fn get_curve_branches(&mut self, handle: GeomHandle) -> Option<&CachedCurveBranches> {
        self.touch(handle);
        match self.entries.get(&handle) {
            Some(CachedPayload::CurveBranches(b)) => Some(b),
            _ => None,
        }
    }

    pub(crate) fn touch(&mut self, handle: GeomHandle) {
        self.tick += 1;
        if let Some(m) = self.meta.get_mut(&handle) {
            m.last_used_tick = self.tick;
        }
    }

    /// Looks up an operator cache key, ensuring all referenced handles still exist.
    pub fn lookup_op(&mut self, key: &OpCacheKey, session_pins: &mut HashSet<GeomHandle>) -> Option<Vec<GeomHandle>> {
        let handles = self.op_index.get(key)?.clone();
        if !handles.iter().all(|h| self.entries.contains_key(h)) {
            self.op_index.remove(key);
            return None;
        }
        for &h in &handles {
            self.pin_handle(h, session_pins);
        }
        if std::env::var_os("MATHDRAW_PROFILE").is_some() {
            eprintln!("profile cache_hits=1");
        }
        Some(handles)
    }

    pub fn insert_op_result(&mut self, key: OpCacheKey, handles: Vec<GeomHandle>) {
        if key.params_hash >> 63 == 0 && key.input_hashes.iter().all(|h| h >> 63 == 0) {
            self.op_index.insert(key, handles);
        }
    }

    pub fn insert_mesh(
        &mut self,
        mesh: TriMesh3D,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let own_bytes = estimate_mesh_own_bytes(&mesh);
        let shared = mesh.shared_surface_allocs();
        self.insert_payload_with_shared(
            CachedPayload::Mesh(std::sync::Arc::new(mesh)),
            own_bytes,
            shared,
            content_hash,
            session_pins,
        )
    }

    pub fn insert_wrapped_asset(
        &mut self,
        wa: mathdraw_core::Decal,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = estimate_wrapped_asset_bytes(&wa.asset) + bytes(&wa.planes);
        self.insert_payload(CachedPayload::WrappedAsset(wa.into()), bytes, content_hash, session_pins)
    }

    pub fn insert_asset(
        &mut self,
        asset: Asset2D,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = estimate_asset_bytes(&asset);
        self.insert_payload(CachedPayload::Asset2D(asset), bytes, content_hash, session_pins)
    }

    pub fn insert_pdf_doc(
        &mut self,
        doc: PdfDocData,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = doc.bytes.len().max(256);
        self.insert_payload(CachedPayload::PdfDoc(doc), bytes, content_hash, session_pins)
    }

    pub fn insert_panel(
        &mut self,
        panel: RenderedScene2D,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        let bytes = estimate_panel_bytes(&panel);
        let shared = shared_panel(&panel);
        let payload = CachedPayload::RenderedPanel(Arc::new(panel));
        if shared.is_empty() {
            return Ok(self.insert_payload(payload, bytes, content_hash, session_pins));
        }
        self.insert_budgeted(payload, bytes, shared, content_hash, session_pins)
    }

    pub fn insert_region2(
        &mut self,
        region: Region2Data,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = estimate_region2_bytes(&region);
        self.insert_payload(CachedPayload::Region2(region), bytes, content_hash, session_pins)
    }

    pub fn insert_curve_branches(
        &mut self,
        res: CachedCurveBranches,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = estimate_branches_bytes(&res);
        self.insert_payload(CachedPayload::CurveBranches(res), bytes, content_hash, session_pins)
    }

    pub(crate) fn fresh_id(&mut self) -> GeomHandle {
        let handle = GeomHandle(self.next_handle);
        self.next_handle += 1;
        handle
    }

    fn reserve(&mut self, bytes: usize) -> Result<(), EngineError> {
        self.evict_to(self.config.max_bytes.saturating_sub(bytes));
        if self.total_bytes().saturating_add(bytes) > self.config.max_bytes {
            return Err(EngineError::new(
                "CACHE_BUDGET_EXCEEDED",
                format!(
                    "cache budget {} bytes, retained {} bytes, additional {} bytes required",
                    self.config.max_bytes,
                    self.total_bytes(),
                    bytes
                ),
            ));
        }
        Ok(())
    }

    pub(crate) fn insert_prepared(
        &mut self,
        mut scene: PreparedScene,
        bytes: usize,
        pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        if let Err(error) = self.reserve(bytes) {
            self.unpin_session(&mut scene.dependencies);
            return Err(error);
        }
        Ok(self.insert_payload(CachedPayload::Prepared(scene.into()), bytes, 0, pins))
    }

    pub(crate) fn prepared(&self, h: GeomHandle) -> Option<std::sync::Arc<PreparedScene>> {
        if let Some(CachedPayload::Prepared(scene)) = self.entries.get(&h) {
            Some(scene.clone())
        } else {
            None
        }
    }

    pub(crate) fn insert_frame_panel(
        &mut self,
        panel: RenderedScene2D,
        pins: &mut HashSet<GeomHandle>,
    ) -> Result<GeomHandle, EngineError> {
        let bytes = estimate_panel_bytes(&panel);
        let shared = shared_panel(&panel);
        self.insert_budgeted(CachedPayload::FramePanel(Arc::new(panel)), bytes, shared, 0, pins)
    }

    fn insert_payload(
        &mut self,
        payload: CachedPayload,
        own_bytes: usize,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        self.insert_payload_with_shared(payload, own_bytes, Vec::new(), content_hash, session_pins)
    }

    fn insert_payload_with_shared(
        &mut self,
        payload: CachedPayload,
        own_bytes: usize,
        shared_allocs: Vec<(usize, usize)>,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let handle = self.fresh_id();
        self.tick += 1;

        let mut shared_keys = Vec::with_capacity(shared_allocs.len());
        for (key, bytes) in shared_allocs {
            shared_keys.push(key);
            let entry = self.shared_ledger.entry(key).or_insert_with(|| {
                self.shared_bytes_total = self.shared_bytes_total.saturating_add(bytes);
                SharedResourceEntry { bytes, ref_count: 0 }
            });
            entry.ref_count += 1;
        }

        self.entries.insert(handle, payload);
        self.handle_hashes.insert(handle, content_hash);
        self.meta
            .insert(handle, CacheEntryMeta { handle, own_bytes, shared_keys, pin_count: 0, last_used_tick: self.tick });
        self.own_bytes_total = self.own_bytes_total.saturating_add(own_bytes);
        self.pin_handle(handle, session_pins);
        self.evict_lru_if_needed();
        handle
    }

    pub fn pin_handle(&mut self, handle: GeomHandle, session_pins: &mut HashSet<GeomHandle>) {
        self.touch(handle);
        if session_pins.insert(handle) {
            if let Some(m) = self.meta.get_mut(&handle) {
                m.pin_count = m.pin_count.saturating_add(1);
            }
        }
    }

    /// Unpins every handle owned by the ending session or lexical scope and triggers LRU eviction.
    pub fn unpin_session(&mut self, session_pins: &mut HashSet<GeomHandle>) {
        self.release_pins(session_pins.drain());
        self.evict_lru_if_needed();
    }

    fn release_pins(&mut self, handles: impl IntoIterator<Item = GeomHandle>) {
        for handle in handles {
            let Some(meta) = self.meta.get_mut(&handle) else { continue };
            meta.pin_count = meta.pin_count.saturating_sub(1);
            let transient =
                matches!(self.entries.get(&handle), Some(CachedPayload::Prepared(_) | CachedPayload::FramePanel(_)));
            if meta.pin_count == 0 && transient {
                self.remove_handle(handle);
            }
        }
    }

    fn evict_lru_if_needed(&mut self) {
        self.evict_to(self.config.max_bytes);
    }

    fn evict_to(&mut self, limit: usize) {
        if self.total_bytes() <= limit {
            return;
        }
        let mut candidates: Vec<(u64, GeomHandle)> =
            self.meta.values().filter(|m| m.pin_count == 0).map(|m| (m.last_used_tick, m.handle)).collect();
        candidates.sort_by_key(|&(tick, _)| tick);

        for (_, handle) in candidates {
            if self.total_bytes() <= limit {
                break;
            }
            self.remove_handle(handle);
        }
        self.op_index.retain(|_, hs| hs.iter().all(|h| self.entries.contains_key(h)));
    }

    fn release_shared_key(&mut self, key: usize) {
        let Some(entry) = self.shared_ledger.get_mut(&key) else { return };
        entry.ref_count = entry.ref_count.saturating_sub(1);
        if entry.ref_count == 0 {
            let released = entry.bytes;
            self.shared_ledger.remove(&key);
            self.shared_bytes_total = self.shared_bytes_total.saturating_sub(released);
        }
    }

    fn remove_handle(&mut self, handle: GeomHandle) {
        // Release ledger references BEFORE dropping the payload so Arc addresses remain live during lookup.
        if let Some(m) = self.meta.remove(&handle) {
            self.own_bytes_total = self.own_bytes_total.saturating_sub(m.own_bytes);
            for key in m.shared_keys {
                self.release_shared_key(key);
            }
        }
        if let Some(CachedPayload::Prepared(scene)) = self.entries.remove(&handle) {
            self.release_pins(scene.dependencies.iter().copied());
        }
        self.handle_hashes.remove(&handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_invalidates_partial_results_but_keeps_live_hits() {
        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 400 });
        let mut pins = HashSet::new();
        let mut held = HashSet::new();
        let key = |params_hash| OpCacheKey { op_name: "test", input_hashes: vec![], params_hash };
        let handles: Vec<_> = (0..5).map(|i| cache.insert_mesh(TriMesh3D::new(), i, &mut pins)).collect();
        cache.insert_op_result(key(1), handles.clone());
        cache.insert_op_result(key(2), vec![handles[0]]);
        assert_eq!(cache.lookup_op(&key(2), &mut held), Some(vec![handles[0]]));
        cache.unpin_session(&mut pins);
        assert!(!cache.op_index.contains_key(&key(1)));
        assert_eq!(cache.lookup_op(&key(2), &mut held), Some(vec![handles[0]]));
        assert!(cache.total_bytes() <= 400);
    }

    #[test]
    fn session_pinning_blocks_eviction_until_end_session() {
        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 400 });
        let mut pins = HashSet::new();

        let h1 = cache.insert_mesh(TriMesh3D::new(), 11, &mut pins);
        let h2 = cache.insert_mesh(TriMesh3D::new(), 22, &mut pins);
        assert!(cache.get_mesh(h1).is_some());
        assert!(cache.get_mesh(h2).is_some());

        cache.unpin_session(&mut pins);
        assert!(cache.total_bytes() <= 400);
        assert!(cache.get_mesh(h1).is_none());
        assert!(cache.get_mesh(h2).is_some());
    }

    #[test]
    fn shared_surface_counted_once_across_entries_and_freed_on_last_eviction() {
        use mathdraw_core::{ParamSurfaceGrid, SphereSpec};
        let mut cache = DaemonCache::new(DaemonCacheConfig { max_bytes: 0 });
        let mut pins_a = HashSet::new();
        let mut pins_b = HashSet::new();

        // Build a parametric grid mesh with a non-trivial shared GridSurface.
        let mut pts = Vec::new();
        for iu in 0..=24 {
            let u = iu as f64 / 24.0;
            for iv in 0..=24 {
                let v = iv as f64 / 24.0;
                pts.push([u, v, 0.2 * (u * 3.0).sin() * (v * 3.0).cos()]);
            }
        }
        let m1 = TriMesh3D::from_param_grid(ParamSurfaceGrid {
            points: pts,
            normals: vec![[0.0, 0.0, 1.0]; 25 * 25],
            u_count: 25,
            v_count: 25,
            u_range: (0.0, 1.0),
            v_range: (0.0, 1.0),
            u_periodic: false,
            v_periodic: false,
        });
        let m2 = m1.clone();
        let h1 = cache.insert_mesh(m1, 101, &mut pins_a);
        let shared_after_one = cache.shared_bytes();
        assert!(shared_after_one > 1024, "expected non-trivial shared GridSurface bytes");
        assert!(cache.pinned_over_budget_bytes() > 0);

        // Second entry sharing the exact same Arc<SurfaceInstance> / Arc<GridSurface> must NOT double-count shared bytes!
        let h2 = cache.insert_mesh(m2, 102, &mut pins_b);
        assert_eq!(cache.shared_bytes(), shared_after_one, "shared resource must not be double-counted");

        // Trigger lazy UV index build via inverse_uv on h1, which was already budgeted at insertion.
        let chart = cache.peek_mesh(h1).unwrap().primary_chart().unwrap();
        let point = chart.eval_uv(0.5, 0.5).unwrap().0;
        assert!(chart.inverse_uv(point).is_some());

        let shared_after_lazy = cache.shared_bytes();
        assert_eq!(shared_after_lazy, shared_after_one);

        // Unpinning first session evicts h1 (max_bytes = 0), but h2 still holds the shared GridSurface!
        cache.unpin_session(&mut pins_a);
        assert!(cache.peek_mesh(h1).is_none());
        assert!(cache.peek_mesh(h2).is_some());
        assert_eq!(cache.shared_bytes(), shared_after_lazy, "shared bytes must persist while h2 is live");

        // Unpinning second session evicts h2 and brings ledger cleanly back to zero baseline.
        cache.unpin_session(&mut pins_b);
        assert_eq!(cache.own_bytes(), 0);
        assert_eq!(cache.shared_bytes(), 0);
        assert_eq!(cache.total_bytes(), 0);

        // Sanity: unrelated sphere mesh also returns cleanly to zero after unpin.
        let _ = cache.insert_mesh(
            TriMesh3D::sphere(SphereSpec { center: glam::DVec3::ZERO, radius: 1.0, u_segs: 12, v_segs: 8 }),
            200,
            &mut pins_a,
        );
        cache.unpin_session(&mut pins_a);
        assert_eq!(cache.total_bytes(), 0);
    }
}

#[test]
fn failed_serialization_bypasses_operator_cache() {
    struct Bad;
    impl serde::Serialize for Bad {
        fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("invalid"))
        }
    }
    let key = OpCacheKey { op_name: "fixture", input_hashes: vec![], params_hash: hash_serde(&Bad) };
    let mut cache = DaemonCache::new(DaemonCacheConfig::default());
    cache.insert_op_result(key.clone(), vec![]);
    assert_ne!(key.params_hash, hash_serde(&Bad));
    assert!(cache.lookup_op(&key, &mut HashSet::new()).is_none());
}
