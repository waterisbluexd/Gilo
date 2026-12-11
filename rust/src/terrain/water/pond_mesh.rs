use godot::classes::{
    ArrayMesh, Material, StandardMaterial3D,
    base_material_3d::{Flags, Transparency},
    mesh::{ArrayType, PrimitiveType},
};
use godot::prelude::*;

use crate::{
    terrain::biomes::biome_settings::WaterSettings,
    terrain::noise::ValueNoise2,
    terrain::water::pond_placement::{compute_pond_weight, salted_hash},
};

pub struct PondMeshData {
    pub vertices: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<i32>,
    pub water_level: f32,
}

const POND_SEGMENTS: usize = 8;

pub fn build_pond_mesh_data(
    chunk_x: i32,
    chunk_z: i32,
    size: f32,
    _resolution: usize,
    noise: &ValueNoise2,
    settings: &WaterSettings,
) -> PondMeshData {
    let water_level = settings.water_level as f32;
    let cell_size = settings.pond_cell_size;
    let max_radius = cell_size * settings.pond_radius;
    let max_half_jitter = (cell_size * 1.5 - max_radius).max(0.0);
    let half_jitter = (cell_size * 0.5 * settings.pond_center_jitter).min(max_half_jitter);

    if !settings.pond_enabled || max_radius <= 0.0 || settings.pond_density <= 0.0 {
        return PondMeshData {
            vertices: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            water_level,
        };
    }

    let half_size = size * 0.5;
    let origin_x = chunk_x as f32 * size - half_size;
    let origin_z = chunk_z as f32 * size - half_size;

    let warp_strength = settings.pond_warp_strength;
    let extent_margin = max_radius + warp_strength + 0.2;

    let min_cell_x = ((origin_x as f64 - extent_margin) / cell_size).floor() as i64 - 1;
    let max_cell_x =
        ((origin_x as f64 + size as f64 + extent_margin) / cell_size).floor() as i64 + 1;
    let min_cell_z = ((origin_z as f64 - extent_margin) / cell_size).floor() as i64 - 1;
    let max_cell_z =
        ((origin_z as f64 + size as f64 + extent_margin) / cell_size).floor() as i64 + 1;

    let mut vertices = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();

    for cz in min_cell_z..=max_cell_z {
        for cx in min_cell_x..=max_cell_x {
            if salted_hash(cx, cz, 0) >= settings.pond_density {
                continue;
            }

            let jx = salted_hash(cx, cz, 1) * 2.0 - 1.0;
            let jz = salted_hash(cx, cz, 2) * 2.0 - 1.0;
            let radius = max_radius * (0.6 + 0.4 * salted_hash(cx, cz, 3));
            let center_world_x = (cx as f64 + 0.5) * cell_size + jx * half_jitter;
            let center_world_z = (cz as f64 + 0.5) * cell_size + jz * half_jitter;

            if center_world_x < origin_x as f64 - extent_margin
                || center_world_x > origin_x as f64 + size as f64 + extent_margin
                || center_world_z < origin_z as f64 - extent_margin
                || center_world_z > origin_z as f64 + size as f64 + extent_margin
            {
                continue;
            }

            let center_weight =
                compute_pond_weight(center_world_x, center_world_z, noise, settings);
            if center_weight <= 0.0 {
                continue;
            }

            let center_index = vertices.len() as i32;
            vertices.push([
                center_world_x as f32 - origin_x,
                water_level,
                center_world_z as f32 - origin_z,
            ]);
            colors.push([0.2, 0.6, 1.0, center_weight as f32]);

            for seg in 0..POND_SEGMENTS {
                let angle = 2.0 * std::f64::consts::PI * seg as f64 / POND_SEGMENTS as f64;
                let px = center_world_x + radius * angle.cos();
                let pz = center_world_z + radius * angle.sin();
                vertices.push([px as f32 - origin_x, water_level, pz as f32 - origin_z]);
                colors.push([0.2, 0.6, 1.0, 0.0]);
            }

            for seg in 0..POND_SEGMENTS {
                let next = (seg + 1) % POND_SEGMENTS;
                indices.extend_from_slice(&[
                    center_index,
                    center_index + 1 + seg as i32,
                    center_index + 1 + next as i32,
                ]);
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
    fn pond_mesh_has_vertices_and_indices_when_ponds_present() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, &noise, &settings);
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.water_level, settings.water_level as f32);
    }

    #[test]
    fn pond_mesh_vertices_at_water_level() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, &noise, &settings);
        for vertex in &mesh.vertices {
            assert!((vertex[1] - mesh.water_level).abs() < 1e-6);
        }
    }

    #[test]
    fn pond_mesh_has_no_geometry_when_ponds_disabled() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_enabled = false;
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, &noise, &settings);
        assert!(mesh.vertices.is_empty());
        assert!(mesh.indices.is_empty());
    }

    #[test]
    fn pond_mesh_has_no_geometry_in_empty_chunk() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 0.0;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(1000, 1000, 32.0, 32, &noise, &settings);
        assert!(mesh.vertices.is_empty());
        assert!(mesh.indices.is_empty());
    }

    #[test]
    fn pond_mesh_uses_low_polygon_count() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, &noise, &settings);
        if !mesh.vertices.is_empty() {
            let vertex_count = mesh.vertices.len();
            let index_count = mesh.indices.len();
            assert!(vertex_count < 1000, "too many vertices: {vertex_count}");
            assert!(index_count < 3000, "too many indices: {index_count}");
        }
    }
}
