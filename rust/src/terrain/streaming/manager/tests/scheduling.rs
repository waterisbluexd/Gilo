use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generation::StageTimings;
use crate::terrain::streaming::cache::{ChunkKey, MeshCache, TreeCache};
use crate::terrain::streaming::manager::jobs::ChunkWorkers;
use crate::terrain::streaming::manager::results_free::{ResultContext, apply_result};
use crate::terrain::streaming::manager::scheduling::{ScheduleContext, plan_and_submit};
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::manager::tests::support::{
    StubWorkers, failed_result, make_key, pond_empty, pond_only_result, pond_with_vertices,
};
use crate::terrain::streaming::manager::update::should_schedule;
use crate::terrain::workers::GenerationJob;
use std::collections::HashSet;
use std::sync::Arc;

fn settings() -> TerrainSettings {
    TerrainSettings::default()
}

fn make_job_factory() -> impl Fn(&ChunkKey, i64, i64, u64, &TerrainSettings, bool) -> GenerationJob
{
    &|key: &ChunkKey, dx: i64, dz: i64, rev: u64, settings: &TerrainSettings, pond_only: bool| {
        GenerationJob {
            seed: key.seed,
            coord: crate::terrain::workers::ChunkCoord {
                x: key.coord.x,
                z: key.coord.z,
            },
            settings: settings.clone(),
            chunk_config: crate::terrain::generator::ChunkConfig {
                size: 32.0,
                resolution: key.chunk_resolution,
                skirt_depth: 1.5,
            },
            revision: rev,
            priority: (dx * dx + dz * dz) as u64,
            profile: false,
            pond_only,
            cached_trees: None,
        }
    }
}

fn ctx<'a>(revision: u64, _key: ChunkKey, required: &'a HashSet<ChunkKey>) -> ResultContext<'a> {
    ResultContext {
        revision,
        seed: 42,
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        skirt_depth_bits: 0.0_f32.to_bits(),
        required,
        cache_capacity: 64,
    }
}

#[test]
fn queue_full_on_cache_hit_path_key_not_left_in_pending_keys() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let workers = StubWorkers::new().with_submit_ok(false);
    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });

    assert!(summary.queue_full);
    assert!(!state.is_pending(&key));
    assert!(!state.is_generating(&key));
    assert!(state.pending_uploads.is_empty());
}

#[test]
fn should_schedule_false_when_nothing_changed() {
    assert!(!should_schedule(false, false, false, false, false));
}

#[test]
fn should_schedule_true_after_required_change() {
    assert!(should_schedule(false, true, false, false, false));
}

#[test]
fn should_schedule_true_after_results_applied() {
    assert!(should_schedule(false, false, true, false, false));
}

#[test]
fn should_schedule_true_after_uploads_popped() {
    assert!(should_schedule(false, false, false, true, false));
}

#[test]
fn should_schedule_stays_true_while_queue_full() {
    assert!(should_schedule(false, false, false, false, true));
}

#[test]
fn should_schedule_true_when_dirty() {
    assert!(should_schedule(true, false, false, false, false));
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

    let _summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });

    for result in workers.drain_results() {
        apply_result(&mut state, &mut cache, result, &ctx(1, key, &required));
    }

    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
    assert!(!state.is_failed(&key));
    assert_eq!(state.has_ponds.get(&key), Some(&false));
}

#[test]
fn evicted_cache_entry_on_pond_only_result_full_job_next_frame() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);

    let workers = StubWorkers::new()
        .with_submit_ok(true)
        .with_scripted_result(pond_only_result(42, 0, 0, 1, Some(pond_with_vertices())));

    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });

    for result in workers.drain_results() {
        apply_result(&mut state, &mut cache, result, &ctx(1, key, &required));
    }

    assert_eq!(state.pending_uploads.len(), 0);
    assert!(!state.is_pending(&key));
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

    let _summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });

    for result in workers.drain_results() {
        apply_result(&mut state, &mut cache, result, &ctx(1, key, &required));
    }

    assert!(state.is_failed(&key));

    let _summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });
    assert_eq!(workers.submitted_jobs().len(), 1);

    state.clear_for_revision();
    assert!(!state.is_failed(&key));
}

#[test]
fn cached_chunk_without_ponds_no_worker_job_uploaded_directly() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);
    state.has_ponds.insert(key, false);

    let workers = StubWorkers::new().with_submit_ok(true);
    let required = HashSet::from([key]);
    let loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let _summary = plan_and_submit(ScheduleContext {
        state: &mut state,
        cache: &mut cache,
        tree_cache: &mut TreeCache::default(),
        tree_cache_capacity: 64,
        loaded,
        required: &required,
        camera_chunk: (0, 0),
        workers: &workers,
        settings: &settings(),
        revision: 1,
        job_factory: &make_job_factory(),
    });

    assert!(workers.submitted_jobs().is_empty());
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
}

#[test]
fn has_ponds_true_only_for_non_empty_pond_meshes() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = pond_only_result(42, 0, 0, 1, Some(pond_with_vertices()));
    apply_result(
        &mut state,
        &mut cache,
        result,
        &ctx(1, key, &HashSet::from([key])),
    );
    assert_eq!(state.has_ponds.get(&key), Some(&true));

    let result2 = pond_only_result(42, 1, 0, 1, Some(pond_empty()));
    let key2 = make_key(1, 0);
    cache.insert(key2, std::sync::Arc::new(test_mesh()), 64);
    apply_result(
        &mut state,
        &mut cache,
        result2,
        &ctx(1, key2, &HashSet::from([key2])),
    );
    assert_eq!(state.has_ponds.get(&key2), Some(&false));
}

#[test]
fn randomized_invariant_holds_after_mixed_events() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let workers = StubWorkers::new().with_submit_ok(true);
    let required: HashSet<ChunkKey> = (0..5)
        .flat_map(|x| (0..5).map(move |z| make_key(x, z)))
        .collect();
    let _loaded: &dyn Fn(&ChunkKey) -> bool = &|_| false;

    let mut rng_seed: u64 = 12345;
    let mut next_rng = move || {
        rng_seed = rng_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (rng_seed >> 33) as u32
    };

    let mut revision: u64 = 1;

    for _ in 0..200 {
        let event = next_rng() % 5;

        match event {
            0 => {
                let keys: Vec<_> = required.iter().collect();
                let idx = (next_rng() as usize) % keys.len();
                let key = keys[idx];
                let dx = key.coord.x as i64;
                let dz = key.coord.z as i64;
                let job = GenerationJob {
                    seed: key.seed,
                    coord: crate::terrain::workers::ChunkCoord {
                        x: key.coord.x,
                        z: key.coord.z,
                    },
                    settings: TerrainSettings::default(),
                    chunk_config: crate::terrain::generator::ChunkConfig::default(),
                    revision,
                    priority: (dx * dx + dz * dz) as u64,
                    profile: false,
                    pond_only: next_rng() % 2 == 0,
                    cached_trees: None,
                };
                if workers.try_submit(job) {
                    state.mark_submitted(*key);
                }
            }
            1 => {
                let mut received = workers.drain_results();
                for result in received.drain(..) {
                    let result_key = ChunkKey {
                        seed: result.seed,
                        coord: crate::terrain::streaming::cache::ChunkCoordKey {
                            x: result.coord.x,
                            z: result.coord.z,
                        },
                        settings: 9,
                        chunk_size_bits: 32.0_f64.to_bits(),
                        chunk_resolution: 128,
                        skirt_depth_bits: 0.0_f32.to_bits(),
                    };
                    apply_result(
                        &mut state,
                        &mut cache,
                        result,
                        &ctx(revision, result_key, &required),
                    );
                }
            }
            2 => {
                let keys: Vec<_> = state.pending_keys.iter().copied().collect();
                if let Some(key) = keys.get((next_rng() as usize) % keys.len().max(1)) {
                    state.mark_failed(*key);
                }
            }
            3 => {
                let keys: Vec<_> = state.has_ponds.keys().copied().collect();
                if let Some(key) = keys.get((next_rng() as usize) % keys.len().max(1)) {
                    state.remove_key(&key);
                }
            }
            4 => {
                state.clear_for_revision();
                revision = revision.wrapping_add(1);
            }
            _ => {}
        }

        assert!(
            state.check_invariants(&cache.keys().collect(), &HashSet::new()),
            "invariant violated after event {event}, revision {revision}"
        );
    }
}

fn test_mesh() -> crate::terrain::mesh::MeshData {
    crate::terrain::mesh::MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Arc::new(Vec::new()),
        min_height: 0.0,
        max_height: 0.0,
        trees: Vec::new(),
        tree_placement_micros: 0,
        tree_candidates: 0,
        tree_rejected_density_bound: 0,
        tree_rejected_patch_bound: 0,
        tree_rejected_full_density: 0,
        tree_rejected_probability: 0,
        tree_rejected_underwater: 0,
        tree_rejected_slope: 0,
        tree_accepted: 0,
        tree_patch_noise_evals: 0,
        tree_clearing_noise_evals: 0,
        mesh_packing_micros: 0,
        stage_timings: StageTimings::default(),
    }
}
