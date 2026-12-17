use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use mathdraw_core::scene::RenderedScene2D;
use mathdraw_core::{Asset2D, GeomHandle, PdfDocData, Region2Data, TriMesh3D, WrappedAsset3D, WrappedPolygon3D};

/// Content-addressed operator cache key persisting across ghcid reloads.
#[derive(Hash, Eq, PartialEq, Clone, Debug)]
pub struct OpCacheKey {
    pub op_name: &'static str,
    pub input_hashes: Vec<u64>,
    pub params_hash: u64,
}

/// Metadata tracking memory footprint, session pinning, and LRU recency.
#[derive(Clone, Debug)]
pub struct CacheEntryMeta {
    pub handle: GeomHandle,
    pub estimated_bytes: usize,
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
}

pub enum CachedPayload {
    Mesh(TriMesh3D),
    WrappedAsset(std::sync::Arc<mathdraw_core::Decal>),
    Asset2D(Asset2D),
    PdfDoc(PdfDocData),
    RenderedPanel(RenderedScene2D),
    CurveBranches(CachedCurveBranches),
    Region2(Region2Data),
}

pub struct DaemonCache {
    config: DaemonCacheConfig,
    next_handle: u64,
    tick: u64,
    total_bytes: usize,
    entries: HashMap<GeomHandle, CachedPayload>,
    meta: HashMap<GeomHandle, CacheEntryMeta>,
    handle_hashes: HashMap<GeomHandle, u64>,
    op_index: HashMap<OpCacheKey, Vec<GeomHandle>>,
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn hash_serde<T: serde::Serialize>(val: &T) -> u64 {
    let bytes = rmp_serde::to_vec(val).unwrap_or_default();
    hash_bytes(&bytes)
}

fn estimate_mesh_bytes(mesh: &TriMesh3D) -> usize {
    let v_bytes = mesh.vertices.len() * std::mem::size_of::<mathdraw_core::MeshVertex>();
    let i_bytes = mesh.indices.len() * std::mem::size_of::<[usize; 3]>();
    let c_bytes = mesh.vertex_colors.as_ref().map_or(0, |c| c.len() * std::mem::size_of::<[f32; 3]>());
    // Include approximate BVH overhead factor.
    (v_bytes + i_bytes + c_bytes + mesh.grid_edges.as_ref().map_or(0, Vec::len))
        .saturating_mul(2)
        .saturating_add(mesh.estimated_surface_bytes())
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
        size += bytes(&m.front_tris)
            + bytes(&m.back_tris)
            + bytes(&m.front_mesh_edges)
            + bytes(&m.back_mesh_edges)
            + bytes(&m.smooth_silhouettes)
            + bytes(&m.hidden_smooth_silhouettes)
            + bytes(&m.front_clip_contours)
            + bytes(&m.back_clip_contours);
        for c in m.front_clip_contours.iter().chain(&m.back_clip_contours) {
            size += bytes(&c.points);
        }
    }
    for c in &p.curves {
        size += bytes(&c.segments)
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
        size += bytes(&layer.items) + bytes(&layer.stamped_assets) + layer.clip_cmds.as_ref().map_or(0, bytes);
        for item in &layer.items {
            size += bytes(&item.cmds);
        }
        for stamp in &layer.stamped_assets {
            size += shapes_bytes(&stamp.shapes);
        }
    }
    size.max(256)
}

impl DaemonCache {
    pub fn new(config: DaemonCacheConfig) -> Self {
        Self {
            config,
            next_handle: 1,
            tick: 0,
            total_bytes: 0,
            entries: HashMap::new(),
            meta: HashMap::new(),
            handle_hashes: HashMap::new(),
            op_index: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn content_hash_of(&self, handle: GeomHandle) -> Option<u64> {
        self.handle_hashes.get(&handle).copied()
    }

    pub fn get_mesh(&mut self, handle: GeomHandle) -> Option<&TriMesh3D> {
        self.touch(handle);
        self.peek_mesh(handle)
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

    pub fn get_panel(&self, handle: GeomHandle) -> Option<&RenderedScene2D> {
        match self.entries.get(&handle) {
            Some(CachedPayload::RenderedPanel(p)) => Some(p),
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
        self.op_index.insert(key, handles);
    }

    pub fn insert_mesh(
        &mut self,
        mesh: TriMesh3D,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let bytes = estimate_mesh_bytes(&mesh);
        self.insert_payload(CachedPayload::Mesh(mesh), bytes, content_hash, session_pins)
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
    ) -> GeomHandle {
        let bytes = estimate_panel_bytes(&panel);
        self.insert_payload(CachedPayload::RenderedPanel(panel), bytes, content_hash, session_pins)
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

    fn insert_payload(
        &mut self,
        payload: CachedPayload,
        estimated_bytes: usize,
        content_hash: u64,
        session_pins: &mut HashSet<GeomHandle>,
    ) -> GeomHandle {
        let handle = GeomHandle(self.next_handle);
        self.next_handle += 1;
        self.tick += 1;

        self.entries.insert(handle, payload);
        self.handle_hashes.insert(handle, content_hash);
        self.meta.insert(handle, CacheEntryMeta { handle, estimated_bytes, pin_count: 0, last_used_tick: self.tick });
        self.total_bytes += estimated_bytes;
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
        for handle in session_pins.drain() {
            if let Some(m) = self.meta.get_mut(&handle) {
                m.pin_count = m.pin_count.saturating_sub(1);
            }
        }
        self.evict_lru_if_needed();
    }

    fn evict_lru_if_needed(&mut self) {
        if self.total_bytes <= self.config.max_bytes {
            return;
        }
        let mut candidates: Vec<(u64, GeomHandle)> =
            self.meta.values().filter(|m| m.pin_count == 0).map(|m| (m.last_used_tick, m.handle)).collect();
        candidates.sort_by_key(|&(tick, _)| tick);

        for (_, handle) in candidates {
            if self.total_bytes <= self.config.max_bytes {
                break;
            }
            self.remove_handle(handle);
        }
        self.op_index.retain(|_, hs| hs.iter().all(|h| self.entries.contains_key(h)));
    }

    fn remove_handle(&mut self, handle: GeomHandle) {
        if let Some(m) = self.meta.remove(&handle) {
            self.total_bytes = self.total_bytes.saturating_sub(m.estimated_bytes);
        }
        self.entries.remove(&handle);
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
}
