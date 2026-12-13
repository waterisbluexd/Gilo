use std::collections::HashSet;

use godot::classes::Camera3D;
use godot::prelude::*;

use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::visibility::{center_chunk, chunk_ranges};

const UNLOAD_HYSTERESIS_CHUNKS: i32 = 2;

impl GiloChunkManager {
    pub(super) fn required_chunks(&self, camera: &Gd<Camera3D>) -> HashSet<ChunkKey> {
        let chunk_size = self.active_chunk_config.size as f32;
        let margin = self.view_margin_chunks.clamp(0, 8) as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let (min_x, max_x, min_z, max_z) = chunk_ranges(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            margin,
            max_radius,
        );
        let mut required = HashSet::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                required.insert(self.key(x, z));
            }
        }
        required
    }

    pub(super) fn visible_chunks(&self, camera: &Gd<Camera3D>) -> Vec<ChunkKey> {
        let chunk_size = self.active_chunk_config.size as f32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let (min_x, max_x, min_z, max_z) = chunk_ranges(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            0,
            max_radius,
        );
        let mut visible = Vec::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let key = self.key(x, z);
                if self.required.iter().any(|k| *k == key) {
                    visible.push(key);
                }
            }
        }
        visible
    }

    pub(super) fn observe_height_bounds(&mut self, minimum: f32, maximum: f32) {
        self.terrain_min_height = self.terrain_min_height.min(minimum);
        self.terrain_max_height = self.terrain_max_height.max(maximum);
    }

    pub(super) fn reset_height_bounds(&mut self) {
        self.terrain_min_height = 0.06;
        self.terrain_max_height = 2.4;
        let water = self.terrain_settings().water;
        if water.enabled {
            self.terrain_min_height = self
                .terrain_min_height
                .min((water.water_level - water.pond_depth) as f32);
        }
        if let Some(mesh) = &self.bootstrap_mesh {
            let bounds = mesh.get_aabb();
            self.observe_height_bounds(bounds.position.y, bounds.position.y + bounds.size.y);
        }
    }

    pub(super) fn required_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        self.required.iter().fold(None, |bounds, key| {
            Some(match bounds {
                Some((min_x, max_x, min_z, max_z)) => (
                    min_x.min(key.coord.x),
                    max_x.max(key.coord.x),
                    min_z.min(key.coord.z),
                    max_z.max(key.coord.z),
                ),
                None => (key.coord.x, key.coord.x, key.coord.z, key.coord.z),
            })
        })
    }

    pub(super) fn find_obsolete(
        &self,
        _camera_x: i32,
        _camera_z: i32,
    ) -> Vec<ChunkKey> {
        let required_bounds = self.required_bounds();
        self.loaded
            .keys()
            .filter(|key| {
                let outside_retention = required_bounds.is_none_or(|(min_x, max_x, min_z, max_z)| {
                    key.coord.x < min_x - UNLOAD_HYSTERESIS_CHUNKS
                        || key.coord.x > max_x + UNLOAD_HYSTERESIS_CHUNKS
                        || key.coord.z < min_z - UNLOAD_HYSTERESIS_CHUNKS
                        || key.coord.z > max_z + UNLOAD_HYSTERESIS_CHUNKS
                });
                let configuration_mismatch = key.seed != self.active_seed
                    || key.settings != self.settings_signature
                    || key.chunk_size_bits != self.active_chunk_config.size.to_bits()
                    || key.chunk_resolution != self.active_chunk_config.resolution;
                !self.required.iter().any(|k| *k == **key) && (configuration_mismatch || outside_retention)
            })
            .copied()
            .collect()
    }

    pub(super) fn camera_center(&self, camera: &Gd<Camera3D>, center_height: f32) -> (i32, i32) {
        center_chunk(camera, self.active_chunk_config.size as f32, center_height)
    }
}
