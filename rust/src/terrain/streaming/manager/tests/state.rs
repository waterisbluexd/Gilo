use crate::terrain::generation::StageTimings;
use crate::terrain::mesh::MeshData;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::state::StreamState;
use std::collections::HashSet;
use std::sync::Arc;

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

fn make_mesh() -> Arc<MeshData> {
    Arc::new(MeshData {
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
    })
}

#[test]
fn stream_state_new_is_empty() {
    let state = StreamState::new();
    assert!(state.pending_uploads.is_empty());
    assert!(state.pending_keys.is_empty());
    assert!(state.generating.is_empty());
    assert!(state.failed_keys.is_empty());
    assert!(state.has_ponds.is_empty());
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_mark_submitted_adds_to_generating() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.mark_submitted(key);
    assert!(state.is_generating(&key));
    assert!(!state.is_pending(&key));
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_mark_result_received_removes_from_generating() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.mark_submitted(key);
    state.mark_result_received(&key);
    assert!(!state.is_generating(&key));
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_queue_upload_adds_to_pending_keys() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    assert!(state.is_pending(&key));
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_pop_upload_removes_from_pending_keys() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    assert!(state.is_pending(&key));
    let popped = state.pop_upload();
    assert!(popped.is_some());
    assert!(!state.is_pending(&key));
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_mark_failed_adds_to_failed_keys() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.mark_failed(key);
    assert!(state.is_failed(&key));
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_clear_for_revision_clears_all() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    state.mark_submitted(key);
    state.mark_failed(key);
    state.has_ponds.insert(key, true);
    state.clear_for_revision();
    assert!(state.pending_uploads.is_empty());
    assert!(state.pending_keys.is_empty());
    assert!(state.generating.is_empty());
    assert!(state.failed_keys.is_empty());
    assert!(state.has_ponds.is_empty());
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_prune_required_keeps_only_required() {
    let mut state = StreamState::new();
    let key1 = make_key(0, 0);
    let key2 = make_key(1, 0);
    state.queue_upload(key1, make_mesh(), None);
    state.queue_upload(key2, make_mesh(), None);
    let required = HashSet::from([key1]);
    state.prune_required(&required);
    assert!(state.is_pending(&key1));
    assert!(!state.is_pending(&key2));
    assert_eq!(state.pending_uploads.len(), 1);
    assert!(state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_remove_key_clears_all_sets() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    state.mark_submitted(key);
    state.mark_failed(key);
    state.has_ponds.insert(key, true);
    state.remove_key(&key);
    assert!(!state.is_pending(&key));
    assert!(!state.is_generating(&key));
    assert!(!state.is_failed(&key));
    // has_ponds is NOT cleared by remove_key (pruned on cache eviction / reset only)
    assert!(state.has_ponds.contains_key(&key));
    assert!(state.check_invariants(&HashSet::from([key]), &HashSet::new()));
}

#[test]
fn stream_state_check_invariants_detects_overlap() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    // Manually add to generating to create overlap
    state.generating.insert(key);
    assert!(!state.check_invariants(&HashSet::new(), &HashSet::new()));
}

#[test]
fn stream_state_check_invariants_detects_missing_upload() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.pending_keys.insert(key);
    // No matching upload entry
    assert!(!state.check_invariants(&HashSet::new(), &HashSet::new()));
}
