use godot::classes::{
    ArrayMesh, Material, StandardMaterial3D,
    base_material_3d::{Flags, Transparency},
    mesh::{ArrayType, PrimitiveType},
};
use godot::prelude::*;

use crate::{
    terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2,
    terrain::water::pond_placement::compute_pond_weight,
};

pub struct PondMeshData {
    pub vertices: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<i32>,
    pub water_level: f32,
}

pub fn build_pond_mesh_data(
    chunk_x: i32,
    chunk_z: i32,
    size: f32,
    resolution: usize,
    noise: &ValueNoise2,
    settings: &WaterSettings,
) -> PondMeshData {
    let side = resolution + 1;
    let half_size = size * 0.5;
    let spacing = size / resolution as f32;
    let origin_x = chunk_x as f32 * size - half_size;
    let origin_z = chunk_z as f32 * size - half_size;
    let water_level = settings.water_level as f32;

    if !settings.pond_enabled {
        return PondMeshData {
            vertices: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            water_level,
        };
    }

    let mut vertices = Vec::with_capacity(side * side);
    let mut colors = Vec::with_capacity(side * side);

    for row in 0..side {
        let local_z = row as f32 * spacing - half_size;
        let world_z = origin_z + row as f32 * spacing;
        for column in 0..side {
            let local_x = column as f32 * spacing - half_size;
            let world_x = origin_x + column as f32 * spacing;
            let weight = compute_pond_weight(world_x as f64, world_z as f64, noise, settings);
            vertices.push([local_x, water_level, local_z]);
            colors.push([0.2, 0.6, 1.0, weight as f32]);
        }
    }

    let mut indices = Vec::with_capacity(resolution * resolution * 6);
    for row in 0..resolution {
        for column in 0..resolution {
            let a = (row * side + column) as i32;
            let b = a + 1;
            let d = a + side as i32;
            let c = d + 1;
            if (row + column) & 1 == 0 {
                indices.extend_from_slice(&[a, c, d, a, b, c]);
            } else {
                indices.extend_from_slice(&[a, b, d, b, c, d]);
            }
        }
    }

    PondMeshData {
        vertices,
        colors,
        indices,
        water_level,
    }
}

pub fn pack_pond_mesh_arrays(data: &PondMeshData) -> Array<Variant> {
    let packed_vertices = PackedVector3Array::from(
        data.vertices
            .iter()
            .map(|vertex| Vector3::new(vertex[0], vertex[1], vertex[2]))
            .collect::<Vec<_>>(),
    );
    let packed_colors = PackedColorArray::from(
        data.colors
            .iter()
            .map(|color| Color::from_rgba(color[0], color[1], color[2], color[3]))
            .collect::<Vec<_>>(),
    );
    let packed_indices = PackedInt32Array::from(data.indices.clone());
    let mut arrays = Array::<Variant>::new();
    arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    arrays.set(
        ArrayType::VERTEX.ord() as usize,
        &packed_vertices.to_variant(),
    );
    arrays.set(ArrayType::COLOR.ord() as usize, &packed_colors.to_variant());
    arrays.set(
        ArrayType::INDEX.ord() as usize,
        &packed_indices.to_variant(),
    );
    arrays
}

pub fn create_pond_array_mesh(
    arrays: &Array<Variant>,
    material: Option<&Gd<Material>>,
) -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();
    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, arrays);
    if let Some(material) = material {
        mesh.surface_set_material(0, material);
    }
    mesh
}

pub fn create_water_material() -> Gd<StandardMaterial3D> {
    let mut material = StandardMaterial3D::new_gd();
    material.set_albedo(Color::from_rgba(0.2, 0.6, 1.0, 0.8));
    material.set_flag(Flags::ALBEDO_FROM_VERTEX_COLOR, true);
    material.set_transparency(Transparency::ALPHA);
    material.set_roughness(1.0);
    material
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{biomes::biome_settings::WaterSettings, noise::ValueNoise2};

    #[test]
    fn pond_mesh_has_vertices_and_indices() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 8, &noise, &settings);
        let side = 9;
        assert_eq!(mesh.vertices.len(), side * side);
        assert_eq!(mesh.colors.len(), side * side);
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.water_level, settings.water_level as f32);
    }

    #[test]
    fn pond_mesh_vertices_at_water_level() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 8, &noise, &settings);
        for vertex in &mesh.vertices {
            assert!((vertex[1] - mesh.water_level).abs() < 1e-6);
        }
    }

    #[test]
    fn pond_mesh_has_no_vertices_when_ponds_disabled() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_enabled = false;
        let mesh = build_pond_mesh_data(0, 0, 32.0, 8, &noise, &settings);
        assert!(mesh.vertices.is_empty());
        assert!(mesh.indices.is_empty());
    }
}
