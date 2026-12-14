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
