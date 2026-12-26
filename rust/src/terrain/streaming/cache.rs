use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use crate::terrain::mesh::MeshData;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct ChunkKey {
    pub(super) seed: u32,
    pub(super) coord: ChunkCoordKey,
    pub(super) settings: u64,
    pub(super) chunk_size_bits: u64,
    pub(super) chunk_resolution: usize,
    pub(super) skirt_depth_bits: u32,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct ChunkCoordKey {
    pub(super) x: i32,
    pub(super) z: i32,
}

/// Lightweight metadata kept in the cache after a mesh has been uploaded to
/// Godot. The heavy CPU vertex/index arrays are released at that point
/// (Godot owns the GPU mesh), so revisiting the chunk regenerates it
/// off-thread rather than pinning ~1.5 MB of CPU RAM per cached chunk.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(super) struct StrippedMesh {
    pub(super) min_height: f32,
    pub(super) max_height: f32,
}

/// A cache entry is either the full `MeshData` (needed to re-upload to Godot
/// without regenerating) or, once uploaded, a lightweight `StrippedMesh`.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(super) enum CachedMesh {
    Full(Arc<MeshData>),
    Stripped(StrippedMesh),
}

impl CachedMesh {
    /// Returns the full mesh if still resident; `None` once stripped.
    pub(super) fn as_full(&self) -> Option<&Arc<MeshData>> {
        match self {
            CachedMesh::Full(m) => Some(m),
            CachedMesh::Stripped(_) => None,
        }
    }
}

#[derive(Default)]
pub(super) struct MeshCache {
    meshes: HashMap<ChunkKey, CachedMesh>,
    least_recent: VecDeque<ChunkKey>,
}

impl MeshCache {
    pub(super) fn get(&mut self, key: ChunkKey) -> Option<CachedMesh> {
        let mesh = self.meshes.get(&key)?.clone();
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        Some(mesh)
    }

    /// Downgrade a `Full` cache entry to `Stripped`, releasing the heavy CPU
    /// arrays. No-op if already stripped or absent.
    pub(super) fn strip_after_upload(&mut self, key: ChunkKey) {
        let stripped = self.meshes.get(&key).and_then(|entry| match entry {
            CachedMesh::Full(mesh) => Some(StrippedMesh {
                min_height: mesh.min_height,
                max_height: mesh.max_height,
            }),
            CachedMesh::Stripped(_) => None,
        });
        if let Some(stripped) = stripped {
            if let Some(CachedMesh::Full(mesh)) = self.meshes.remove(&key) {
                drop(mesh); // releases heavy CPU arrays if cache is the last owner
            }
            self.meshes.insert(key, CachedMesh::Stripped(stripped));
            // Keep LRU ordering: moved to the back.
            self.least_recent.retain(|entry| *entry != key);
            self.least_recent.push_back(key);
        }
    }

    pub(super) fn insert(
        &mut self,
        key: ChunkKey,
        mesh: CachedMesh,
        capacity: usize,
    ) -> Vec<ChunkKey> {
        let mut evicted = Vec::new();
        self.meshes.insert(key, mesh);
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        while self.meshes.len() > capacity {
            if let Some(oldest) = self.least_recent.pop_front() {
                self.meshes.remove(&oldest);
                evicted.push(oldest);
            } else {
                break;
            }
        }
        evicted
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = ChunkKey> + '_ {
        self.meshes.keys().copied()
    }
}

pub(super) fn cache_completed_mesh(
    cache: &mut MeshCache,
    key: ChunkKey,
    mesh: Arc<MeshData>,
    required: bool,
    capacity: usize,
) -> (bool, Vec<ChunkKey>) {
    let evicted = cache.insert(key, CachedMesh::Full(mesh), capacity);
    (required, evicted)
}
