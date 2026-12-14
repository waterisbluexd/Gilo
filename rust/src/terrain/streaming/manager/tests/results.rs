use crate::terrain::streaming::cache::{ChunkKey, MeshCache};
use crate::terrain::streaming::manager::results_free::{ApplyOutcome, ResultContext, apply_result};
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::manager::tests::support::{
    failed_result, full_result, make_key, pond_only_result, pond_with_vertices,
};
use std::collections::HashSet;

fn ctx<'a>(revision: u64, _key: ChunkKey, required: &'a HashSet<ChunkKey>) -> ResultContext<'a> {
    ResultContext {
        revision,
        seed: 42,
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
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
