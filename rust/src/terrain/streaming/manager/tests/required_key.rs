use crate::terrain::streaming::manager::required::{RequiredKey, RequiredKeyParams};

fn base_params() -> RequiredKeyParams {
    RequiredKeyParams {
        bounds: (-8, 8, -8, 8),
        max_stream_radius_chunks: 48,
        view_margin_chunks: 1,
        chunk_size_bits: 32.0_f64.to_bits() as u64,
        revision: 1,
        settings_signature: 9,
        terrain_min_height_bits: 0.06_f32.to_bits(),
        terrain_max_height_bits: 2.4_f32.to_bits(),
        lod_resolution: 32,
        max_required_chunks: 0,
    }
}

#[test]
fn required_key_from_bounds_equal_when_nothing_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let b = RequiredKey::from_bounds(base_params());
    assert_eq!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_bounds_change() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.bounds = (-16, 16, -16, 16);
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_radius_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.max_stream_radius_chunks = 24;
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_margin_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.view_margin_chunks = 2;
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_chunk_size_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.chunk_size_bits = 64.0_f64.to_bits() as u64;
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_revision_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.revision = 2;
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_signature_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.settings_signature = 42;
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_min_height_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.terrain_min_height_bits = (-1.0_f32).to_bits();
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}

#[test]
fn required_key_from_bounds_differs_when_max_height_changes() {
    let a = RequiredKey::from_bounds(base_params());
    let mut b = base_params();
    b.terrain_max_height_bits = 10.0_f32.to_bits();
    let b = RequiredKey::from_bounds(b);
    assert_ne!(a, b);
}
