use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::streaming::cache::{ChunkKey, MeshCache};
use crate::terrain::streaming::manager::jobs::ChunkWorkers;
use crate::terrain::streaming::manager::scheduling::plan_and_submit;
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::manager::tests::support::{
    failed_result, make_key, pond_empty, pond_with_vertices, full_result, pond_only_result,
    StubWorkers,
};
use crate::terrain::streaming::manager::results_free::{apply_result, ResultContext};
use std::collections::HashSet;

fn settings() -> TerrainSettings {
    TerrainSettings::default()
}

fn required_set() -> HashSet<ChunkKey> {
    HashSet::from([make_key(0, 0), make_key(1, 0), make_key(0, 1)])
}

#[test]
fn queue_full_on_cache_hit_path_key_not_left_in_pending_keys() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    // Insert cached mesh but make workers reject submissions
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let workers = StubWorkers::new().with_submit_ok(false);
    let required = required_set();
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );

    // Queue full: key should NOT be in pending_keys, NOT in generating
    assert!(summary.queue_full);
    assert!(!state.is_pending(&key));
    assert!(!state.is_generating(&key));
    // Key should be available for retry on next frame
    assert!(state.pending_uploads.is_empty());
}

#[test]
fn pond_only_failure_uploads_terrain_without_ponds_key_not_in_failed_keys() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let workers = StubWorkers::new()
        .with_submit_ok(true)
        .with_scripted_result(pond_only_result(42, 0, 0, 1, None));

    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );

    // Drain results: pond-only failure should upload terrain without ponds
    for result in workers.drain_results() {
        let ctx = ResultContext {
            revision: 1,
            seed: 42,
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            required: HashSet::from([key]),
            cache_capacity: 64,
        };
        apply_result(&mut state, &mut cache, result, &ctx);
    }

    // Terrain should be uploaded without ponds
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
    // Key must NOT be in failed_keys
    assert!(!state.is_failed(&key));
    // has_ponds should be false
    assert_eq!(state.has_ponds.get(&key), Some(&false));
}

#[test]
fn evicted_cache_entry_on_pond_only_result_full_job_next_frame() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    // Don't insert into cache (evicted before result processed)

    let workers = StubWorkers::new()
        .with_submit_ok(true)
        .with_scripted_result(pond_only_result(42, 0, 0, 1, Some(pond_with_vertices())));

    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );

    // Drain results: cache miss for pond-only result
    for result in workers.drain_results() {
        let ctx = ResultContext {
            revision: 1,
            seed: 42,
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            required: HashSet::from([key]),
            cache_capacity: 64,
        };
        apply_result(&mut state, &mut cache, result, &ctx);
    }

    // Cache miss: nothing uploaded
    assert_eq!(state.pending_uploads.len(), 0);
    assert!(!state.is_pending(&key));
    // Next frame should submit a full job (key not in pending_keys, not in generating)
    assert!(!state.is_generating(&key));
}

#[test]
fn failed_full_job_not_retried_every_call_retried_after_clear_for_revision() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let workers = StubWorkers::new()
        .with_submit_ok(true)
        .with_scripted_result(failed_result(42, 0, 0, 1));

    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );

    // Drain failed result
    for result in workers.drain_results() {
        let ctx = ResultContext {
            revision: 1,
            seed: 42,
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
            required: HashSet::from([key]),
            cache_capacity: 64,
        };
        apply_result(&mut state, &mut cache, result, &ctx);
    }

    // Key should be in failed_keys
    assert!(state.is_failed(&key));

    // On next call with same revision, key should NOT be scheduled (failed_keys excluded)
    let _summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );
    // No new submission since key is failed
    assert_eq!(workers.submitted_jobs().len(), 1); // Only the first submission

    // After revision change (clear_for_revision), key should be retriable
    state.clear_for_revision();
    assert!(!state.is_failed(&key));
}

#[test]
fn cached_chunk_without_ponds_no_worker_job_uploaded_directly() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);
    // Mark has_ponds = false
    state.has_ponds.insert(key, false);

    let workers = StubWorkers::new().with_submit_ok(true);
    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(
        &mut state,
        &mut cache,
        loaded,
        &required,
        (0, 0),
        &workers,
        &settings(),
        1,
        &|key, dx, dz, rev, settings, pond_only| {
            crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: crate::terrain::generator::ChunkConfig::default(),
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: false,
                pond_only,
            }
        },
    );

    // No worker jobs submitted since has_ponds is false
    assert!(workers.submitted_jobs().is_empty());
    // Mesh uploaded directly
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
}

#[test]
fn has_ponds_true_only_for_non_empty_pond_meshes() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    // Pond with vertices -> has_ponds = true
    let result = pond_only_result(42, 0, 0, 1, Some(pond_with_vertices()));
    let ctx = ResultContext {
        revision: 1,
        seed: 42,
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        required: HashSet::from([key]),
        cache_capacity: 64,
    };
    apply_result(&mut state, &mut cache, result, &ctx);
    assert_eq!(state.has_ponds.get(&key), Some(&true));

    // Empty pond -> has_ponds = false
    let result2 = pond_only_result(42, 1, 0, 1, Some(pond_empty()));
    let key2 = make_key(1, 0);
    cache.insert(key2, std::sync::Arc::new(test_mesh()), 64);
    let ctx2 = ResultContext {
        revision: 1,
        seed: 42,
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        required: HashSet::from([key2]),
        cache_capacity: 64,
    };
    apply_result(&mut state, &mut cache, result2, &ctx2);
    assert_eq!(state.has_ponds.get(&key2), Some(&false));
}

fn test_mesh() -> crate::terrain::mesh::MeshData {
    crate::terrain::mesh::MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Vec::new(),
        min_height: 0.0,
        max_height: 0.0,
    }
}

#[test]
fn randomized_invariant_holds_after_mixed_events() {
    use crate::terrain::streaming::manager::jobs::ChunkWorkers;
    use std::collections::HashSet;

    let mut state = StreamState::new();    let mut cache = MeshCache::default();
    let mut workers = StubWorkers::new().with_submit_ok(true);
    let required: HashSet<ChunkKey> =
        (0..5).flat_map(|x| (0..5).map(move |z| make_key(x, z))).collect();
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let mut rng_seed: u64 = 12345;
    let mut next_rng = move || {
        rng_seed = rng_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng_seed >> 33) as u32
    };

    let mut revision: u64 = 1;
    let mut pending_job_count = 0;

    // Track which keys are loaded
    let mut loaded_keys: HashSet<ChunkKey> = HashSet::new();

    for _ in 0..200 {
        let event = next_rng() % 5;

        match event {
            0 => {
                // Submit event: pick a random key from required
                let keys: Vec<_> = required.iter().collect();
                let idx = (next_rng() as usize) % keys.len();
                let key = keys[idx];
                let dx = key.coord.x as i64;
                let dz = key.coord.z as i64;
                let job = crate::terrain::workers::GenerationJob {
                    seed: key.seed,
                    coord: crate::terrain::workers::ChunkCoord { x: key.coord.x, z: key.coord.z },
                    settings: TerrainSettings::default(),
                    chunk_config: crate::terrain::generator::ChunkConfig::default(),
                    revision,
                    priority: (dx * dx + dz * dz) as u64,
                    profile: false,
                    pond_only: next_rng() % 2 == 0,
                };
                if workers.try_submit(job) {
                    state.mark_submitted(*key);
                    pending_job_count += 1;
                }
            }
            1 => {
                // Result event: drain scripted results
                let mut received = workers.drain_results();
                for result in received.drain(..) {
                    let ctx = ResultContext {
                        revision,
                        seed: 42,
                        settings: 9,
                        chunk_size_bits: 32.0_f64.to_bits(),
                        chunk_resolution: 128,
                        required: required.clone(),
                        cache_capacity: 64,
                    };
                    apply_result(&mut state, &mut cache, result, &ctx);
                }
            }
            2 => {
                // Fail event: mark a random pending key as failed
                let keys: Vec<_> = state.pending_keys.iter().copied().collect();
                if let Some(key) = keys.get((next_rng() as usize) % keys.len().max(1)) {
                    state.mark_failed(*key);
                }
            }
            3 => {
                // Evict event: remove a random loaded key
                let keys: Vec<_> = loaded_keys.iter().copied().collect();
                if let Some(key) = keys.get((next_rng() as usize) % keys.len().max(1)) {
                    state.remove_key(&key);
                    loaded_keys.remove(key);
                }
            }
            4 => {
                // Revision change: clear state
                state.clear_for_revision();
                revision = revision.wrapping_add(1);
                pending_job_count = 0;
            }
            _ => {}
        }

        assert!(
            state.check_invariants(),
            "invariant violated after event {event}, revision {revision}"
        );
    }
}
