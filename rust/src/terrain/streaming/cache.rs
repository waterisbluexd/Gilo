use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use crate::terrain::generator::TreeInstance;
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

/// Key for the tree cache: only chunk coord, not resolution or settings.
/// Tree placement depends on seed + coord + settings, not mesh resolution,
/// so the same tree list is valid across LOD changes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct TreeCacheKey {
    pub(super) seed: u32,
    pub(super) coord: ChunkCoordKey,
}

#[derive(Default)]
pub(super) struct MeshCache {
    meshes: HashMap<ChunkKey, Arc<MeshData>>,
    least_recent: VecDeque<ChunkKey>,
}

impl MeshCache {
    pub(super) fn get(&mut self, key: ChunkKey) -> Option<Arc<MeshData>> {
        let mesh = self.meshes.get(&key)?.clone();
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        Some(mesh)
    }

    pub(super) fn insert(
        &mut self,
        key: ChunkKey,
        mesh: Arc<MeshData>,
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

/// Bounded LRU cache for tree lists keyed by (seed, chunk coord).
/// Stores the full generate_trees() output (including shadow-margin trees)
/// so it can be reused across LOD resolution changes.
#[derive(Default)]
pub(super) struct TreeCache {
    trees: HashMap<TreeCacheKey, Arc<Vec<TreeInstance>>>,
    least_recent: VecDeque<TreeCacheKey>,
}

impl TreeCache {
    pub(super) fn get(&mut self, key: TreeCacheKey) -> Option<Arc<Vec<TreeInstance>>> {
        let trees = self.trees.get(&key)?.clone();
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        Some(trees)
    }

    pub(super) fn insert(
        &mut self,
        key: TreeCacheKey,
        trees: Arc<Vec<TreeInstance>>,
        capacity: usize,
    ) -> Vec<TreeCacheKey> {
        let mut evicted = Vec::new();
        self.trees.insert(key, trees);
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        while self.trees.len() > capacity {
            if let Some(oldest) = self.least_recent.pop_front() {
                self.trees.remove(&oldest);
                evicted.push(oldest);
            } else {
                break;
            }
        }
        evicted
    }

    pub(super) fn clear(&mut self) {
        self.trees.clear();
        self.least_recent.clear();
    }

    pub(super) fn len(&self) -> usize {
        self.trees.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.trees.is_empty()
    }
}

pub(super) fn cache_completed_mesh(
    cache: &mut MeshCache,
    key: ChunkKey,
    mesh: Arc<MeshData>,
    required: bool,
    capacity: usize,
) -> (bool, Vec<ChunkKey>) {
    let evicted = cache.insert(key, mesh, capacity);
    (required, evicted)
}
