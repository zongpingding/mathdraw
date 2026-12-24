//! Per-view visibility and ordering diagnostics enabled only when `MATHDRAW_PROFILE` is set.
use std::time::Instant;

/// Detailed counters and phase timings for one rendered 3D view.
#[derive(Clone, Debug, Default)]
pub struct VisibilityProfile {
    pub raw_projected_tris: usize,
    pub candidate_pairs: usize,
    pub unique_exact_pairs: usize,
    pub true_overlap_pairs: usize,
    pub coplanar_pairs: usize,
    pub penetrating_pairs: usize,
    pub mesh_scc_count: usize,
    pub max_mesh_scc_meshes: usize,
    pub max_mesh_scc_tris: usize,
    pub face_scc_count: usize,
    pub max_face_scc_tris: usize,
    pub cycle_faces: usize,
    pub split_orig_faces: usize,
    pub occlusion_diff_calls: usize,
    pub occlusion_diff_verts: usize,
    pub fragments: usize,
    pub fallback_reason: &'static str,
    pub clip_contours: usize,
    pub skirts: usize,
    pub index_us: u128,
    pub graph_us: u128,
    pub resolve_us: u128,
    pub split_component_us: u128,
    pub rebuild_us: u128,
    pub finish_us: u128,
    pub temp_mem_bytes: usize,
}

impl VisibilityProfile {
    /// Returns `Some(Self)` only when `MATHDRAW_PROFILE` is present in the environment.
    pub fn from_env() -> Option<Self> {
        std::env::var_os("MATHDRAW_PROFILE").map(|_| Self { fallback_reason: "none", ..Self::default() })
    }

    /// Records the first fallback reason encountered during this view.
    pub fn set_fallback(&mut self, reason: &'static str) {
        if self.fallback_reason.is_empty() || self.fallback_reason == "none" {
            self.fallback_reason = reason;
        }
    }

    /// Updates peak estimated temporary memory usage (in bytes).
    pub fn note_temp_mem(&mut self, bytes: usize) {
        if bytes > self.temp_mem_bytes {
            self.temp_mem_bytes = bytes;
        }
    }

    /// Prints a single machine-parseable `profile_vis` line to stderr.
    pub fn emit(&self, final_projected: usize) {
        let reason = if self.fallback_reason.is_empty() { "none" } else { self.fallback_reason };
        eprintln!(
            "profile_vis raw_projected={} final_projected={} candidates={} exact_pairs={} \
             true_overlaps={} coplanar={} penetrating={} mesh_sccs={} max_mesh_scc={} \
             max_mesh_scc_tris={} face_sccs={} max_face_scc={} cycle_faces={} \
             split_orig_faces={} occ_diff_calls={} occ_diff_verts={} fragments={} \
             fallback={} clip_contours={} skirts={} index_us={} graph_us={} \
             resolve_us={} split_component_us={} rebuild_us={} finish_us={} temp_mem_bytes={}",
            self.raw_projected_tris,
            final_projected,
            self.candidate_pairs,
            self.unique_exact_pairs,
            self.true_overlap_pairs,
            self.coplanar_pairs,
            self.penetrating_pairs,
            self.mesh_scc_count,
            self.max_mesh_scc_meshes,
            self.max_mesh_scc_tris,
            self.face_scc_count,
            self.max_face_scc_tris,
            self.cycle_faces,
            self.split_orig_faces,
            self.occlusion_diff_calls,
            self.occlusion_diff_verts,
            self.fragments,
            reason,
            self.clip_contours,
            self.skirts,
            self.index_us,
            self.graph_us,
            self.resolve_us,
            self.split_component_us,
            self.rebuild_us,
            self.finish_us,
            self.temp_mem_bytes,
        );
    }
}

/// Starts a timer only when profiling is active.
pub fn start_timer(prof: &Option<VisibilityProfile>) -> Option<Instant> {
    prof.as_ref().map(|_| Instant::now())
}
