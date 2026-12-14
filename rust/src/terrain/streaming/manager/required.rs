use std::collections::HashSet;

use godot::classes::Camera3D;
use godot::prelude::*;

use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::visibility::{center_chunk, chunk_ranges};

const UNLOAD_HYSTERESIS_CHUNKS: i32 = 2;

/// Parameters for constructing a [`RequiredKey`] without Godot types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequiredKeyParams {
    pub bounds: (i32, i32, i32, i32),
    pub max_stream_radius_chunks: i32,
    pub view_margin_chunks: i32,
    pub chunk_size_bits: u64,
    pub revision: u64,
    pub settings_signature: u64,
    pub terrain_min_height_bits: u32,
    pub terrain_max_height_bits: u32,
    pub lod_resolution: usize,
    pub max_required_chunks: i64,
}

/// Lightweight key describing the factors that determine the required chunk set.
/// When this key is unchanged between frames, the required set (and therefore
/// the expensive frustum bounds computation) can be reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequiredKey {
    pub min_x: i32,
    pub max_x: i32,
    pub min_z: i32,
    pub max_z: i32,
    pub max_stream_radius_chunks: i32,
    pub view_margin_chunks: i32,
    pub chunk_size_bits: u64,
    pub revision: u64,
    pub settings_signature: u64,
    pub terrain_min_height_bits: u32,
    pub terrain_max_height_bits: u32,
    pub lod_resolution: usize,
    pub max_required_chunks: i64,
}

impl RequiredKey {
    /// Pure constructor from precomputed bounds and settings. No Godot types.
    pub fn from_bounds(params: RequiredKeyParams) -> Self {
        let (min_x, max_x, min_z, max_z) = params.bounds;
        Self {
            min_x,
            max_x,
            min_z,
            max_z,
            max_stream_radius_chunks: params.max_stream_radius_chunks,
            view_margin_chunks: params.view_margin_chunks,
            chunk_size_bits: params.chunk_size_bits,
            revision: params.revision,
            settings_signature: params.settings_signature,
            terrain_min_height_bits: params.terrain_min_height_bits,
            terrain_max_height_bits: params.terrain_max_height_bits,
            lod_resolution: params.lod_resolution,
            max_required_chunks: params.max_required_chunks,
        }
    }

    /// Compute the bounds key from camera + settings. This is the same
    /// computation used by `required_chunks`, so both stay consistent.
    #[allow(clippy::too_many_arguments)]
    pub fn compute(
        camera: &Gd<Camera3D>,
        terrain_min_height: f32,
        terrain_max_height: f32,
        chunk_size: f32,
        margin: i32,
        max_radius: i32,
        revision: u64,
        settings_signature: u64,
        lod_resolution: usize,
        max_required_chunks: i64,
    ) -> Self {
        let bounds = chunk_ranges(
            camera,
            terrain_min_height,
            terrain_max_height,
            chunk_size,
            margin,
            max_radius,
        );
        Self::from_bounds(RequiredKeyParams {
            bounds,
            max_stream_radius_chunks: max_radius,
            view_margin_chunks: margin,
            chunk_size_bits: chunk_size.to_bits() as u64,
            revision,
            settings_signature,
            terrain_min_height_bits: terrain_min_height.to_bits(),
            terrain_max_height_bits: terrain_max_height.to_bits(),
            lod_resolution,
            max_required_chunks,
        })
    }
}

pub(super) fn should_obsolete_chunk(
    key: &ChunkKey,
    required_coords: &std::collections::HashSet<(i32, i32)>,
    required_bounds: Option<(i32, i32, i32, i32)>,
    active_seed: u32,
    settings_signature: u64,
    active_chunk_size_bits: u64,
) -> bool {
    let outside_retention = required_bounds.is_none_or(|(min_x, max_x, min_z, max_z)| {
        key.coord.x < min_x - UNLOAD_HYSTERESIS_CHUNKS
            || key.coord.x > max_x + UNLOAD_HYSTERESIS_CHUNKS
            || key.coord.z < min_z - UNLOAD_HYSTERESIS_CHUNKS
            || key.coord.z > max_z + UNLOAD_HYSTERESIS_CHUNKS
    });
    let configuration_mismatch = key.seed != active_seed
        || key.settings != settings_signature
        || key.chunk_size_bits != active_chunk_size_bits;
    let coord_not_required = !required_coords.contains(&(key.coord.x, key.coord.z));
    coord_not_required && (configuration_mismatch || outside_retention)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_key(x: i32, z: i32) -> ChunkKey {
        ChunkKey {
            seed: 42,
            coord: crate::terrain::streaming::cache::ChunkCoordKey { x, z },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            skirt_depth_bits: 0.0_f32.to_bits(),
        }
    }

    #[test]
    fn chunk_leaving_view_is_obsolete() {
        let key = make_key(100, 100);
        let required_coords = std::collections::HashSet::from([(0, 0), (1, 0), (0, 1)]);
        let bounds = Some((-10, 10, -10, 10));
        assert!(should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn chunk_with_old_resolution_at_required_coord_is_not_obsolete() {
        let key = ChunkKey {
            seed: 42,
            coord: crate::terrain::streaming::cache::ChunkCoordKey { x: 0, z: 0 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 16,
            skirt_depth_bits: 0.0_f32.to_bits(),
        };
        let required_coords = std::collections::HashSet::from([(0, 0)]);
        let bounds = Some((-10, 10, -10, 10));
        assert!(!should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn seed_mismatch_for_not_required_coord_is_obsolete() {
        let key = ChunkKey {
            seed: 99,
            coord: crate::terrain::streaming::cache::ChunkCoordKey { x: 5, z: 5 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            skirt_depth_bits: 0.0_f32.to_bits(),
        };
        let required_coords = std::collections::HashSet::new();
        let bounds = None;
        assert!(should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn settings_mismatch_for_not_required_coord_is_obsolete() {
        let key = ChunkKey {
            seed: 42,
            coord: crate::terrain::streaming::cache::ChunkCoordKey { x: 5, z: 5 },
            settings: 99,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            skirt_depth_bits: 0.0_f32.to_bits(),
        };
        let required_coords = std::collections::HashSet::new();
        let bounds = None;
        assert!(should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn chunk_size_mismatch_for_not_required_coord_is_obsolete() {
        let key = ChunkKey {
            seed: 42,
            coord: crate::terrain::streaming::cache::ChunkCoordKey { x: 5, z: 5 },
            settings: 9,
            chunk_size_bits: 64.0_f64.to_bits(),
            chunk_resolution: 128,
            skirt_depth_bits: 0.0_f32.to_bits(),
        };
        let required_coords = std::collections::HashSet::new();
        let bounds = None;
        assert!(should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn required_coord_within_bounds_is_not_obsolete() {
        let key = make_key(0, 0);
        let required_coords = std::collections::HashSet::from([(0, 0)]);
        let bounds = Some((-10, 10, -10, 10));
        assert!(!should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }

    #[test]
    fn coord_outside_hysteresis_is_obsolete() {
        let key = make_key(15, 0);
        let required_coords = std::collections::HashSet::new();
        let bounds = Some((-10, 10, -10, 10));
        assert!(should_obsolete_chunk(
            &key,
            &required_coords,
            bounds,
            42,
            9,
            32.0_f64.to_bits(),
        ));
    }
}

impl GiloChunkManager {
    pub(super) fn required_chunks(
        &self,
        camera: &Gd<Camera3D>,
        lod_resolution: usize,
    ) -> HashSet<ChunkKey> {
        let chunk_size = self.active_chunk_config.size as f32;
        let margin = self.view_margin_chunks.clamp(0, 8) as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let key = RequiredKey::compute(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            margin,
            max_radius,
            self.generation_revision,
            self.settings_signature,
            lod_resolution,
            self.max_required_chunks,
        );
        let mut required: Vec<ChunkKey> = (key.min_z..=key.max_z)
            .flat_map(|z| (key.min_x..=key.max_x).map(move |x| self.key(x, z, lod_resolution)))
            .collect();
        // Cap at max_required_chunks: keep the N nearest to the camera center
        if self.max_required_chunks > 0 && required.len() > self.max_required_chunks as usize {
            let center = self.camera_center(
                camera,
                (self.terrain_min_height + self.terrain_max_height) * 0.5,
            );
            required.sort_unstable_by_key(|k| {
                let dx = k.coord.x as i64 - center.0 as i64;
                let dz = k.coord.z as i64 - center.1 as i64;
                dx * dx + dz * dz
            });
            required.truncate(self.max_required_chunks as usize);
        }
        required.into_iter().collect()
    }

    pub(super) fn visible_chunks(
        &self,
        camera: &Gd<Camera3D>,
        lod_resolution: usize,
    ) -> Vec<ChunkKey> {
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
                let key = self.key(x, z, lod_resolution);
                if self.required.contains(&key) {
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

    pub(super) fn find_obsolete(&self) -> Vec<ChunkKey> {
        let required_bounds = self.required_bounds();
        let required_coords: std::collections::HashSet<(i32, i32)> = self
            .required
            .iter()
            .map(|k| (k.coord.x, k.coord.z))
            .collect();
        self.loaded
            .keys()
            .filter(|key| {
                should_obsolete_chunk(
                    key,
                    &required_coords,
                    required_bounds,
                    self.active_seed,
                    self.settings_signature,
                    self.active_chunk_config.size.to_bits(),
                )
            })
            .copied()
            .collect()
    }

    pub(super) fn camera_center(&self, camera: &Gd<Camera3D>, center_height: f32) -> (i32, i32) {
        center_chunk(camera, self.active_chunk_config.size as f32, center_height)
    }
}
