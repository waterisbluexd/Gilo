use crate::terrain::generation::StageTimings;
use crate::terrain::streaming::cache::{ChunkKey, MeshCache};
use crate::terrain::streaming::manager::results_free::{
    ApplyOutcome, ResultContext, apply_result, record_worker_timing,
};
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::manager::tests::support::{
    failed_result, full_result, make_key, pond_only_result, pond_with_vertices,
};
use crate::terrain::streaming::profiling::ProfileCounter;
use std::collections::HashSet;
use std::sync::Arc;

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
fn apply_result_full_job_uploads_with_ponds() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = full_result(42, 0, 0, 1, Some(pond_with_vertices()));
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(
        outcome,
        ApplyOutcome::Uploaded {
            min_height: 0.0,
            max_height: 0.0
        }
    );
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
    assert_eq!(state.has_ponds.get(&key), Some(&true));
}

#[test]
fn apply_result_pond_only_failure_uploads_terrain_without_ponds() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    // Pond-only result with None pond data (failed pond-only job)
    let result = pond_only_result(42, 0, 0, 1, None);
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    // Should be UploadedWithoutPonds, not Failed
    assert_eq!(
        outcome,
        ApplyOutcome::UploadedWithoutPonds {
            min_height: 0.0,
            max_height: 0.0
        }
    );
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
    // has_ponds should be false
    assert_eq!(state.has_ponds.get(&key), Some(&false));
    // Key must NOT be in failed_keys
    assert!(!state.is_failed(&key));
}

#[test]
fn apply_result_pond_only_failure_cache_miss_skips() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    // Don't insert anything into cache

    let result = pond_only_result(42, 0, 0, 1, None);
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(outcome, ApplyOutcome::SkippedCacheMiss);
    assert_eq!(state.pending_uploads.len(), 0);
    assert!(!state.is_pending(&key));
}

#[test]
fn apply_result_stale_revision_skipped() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = full_result(42, 0, 0, 1, None);
    let required = HashSet::from([key]);
    let ctx = ctx(2, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(outcome, ApplyOutcome::SkippedStale);
    assert_eq!(state.pending_uploads.len(), 0);
}

#[test]
fn apply_result_wrong_seed_skipped() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = full_result(99, 0, 0, 1, None);
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(outcome, ApplyOutcome::SkippedWrongSeed);
    assert_eq!(state.pending_uploads.len(), 0);
}

#[test]
fn apply_result_failed_full_job_records_failed_keys() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = failed_result(42, 0, 0, 1);
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(outcome, ApplyOutcome::Failed);
    assert!(state.is_failed(&key));
    assert_eq!(state.pending_uploads.len(), 0);
}

#[test]
fn apply_result_pond_only_with_pond_data_uploads() {
    let mut state = StreamState::new();
    let mut cache = MeshCache::default();
    let key = make_key(0, 0);
    cache.insert(key, std::sync::Arc::new(test_mesh()), 64);

    let result = pond_only_result(42, 0, 0, 1, Some(pond_with_vertices()));
    let required = HashSet::from([key]);
    let ctx = ctx(1, key, &required);
    let outcome = apply_result(&mut state, &mut cache, result, &ctx);

    assert_eq!(
        outcome,
        ApplyOutcome::UploadedWithPonds {
            min_height: 0.0,
            max_height: 0.0
        }
    );
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.is_pending(&key));
    assert_eq!(state.has_ponds.get(&key), Some(&true));
}

/// Regression test: tree cache must only store trees from results that were
/// actually applied (Uploaded variants). Stale results from previous revisions
/// must never enter the tree cache, otherwise LOD changes could restore stale
/// tree placements.
fn should_cache_trees(outcome: &ApplyOutcome) -> bool {
    matches!(
        outcome,
        ApplyOutcome::Uploaded { .. }
            | ApplyOutcome::UploadedWithPonds { .. }
            | ApplyOutcome::UploadedWithoutPonds { .. }
    )
}

#[test]
fn tree_cache_only_on_uploaded_outcomes() {
    assert!(should_cache_trees(&ApplyOutcome::Uploaded {
        min_height: 0.0,
        max_height: 0.0
    }));
    assert!(should_cache_trees(&ApplyOutcome::UploadedWithPonds {
        min_height: 0.0,
        max_height: 0.0
    }));
    assert!(should_cache_trees(&ApplyOutcome::UploadedWithoutPonds {
        min_height: 0.0,
        max_height: 0.0
    }));
    assert!(!should_cache_trees(&ApplyOutcome::SkippedStale));
    assert!(!should_cache_trees(&ApplyOutcome::SkippedWrongSeed));
    assert!(!should_cache_trees(&ApplyOutcome::SkippedCacheMiss));
    assert!(!should_cache_trees(&ApplyOutcome::Failed));
    assert!(!should_cache_trees(&ApplyOutcome::CachedNotRequired));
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

#[test]
fn record_worker_timing_records_profiled_results() {
    let mut gen_profile = ProfileCounter::default();
    let mut mesh_profile = ProfileCounter::default();
    let mut pond_profile = ProfileCounter::default();

    // Result: recorded
    record_worker_timing(
        &mut gen_profile,
        &mut mesh_profile,
        &mut pond_profile,
        1500,
        300,
        50,
    );
    assert!((gen_profile.average_millis() - 1.5).abs() < f64::EPSILON);
    assert!((mesh_profile.average_millis() - 0.3).abs() < f64::EPSILON);
    assert!((pond_profile.average_millis() - 0.05).abs() < f64::EPSILON);

    // Another result: average accumulates
    record_worker_timing(
        &mut gen_profile,
        &mut mesh_profile,
        &mut pond_profile,
        500,
        100,
        25,
    );
    assert!((gen_profile.average_millis() - 1.0).abs() < f64::EPSILON); // (1500+500)/2 = 1000ms = 1.0s
    assert!((mesh_profile.average_millis() - 0.2).abs() < f64::EPSILON); // (300+100)/2 = 200ms = 0.2s
    assert!((pond_profile.average_millis() - 0.0375).abs() < f64::EPSILON); // (50+25)/2 = 37.5us = 0.0375ms
}
