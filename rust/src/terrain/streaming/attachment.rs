use godot::{classes::MeshInstance3D, prelude::*};

use super::cache::ChunkKey;

pub(super) fn create_mesh_instance(
    key: ChunkKey,
    mesh: &Gd<godot::classes::Mesh>,
    material: Option<&Gd<godot::classes::Material>>,
    chunk_size: f32,
    profile: bool,
) -> (Gd<MeshInstance3D>, u128) {
    let started = profile.then(std::time::Instant::now);
    let mut instance = MeshInstance3D::new_alloc();
    instance.set_name(format!("Chunk_{}_{}", key.coord.x, key.coord.z).as_str());
    instance.set_mesh(mesh);
    if let Some(material) = material {
        instance.set_material_override(material);
    }
    instance.set_position(Vector3::new(
        key.coord.x as f32 * chunk_size,
        0.0,
        key.coord.z as f32 * chunk_size,
    ));
    let elapsed = started
        .map(|started| started.elapsed().as_micros())
        .unwrap_or_default();
    (instance, elapsed)
}
