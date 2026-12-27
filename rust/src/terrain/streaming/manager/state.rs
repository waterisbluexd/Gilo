use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::terrain::mesh::MeshData;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::water::pond_mesh::PondMeshData;

/// Pure Rust streaming state, no godot types.
///
/// Holds all mutable state that transitions between "submitted",
/// "generating", "pending upload", "failed", and "cached".
#[derive(Debug, Default, Clone)]
pub struct StreamState {
    pub pending_uploads: VecDeque<(ChunkKey, Arc<MeshData>, Option<PondMeshData>)>,
    pub pending_keys: HashSet<ChunkKey>,
    pub generating: HashSet<ChunkKey>,
    pub failed_keys: HashSet<ChunkKey>,
    pub has_ponds: HashMap<ChunkKey, bool>,
    pub tree_cache_hits: u64,
    pub tree_cache_misses: u64,
}

impl StreamState {
    pub fn new() -> Self {
        Self {
            pending_uploads: VecDeque::new(),
            pending_keys: HashSet::new(),
            generating: HashSet::new(),
            failed_keys: HashSet::new(),
            has_ponds: HashMap::new(),
            tree_cache_hits: 0,
            tree_cache_misses: 0,
        }
    }

    /// Called after a job is successfully submitted to the worker pool.
    /// The key moves into `generating`, not `pending_keys`.
    pub fn mark_submitted(&mut self, key: ChunkKey) {
        self.generating.insert(key);
    }

    /// Called when a result arrives from workers. Removes the key from
    /// `generating` (the job is no longer in flight).
    pub fn mark_result_received(&mut self, key: &ChunkKey) {
        self.generating.remove(key);
    }

    /// Push a completed mesh + optional pond data onto the upload queue.
    /// The key is inserted into `pending_keys` only here.
    pub fn queue_upload(
        &mut self,
        key: ChunkKey,
        mesh_data: Arc<MeshData>,
        pond_data: Option<PondMeshData>,
    ) {
        self.pending_uploads.push_back((key, mesh_data, pond_data));
        self.pending_keys.insert(key);
    }

    /// Pop the next upload from the queue. Removes the key from
    /// `pending_keys`.
    pub fn pop_upload(&mut self) -> Option<(ChunkKey, Arc<MeshData>, Option<PondMeshData>)> {
        let (key, mesh_data, pond_data) = self.pending_uploads.pop_front()?;
        self.pending_keys.remove(&key);
        Some((key, mesh_data, pond_data))
    }

    /// Record a failed full-generation job. The key is added to `failed_keys`
    /// so it is excluded from scheduling until the revision changes.
    pub fn mark_failed(&mut self, key: ChunkKey) {
        self.failed_keys.insert(key);
    }

    /// Clear all transient state for a new generation revision.
    pub fn clear_for_revision(&mut self) {
        self.pending_uploads.clear();
        self.pending_keys.clear();
        self.generating.clear();
        self.failed_keys.clear();
        self.has_ponds.clear();
    }

    /// Retain only entries whose key is still required.
    pub fn prune_required(&mut self, required: &HashSet<ChunkKey>) {
        self.pending_uploads
            .retain(|(key, _, _)| required.contains(key));
        self.pending_keys.retain(|key| required.contains(key));
    }

    /// Remove a key from all state sets when a chunk is unloaded or evicted.
    /// Does NOT remove has_ponds entries (those are pruned on cache eviction
    /// and on reset/revision change).
    pub fn remove_key(&mut self, key: &ChunkKey) {
        self.pending_keys.remove(key);
        self.generating.remove(key);
        self.failed_keys.remove(key);
        // has_ponds is NOT removed here; it is pruned when the mesh cache
        // evicts the entry, and on clear_for_revision.
        // pending_uploads entries for this key are pruned by prune_required
        // using the required set, not by individual removal.
    }

    /// Check invariants used by debug_assert in update_stream.
    /// `cache_keys` are keys present in the mesh cache; `loaded_keys` are
    /// keys present in the scene tree. Every has_ponds entry must be in one
    /// of those two sets.
    pub fn check_invariants(
        &self,
        cache_keys: &std::collections::HashSet<ChunkKey>,
        loaded_keys: &std::collections::HashSet<ChunkKey>,
    ) -> bool {
        // Every key in pending_keys must have a matching entry in pending_uploads.
        let pending_upload_keys: HashSet<&ChunkKey> =
            self.pending_uploads.iter().map(|(k, _, _)| k).collect();
        let pending_keys_ok = self
            .pending_keys
            .iter()
            .all(|k| pending_upload_keys.contains(k));

        // No key may be in both pending_keys and generating.
        let no_overlap = self
            .pending_keys
            .iter()
            .all(|k| !self.generating.contains(k));

        // Every has_ponds entry must be in cache or loaded.
        let has_ponds_valid = self
            .has_ponds
            .keys()
            .all(|k| cache_keys.contains(k) || loaded_keys.contains(k));

        pending_keys_ok && no_overlap && has_ponds_valid
    }

    pub fn is_pending(&self, key: &ChunkKey) -> bool {
        self.pending_keys.contains(key)
    }

    pub fn is_generating(&self, key: &ChunkKey) -> bool {
        self.generating.contains(key)
    }

    pub fn is_failed(&self, key: &ChunkKey) -> bool {
        self.failed_keys.contains(key)
    }
}
