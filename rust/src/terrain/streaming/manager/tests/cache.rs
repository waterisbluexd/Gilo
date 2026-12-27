use crate::terrain::generation::StageTimings;
use crate::terrain::mesh::MeshData;
use crate::terrain::streaming::cache::{ChunkCoordKey, ChunkKey, MeshCache, cache_completed_mesh};
use std::sync::Arc;

#[test]
fn cache_identity_distinguishes_geometry_configurations() {
    let base = ChunkKey {
        seed: 4,
        coord: ChunkCoordKey { x: -1, z: 2 },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    };
    let changed_size = ChunkKey {
        chunk_size_bits: 24.0_f64.to_bits(),
        ..base
    };
    let changed_resolution = ChunkKey {
        chunk_resolution: 64,
        ..base
    };
    assert!(base != changed_size);
    assert!(base != changed_resolution);
}

#[test]
fn completed_mesh_is_cached_even_when_no_longer_required() {
    let key = ChunkKey {
        seed: 4,
        coord: ChunkCoordKey { x: 2, z: -3 },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    };
    let mesh = Arc::new(MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Vec::new(),
        min_height: 0.0,
        max_height: 0.0,
        trees: Vec::new(),
        tree_forest_density_micros: 0,
        tree_patch_noise_micros: 0,
        tree_biome_field_micros: 0,
        tree_placement_prob_micros: 0,
        tree_terrain_height_micros: 0,
        tree_variant_scale_micros: 0,
        tree_loop_total_micros: 0,
        tree_hashing_early_reject_micros: 0,
        tree_unaccounted_micros: 0,
        tree_candidates: 0,
        tree_accepted: 0,
        tree_underwater_rejected: 0,
        mesh_packing_micros: 0,
        stage_timings: StageTimings::default(),
    });
    let mut cache = MeshCache::default();

    let (required, evicted) = cache_completed_mesh(&mut cache, key, Arc::clone(&mesh), false, 4);
    assert!(!required);
    assert!(evicted.is_empty());
    assert!(Arc::ptr_eq(&cache.get(key).unwrap(), &mesh));
}

#[test]
fn cache_eviction_removes_oldest() {
    let mut cache = MeshCache::default();
    let k1 = ChunkKey {
        seed: 1,
        coord: ChunkCoordKey { x: 0, z: 0 },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    };
    let k2 = ChunkKey {
        seed: 1,
        coord: ChunkCoordKey { x: 1, z: 0 },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    };
    let k3 = ChunkKey {
        seed: 1,
        coord: ChunkCoordKey { x: 2, z: 0 },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    };
    let mesh = Arc::new(MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Vec::new(),
        min_height: 0.0,
        max_height: 0.0,
        trees: Vec::new(),
        tree_forest_density_micros: 0,
        tree_patch_noise_micros: 0,
        tree_biome_field_micros: 0,
        tree_placement_prob_micros: 0,
        tree_terrain_height_micros: 0,
        tree_variant_scale_micros: 0,
        tree_loop_total_micros: 0,
        tree_hashing_early_reject_micros: 0,
        tree_unaccounted_micros: 0,
        tree_candidates: 0,
        tree_accepted: 0,
        tree_underwater_rejected: 0,
        mesh_packing_micros: 0,
        stage_timings: StageTimings::default(),
    });

    let (_, _) = cache_completed_mesh(&mut cache, k1, Arc::clone(&mesh), true, 2);
    let (_, _) = cache_completed_mesh(&mut cache, k2, Arc::clone(&mesh), true, 2);
    // k1 should be evicted when k3 is inserted
    let (_, evicted) = cache_completed_mesh(&mut cache, k3, Arc::clone(&mesh), true, 2);
    assert_eq!(evicted, vec![k1]);

    assert!(cache.get(k1).is_none());
    assert!(cache.get(k2).is_some());
    assert!(cache.get(k3).is_some());
}
