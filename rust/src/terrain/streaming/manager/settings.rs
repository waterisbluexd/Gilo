use godot::classes::{Camera3D, Material};
use godot::prelude::*;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generator::ChunkConfig;
use crate::terrain::streaming::cache::{ChunkCoordKey, ChunkKey};
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::profiling::advance_generation_revision;

impl GiloChunkManager {
    pub(super) fn terrain_settings(&self) -> TerrainSettings {
        self.config
            .as_ref()
            .map(|config| config.bind().snapshot())
            .unwrap_or_default()
    }

    pub(super) fn sync_tree_variant_materials(&mut self) {
        let mut mats: Vec<Option<Gd<Material>>> = Vec::new();
        if let Some(config) = &self.config {
            if let Some(ts) = config.bind().tree_settings.clone() {
                for v in ts.bind().variants.iter_shared() {
                    mats.push(v.bind().material.clone());
                }
            }
        }
        if mats.is_empty() {
            mats.push(self.oak_tree_material.clone());
            mats.push(self.pine_tree_material.clone());
            mats.push(self.third_tree_material.clone());
        }
        self.tree_variant_materials = mats;
    }

    pub(super) fn chunk_config(&self) -> ChunkConfig {
        ChunkConfig {
            size: self.chunk_size,
            resolution: self.chunk_resolution.max(1) as usize,
            skirt_depth: self.lod_skirt_depth as f32,
        }
        .sanitized()
    }

    pub(super) fn current_signature(&self) -> u64 {
        self.terrain_settings().signature()
    }

    pub(super) fn key(&self, x: i32, z: i32, resolution: usize) -> ChunkKey {
        ChunkKey {
            seed: self.seed as u32,
            coord: ChunkCoordKey { x, z },
            settings: self.settings_signature,
            chunk_size_bits: self.active_chunk_config.size.to_bits(),
            chunk_resolution: resolution,
            skirt_depth_bits: self.active_chunk_config.skirt_depth.to_bits(),
        }
    }

    pub(super) fn camera(&self) -> Option<Gd<Camera3D>> {
        self.base()
            .get_node_or_null(&self.camera_path)?
            .try_cast::<Camera3D>()
            .ok()
    }

    /// Apply settings change: detect signature/seed/config drift, bump
    /// revision, clear all transient state, reset height bounds.
    pub(super) fn apply_settings_change(&mut self, same_chunk_size: bool) {
        self.settings_signature = self.current_signature();
        self.generation_revision = advance_generation_revision(self.generation_revision);
        self.active_seed = self.seed as u32;
        self.active_chunk_config = self.chunk_config();
        self.required.clear();
        self.state.clear_for_revision();
        self.bootstrap_key = None;
        self.fill_started = None;
        self.reset_height_bounds();
        self.last_required_key = None;
        self.schedule_dirty = true;

        if !same_chunk_size {
            let loaded_keys: Vec<_> = self.loaded.keys().copied().collect();
            for key in loaded_keys {
                self.remove_loaded_chunk(key);
            }
        }
        self.sync_tree_variant_materials();
    }
}
