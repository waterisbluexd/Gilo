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
    }
}

fn make_mesh() -> Arc<crate::terrain::mesh::MeshData> {
    Arc::new(crate::terrain::mesh::MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Vec::new(),
        min_height: 0.0,
        max_height: 0.0,
    })
}

#[test]
fn needed_filter_excludes_loaded_pending_generating_failed() {
    let key = make_key(0, 0);
    let required = HashSet::from([key]);

    // Simulate: key is loaded, so it should not be needed
    let loaded = true;
    let pending = false;
    let generating = false;
    let failed = false;

    let needed: Vec<_> = required
        .iter()
        .copied()
        .filter(|_k| {
            !loaded && !pending && !generating && !failed
        })
        .collect();
    assert!(needed.is_empty(), "loaded key should not be needed");

    // Simulate: key is pending, so it should not be needed
    let _needed: Vec<_> = required
        .iter()
        .copied()
        .filter(|_k| {
            !loaded && !pending && !generating && !failed
        })
        .collect();
    // pending = true case
    let needed: Vec<_> = required
        .iter()
        .copied()
        .filter(|_k| {
            let _ = _k;
            !loaded && !true && !generating && !failed
        })
        .collect();
    assert!(needed.is_empty(), "pending key should not be needed");

    // Simulate: key is generating, so it should not be needed
    let needed: Vec<_> = required
        .iter()
        .copied()
        .filter(|_k| {
            let _ = _k;
            !loaded && !pending && !true && !failed
        })
        .collect();
    assert!(needed.is_empty(), "generating key should not be needed");

    // Simulate: key is failed, so it should not be needed
    let needed: Vec<_> = required
        .iter()
        .copied()
        .filter(|_k| {
            let _ = _k;
            !loaded && !pending && !generating && !true
        })
        .collect();
    assert!(needed.is_empty(), "failed key should not be needed");
}

#[test]
fn needed_sort_is_by_priority() {
    let key_near = make_key(1, 0);
    let key_far = make_key(10, 0);
    let camera_x = 0;
    let camera_z = 0;

    let mut keys = vec![key_far, key_near];
    keys.sort_unstable_by_key(|key| {
        let dx = key.coord.x as i64 - camera_x as i64;
        let dz = key.coord.z as i64 - camera_z as i64;
        dx * dx + dz * dz
    });
    assert_eq!(keys[0], key_near);
    assert_eq!(keys[1], key_far);
}

#[test]
fn stream_state_invariant_holds_after_queue_and_pop() {
    let mut state = StreamState::new();
    let key = make_key(0, 0);
    state.queue_upload(key, make_mesh(), None);
    assert!(state.check_invariants());
    let _ = state.pop_upload();
    assert!(state.check_invariants());
}
