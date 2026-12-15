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

#[derive(Clone, Debug)]
pub struct PondMeshData {
    pub vertices: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<i32>,
    pub uvs: Vec<[f32; 2]>,
    #[allow(dead_code)]
    pub water_level: f32,
    #[allow(dead_code)]
    pub far_pond: bool,
}

const POND_SEGMENTS: usize = 8;

pub fn build_pond_mesh_data(
    chunk_x: i32,
    chunk_z: i32,
    size: f32,
    resolution: usize,
    pond_max_spacing: f32,
    noise: &ValueNoise2,
    settings: &WaterSettings,
    height_sampler: &dyn Fn(f64, f64) -> f32,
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
            uvs: Vec::new(),
            water_level,
            far_pond: false,
        };
    }

    let half_size = size * 0.5;
    let origin_x = chunk_x as f32 * size;
    let origin_z = chunk_z as f32 * size;

    let warp_strength = settings.pond_warp_strength;
    let warp_scale = settings.pond_warp_scale;
    let extent_margin = max_radius + warp_strength + 0.2;

    let min_cell_x =
        ((origin_x as f64 - half_size as f64 - extent_margin) / cell_size).floor() as i64 - 1;
    let max_cell_x =
        ((origin_x as f64 + half_size as f64 + extent_margin) / cell_size).floor() as i64 + 1;
    let min_cell_z =
        ((origin_z as f64 - half_size as f64 - extent_margin) / cell_size).floor() as i64 - 1;
    let max_cell_z =
        ((origin_z as f64 + half_size as f64 + extent_margin) / cell_size).floor() as i64 + 1;

    let spacing = size / resolution as f32;
    let is_far_pond = spacing > pond_max_spacing;

    let mut vertices = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut uvs = Vec::new();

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

            if center_world_x < origin_x as f64 - half_size as f64
                || center_world_x >= origin_x as f64 + half_size as f64
                || center_world_z < origin_z as f64 - half_size as f64
                || center_world_z >= origin_z as f64 + half_size as f64
            {
                continue;
            }

            let center_weight =
                compute_pond_weight(center_world_x, center_world_z, noise, settings);
            if center_weight <= 0.0 {
                continue;
            }

            let center_index = vertices.len() as i32;

                let y = if is_far_pond {
                    let ground_h = height_sampler(center_world_x, center_world_z);
                    let lift = 0.05 + 0.1 * spacing;
                    ground_h + lift
                } else {
                    water_level
                };

            vertices.push([
                center_world_x as f32 - origin_x,
                y,
                center_world_z as f32 - origin_z,
            ]);

            if is_far_pond {
                colors.push([0.2, 0.6, 1.0, 0.0]);
            } else {
                colors.push([0.2, 0.6, 1.0, center_weight as f32]);
            }
            uvs.push([0.0, radius as f32]);

            for seg in 0..POND_SEGMENTS {
                let angle = 2.0 * std::f64::consts::PI * seg as f64 / POND_SEGMENTS as f64;
                let dir_x = angle.cos();
                let dir_z = angle.sin();

                let sample_x = center_world_x + radius * dir_x;
                let sample_z = center_world_z + radius * dir_z;

                let warped_x = sample_x
                    + (noise.noise(sample_x * warp_scale + 11.0, sample_z * warp_scale + 5.0)
                        - 0.5)
                        * 2.0
                        * warp_strength;
                let warped_z = sample_z
                    + (noise.noise(sample_x * warp_scale + 31.0, sample_z * warp_scale + 47.0)
                        - 0.5)
                        * 2.0
                        * warp_strength;

                let weight = compute_pond_weight(sample_x, sample_z, noise, settings);

                let y_perim = if is_far_pond {
                    let ground_h_perim = height_sampler(warped_x, warped_z);
                    let lift = 0.05 + 0.1 * spacing;
                    ground_h_perim + lift
                } else {
                    water_level
                };

                vertices.push([
                    warped_x as f32 - origin_x,
                    y_perim,
                    warped_z as f32 - origin_z,
                ]);

                if is_far_pond {
                    colors.push([0.2, 0.6, 1.0, 0.0]);
                } else {
                    colors.push([0.2, 0.6, 1.0, weight as f32]);
                }
                uvs.push([1.0, radius as f32]);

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
        uvs,
        water_level,
        far_pond: is_far_pond,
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
    let packed_uvs = PackedVector2Array::from(
        data.uvs
            .iter()
            .map(|uv| Vector2::new(uv[0], uv[1]))
            .collect::<Vec<_>>(),
    );
    let mut arrays = Array::<Variant>::new();
    arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    arrays.set(
        ArrayType::VERTEX.ord() as usize,
        &packed_vertices.to_variant(),
    );
    arrays.set(ArrayType::COLOR.ord() as usize, &packed_colors.to_variant());
    arrays.set(
        ArrayType::TEX_UV.ord() as usize,
        &packed_uvs.to_variant(),
    );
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
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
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
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        for vertex in &mesh.vertices {
            assert!((vertex[1] - mesh.water_level).abs() < 1e-6);
        }
    }

    #[test]
    fn pond_mesh_has_no_geometry_when_ponds_disabled() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_enabled = false;
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        assert!(mesh.vertices.is_empty());
        assert!(mesh.indices.is_empty());
    }

    #[test]
    fn pond_mesh_has_no_geometry_in_empty_chunk() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 0.0;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(1000, 1000, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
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
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        if !mesh.vertices.is_empty() {
            let vertex_count = mesh.vertices.len();
            let index_count = mesh.indices.len();
            assert!(vertex_count < 1000, "too many vertices: {vertex_count}");
            assert!(index_count < 3000, "too many indices: {index_count}");
        }
    }

    #[test]
    fn pond_mesh_unique_ownership_per_chunk() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let cell_size = settings.pond_cell_size;

        let mut chunk00_centers = Vec::new();
        for cz in -5..=5i64 {
            for cx in -5..=5i64 {
                if salted_hash(cx, cz, 0) >= settings.pond_density {
                    continue;
                }
                let jx = salted_hash(cx, cz, 1) * 2.0 - 1.0;
                let jz = salted_hash(cx, cz, 2) * 2.0 - 1.0;
                let half_jitter = cell_size * 0.5 * settings.pond_center_jitter;
                let center_x = (cx as f64 + 0.5) * cell_size + jx * half_jitter;
                let center_z = (cz as f64 + 0.5) * cell_size + jz * half_jitter;
                if center_x >= -16.0 && center_x < 16.0 && center_z >= -16.0 && center_z < 16.0 {
                    chunk00_centers.push((center_x, center_z));
                }
            }
        }
        assert!(!chunk00_centers.is_empty(), "expected ponds in chunk (0,0)");

        let mesh_00 = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        assert!(!mesh_00.vertices.is_empty());

        let mesh_10 = build_pond_mesh_data(1, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        for (cx, cz) in &chunk00_centers {
            let local_x = cx - 32.0;
            let local_z = cz;
            let found = mesh_10.vertices.iter().any(|v| {
                (v[0] as f64 - local_x).abs() < 0.01 && (v[2] as f64 - local_z).abs() < 0.01
            });
            assert!(
                !found,
                "chunk (1,0) should not contain pond from chunk (0,0) at world ({cx}, {cz})"
            );
        }
    }

    #[test]
    fn pond_mesh_boundary_matches_carving_weight() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        settings.pond_warp_scale = 0.2;
        let settings = settings.sanitized();
        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);

        if !mesh.vertices.is_empty() {
            for (vertex, color) in mesh.vertices.iter().zip(mesh.colors.iter()) {
                assert!((vertex[1] - mesh.water_level).abs() < 1e-6);
                assert!(color[3] >= 0.0 && color[3] <= 1.0);
            }
            assert!(mesh.colors[0][3] > 0.0);
        }
    }

    #[test]
    fn pond_mesh_data_is_deterministic_for_background_workers() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let first = build_pond_mesh_data(3, -2, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);

        let second = build_pond_mesh_data(3, -2, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);

        assert_eq!(first.vertices, second.vertices);
        assert_eq!(first.colors, second.colors);
        assert_eq!(first.indices, second.indices);
        assert_eq!(first.uvs, second.uvs);
        assert_eq!(first.water_level, second.water_level);
    }

    #[test]
    fn pond_mesh_local_coordinates_are_chunk_centered() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let size = settings.pond_cell_size as f32 * 4.0;
        let half_size = size * 0.5;

        let mut center_world = None;
        for cz in -5..=5i64 {
            for cx in -5..=5i64 {
                if salted_hash(cx, cz, 0) >= settings.pond_density {
                    continue;
                }
                let jx = salted_hash(cx, cz, 1) * 2.0 - 1.0;
                let jz = salted_hash(cx, cz, 2) * 2.0 - 1.0;
                let center_x = (cx as f64 + 0.5) * settings.pond_cell_size + jx * 0.0;
                let center_z = (cz as f64 + 0.5) * settings.pond_cell_size + jz * 0.0;
                if center_x >= -half_size as f64
                    && center_x < half_size as f64
                    && center_z >= -half_size as f64
                    && center_z < half_size as f64
                {
                    center_world = Some((center_x, center_z));
                    break;
                }
            }
            if center_world.is_some() {
                break;
            }
        }
        let (world_x, world_z) = center_world.expect("expected pond near origin");

        let mesh = build_pond_mesh_data(0, 0, size, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        assert!(!mesh.vertices.is_empty());
        let found = mesh
            .vertices
            .iter()
            .any(|v| (v[0] as f64 - world_x).abs() < 0.01 && (v[2] as f64 - world_z).abs() < 0.01);
        assert!(
            found,
            "chunk (0,0) should have vertex at local ({world_x}, {world_z}) = world ({world_x}, {world_z})"
        );

        for v in &mesh.vertices {
            assert!(
                v[0] >= -half_size && v[0] <= half_size,
                "local x {} outside [-{}, {}]",
                v[0],
                half_size,
                half_size
            );
            assert!(
                v[2] >= -half_size && v[2] <= half_size,
                "local z {} outside [-{}, {}]",
                v[2],
                half_size,
                half_size
            );
        }
    }

    #[test]
    fn pond_mesh_negative_chunk_has_no_half_chunk_offset() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let size = settings.pond_cell_size as f32 * 4.0;
        let half_size = size * 0.5;
        let chunk_center_x: f64 = -1.0 * size as f64;
        let chunk_center_z: f64 = 0.0;

        let mesh = build_pond_mesh_data(-1, 0, size, 32, 4.0, &noise, &settings, &|_, _| 0.0);

        if mesh.vertices.is_empty() {
            return;
        }

        for v in &mesh.vertices {
            assert!(
                v[0] >= -half_size && v[0] <= half_size,
                "local x {} outside [-{}, {}]",
                v[0],
                half_size,
                half_size
            );
            assert!(
                v[2] >= -half_size && v[2] <= half_size,
                "local z {} outside [-{}, {}]",
                v[2],
                half_size,
                half_size
            );
        }

        let center = mesh.vertices[0];
        let reconstructed_world_x = chunk_center_x + center[0] as f64;
        let reconstructed_world_z = chunk_center_z + center[2] as f64;
        let min_x = chunk_center_x - half_size as f64;
        let max_x = chunk_center_x + half_size as f64;
        let min_z = chunk_center_z - half_size as f64;
        let max_z = chunk_center_z + half_size as f64;
        assert!(
            reconstructed_world_x >= min_x && reconstructed_world_x < max_x,
            "reconstructed center world x {} outside chunk (-1,0) span [{}, {})",
            reconstructed_world_x,
            min_x,
            max_x
        );
        assert!(
            reconstructed_world_z >= min_z && reconstructed_world_z < max_z,
            "reconstructed center world z {} outside chunk (-1,0) span [{}, {})",
            reconstructed_world_z,
            min_z,
            max_z
        );
    }

    #[test]
    fn pond_mesh_positive_chunk_has_no_half_chunk_offset() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let size = settings.pond_cell_size as f32 * 4.0;
        let half_size = size * 0.5;
        let chunk_center_x: f64 = 2.0 * size as f64;
        let chunk_center_z: f64 = -1.0 * size as f64;

        let mesh = build_pond_mesh_data(2, -1, size, 32, 4.0, &noise, &settings, &|_, _| 0.0);

        if mesh.vertices.is_empty() {
            return;
        }

        for v in &mesh.vertices {
            assert!(
                v[0] >= -half_size && v[0] <= half_size,
                "local x {} outside [-{}, {}]",
                v[0],
                half_size,
                half_size
            );
            assert!(
                v[2] >= -half_size && v[2] <= half_size,
                "local z {} outside [-{}, {}]",
                v[2],
                half_size,
                half_size
            );
        }

        let center = mesh.vertices[0];
        let reconstructed_world_x = chunk_center_x + center[0] as f64;
        let reconstructed_world_z = chunk_center_z + center[2] as f64;
        let min_x = chunk_center_x - half_size as f64;
        let max_x = chunk_center_x + half_size as f64;
        let min_z = chunk_center_z - half_size as f64;
        let max_z = chunk_center_z + half_size as f64;
        assert!(
            reconstructed_world_x >= min_x && reconstructed_world_x < max_x,
            "reconstructed center world x {} outside chunk (2,-1) span [{}, {})",
            reconstructed_world_x,
            min_x,
            max_x
        );
        assert!(
            reconstructed_world_z >= min_z && reconstructed_world_z < max_z,
            "reconstructed center world z {} outside chunk (2,-1) span [{}, {})",
            reconstructed_world_z,
            min_z,
            max_z
        );
    }

    #[test]
    fn far_pond_mesh_generated_at_coarse_resolution() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();

        // Coarse resolution: spacing = 32.0 / 8 = 4.0, which equals pond_max_spacing (4.0)
        // With spacing == pond_max_spacing, spacing > pond_max_spacing is false, so fine path
        let mesh = build_pond_mesh_data(0, 0, 32.0, 8, 4.0, &noise, &settings, &|_, _| 0.0);
        assert_eq!(mesh.far_pond, false);
        assert!(!mesh.vertices.is_empty());

        // Even coarser: spacing = 32.0 / 4 = 8.0 > 4.0
        let mesh = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 0.0);
        assert_eq!(mesh.far_pond, true);
        assert!(!mesh.vertices.is_empty(), "far pond should still generate geometry");
    }

    #[test]
    fn far_pond_vertices_have_zero_alpha() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();

        let mesh = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 0.0);
        assert_eq!(mesh.far_pond, true);

        for color in &mesh.colors {
            assert_eq!(color[3], 0.0, "far pond vertices should have alpha = 0");
        }
    }

    #[test]
    fn fine_pond_vertices_have_positive_alpha() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();

        let mesh = build_pond_mesh_data(0, 0, 32.0, 32, 4.0, &noise, &settings, &|_, _| 0.0);
        assert_eq!(mesh.far_pond, false);

        // Center vertex should have positive alpha
        assert!(mesh.colors[0][3] > 0.0);
    }

    #[test]
    fn far_pond_no_geometry_when_ponds_disabled() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_enabled = false;
        let mesh = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 0.0);
        assert!(mesh.vertices.is_empty());
        assert!(mesh.indices.is_empty());
        assert_eq!(mesh.far_pond, false);
    }

    #[test]
    fn far_pond_deterministic() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();

        let first = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 0.0);
        let second = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 0.0);

        assert_eq!(first.vertices, second.vertices);
        assert_eq!(first.colors, second.colors);
        assert_eq!(first.indices, second.indices);
        assert_eq!(first.uvs, second.uvs);
    }

    #[test]
    fn far_pond_y_equals_ground_plus_lift() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();

        let spacing = 32.0 / 4.0; // 8.0 > 4.0
        let lift = 0.05 + 0.1 * spacing;

        let mesh = build_pond_mesh_data(0, 0, 32.0, 4, 4.0, &noise, &settings, &|_, _| 10.0);

        assert_eq!(mesh.far_pond, true);
        assert!(!mesh.vertices.is_empty());

        // All vertices should be at ground + lift = 10.0 + 0.85 = 10.85
        for v in &mesh.vertices {
            assert!(
                (v[1] - (10.0 + lift)).abs() < 0.001,
                "far pond vertex y should be ground + lift = {}, got {}",
                10.0 + lift,
                v[1]
            );
        }
    }
}