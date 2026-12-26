use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use godot::classes::{
    ArrayMesh, Material, StandardMaterial3D,
    base_material_3d::Flags,
    mesh::{ArrayCustomFormat, ArrayFormat, ArrayType, PrimitiveType},
};
use godot::obj::{EngineBitfield, EngineEnum};
use godot::prelude::*;

use super::generator::{TerrainData, TreeInstance};

#[derive(Clone, Debug)]
pub struct MeshData {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub appearance: Vec<[f32; 4]>,
    pub uv2: Vec<[f32; 2]>,
    pub indices: Arc<Vec<i32>>,
    pub min_height: f32,
    pub max_height: f32,
    pub trees: Vec<TreeInstance>,
}

/// Cache for immutable index buffers keyed by (resolution, skirt_on).
/// Index buffers depend only on resolution and whether skirt geometry is
/// present, so identical chunks share a single Arc<Vec<i32>> instead of
/// duplicating the same index data per chunk.
static INDEX_CACHE: OnceLock<Mutex<HashMap<(usize, bool), Arc<Vec<i32>>>>> = OnceLock::new();

fn index_cache() -> &'static Mutex<HashMap<(usize, bool), Arc<Vec<i32>>>> {
    INDEX_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn build_indices(resolution: usize, side: usize, skirt_depth: f32) -> Arc<Vec<i32>> {
    let key = (resolution, skirt_depth > 0.0);
    if let Some(shared) = index_cache().lock().unwrap().get(&key).cloned() {
        return shared;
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

    if skirt_depth > 0.0 {
        let base_count = side * side;
        let skirt_start = base_count as i32;

        // Top edge quads (outward -Z).
        for col in 0..resolution {
            let a = col as i32;
            let b = a + 1;
            let a_skirt = skirt_start + col as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, a_skirt, b_skirt, a, b_skirt, b]);
        }

        // Bottom edge quads (outward +Z).
        let bottom_skirt_start = skirt_start + side as i32;
        for col in 0..resolution {
            let a = (resolution * side + col) as i32;
            let b = a + 1;
            let a_skirt = bottom_skirt_start + col as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, b_skirt, a_skirt, a, b, b_skirt]);
        }

        // Left edge quads (outward -X).
        let left_skirt_start = skirt_start + 2 * side as i32;
        for row in 0..resolution {
            let a = (row * side) as i32;
            let b = ((row + 1) * side) as i32;
            let a_skirt = left_skirt_start + row as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, b_skirt, a_skirt, a, b, b_skirt]);
        }

        // Right edge quads (outward +X).
        let right_skirt_start = skirt_start + 3 * side as i32;
        for row in 0..resolution {
            let a = (row * side + resolution) as i32;
            let b = ((row + 1) * side + resolution) as i32;
            let a_skirt = right_skirt_start + row as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, b_skirt, a_skirt, a, b_skirt, b]);
        }
    }

    let shared = Arc::new(indices);
    index_cache()
        .lock()
        .unwrap()
        .insert(key, shared.clone());
    shared
}

pub fn build_mesh_data(data: TerrainData, skirt_depth: f32) -> (MeshData, Vec<f32>) {
    let resolution = data.resolution;
    let size = data.size;
    let side = resolution + 1;
    let half_size = size * 0.5;
    let spacing = size / resolution as f32;

    // Move arrays out of TerrainData instead of cloning them into MeshData.
    let trees = data.trees;
    let mut normals = data.normals;
    let mut colors = data.surface_data;
    let mut appearance = data.appearance;
    let mut uv2 = data.surface_aux;
    let heights = data.heights;
    let min_height = data.min_height;
    let max_height = data.max_height;

    let mut vertices = Vec::with_capacity(side * side);

    for row in 0..side {
        let z = row as f32 * spacing - half_size;
        for column in 0..side {
            let x = column as f32 * spacing - half_size;
            let index = row * side + column;
            vertices.push([x, heights[index], z]);
        }
    }

    let indices = build_indices(resolution, side, skirt_depth);

    // Add skirt geometry along all four edges.
    if skirt_depth > 0.0 {
        // Top edge (row = 0): outward is -Z.
        for col in 0..side {
            let idx = col;
            vertices.push([
                vertices[idx][0],
                vertices[idx][1] - skirt_depth,
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }

        // Bottom edge (row = resolution): outward is +Z.
        for col in 0..side {
            let idx = resolution * side + col;
            vertices.push([
                vertices[idx][0],
                vertices[idx][1] - skirt_depth,
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }

        // Left edge (col = 0): outward is -X.
        for row in 0..side {
            let idx = row * side;
            vertices.push([
                vertices[idx][0],
                vertices[idx][1] - skirt_depth,
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }

        // Right edge (col = resolution): outward is +X.
        for row in 0..side {
            let idx = row * side + resolution;
            vertices.push([
                vertices[idx][0],
                vertices[idx][1] - skirt_depth,
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }
    }

    let mesh = MeshData {
        vertices,
        normals,
        colors,
        appearance,
        uv2,
        indices,
        min_height,
        max_height,
        trees,
    };

    (mesh, heights)
}

pub fn pack_mesh_arrays(data: &MeshData) -> Array<Variant> {
    // Build packed arrays directly into Godot's copy-on-write storage without
    // intermediate Vec allocations.
    let mut packed_vertices = PackedVector3Array::new();
    packed_vertices.resize(data.vertices.len());
    {
        let slice = packed_vertices.as_mut_slice();
        for (i, vertex) in data.vertices.iter().enumerate() {
            slice[i] = Vector3::new(vertex[0], vertex[1], vertex[2]);
        }
    }

    let mut packed_normals = PackedVector3Array::new();
    packed_normals.resize(data.normals.len());
    {
        let slice = packed_normals.as_mut_slice();
        for (i, normal) in data.normals.iter().enumerate() {
            slice[i] = Vector3::new(normal[0], normal[1], normal[2]);
        }
    }

    let mut packed_colors = PackedColorArray::new();
    packed_colors.resize(data.colors.len());
    {
        let slice = packed_colors.as_mut_slice();
        for (i, color) in data.colors.iter().enumerate() {
            slice[i] = Color::from_rgba(color[0], color[1], color[2], color[3]);
        }
    }

    let mut packed_indices = PackedInt32Array::new();
    packed_indices.resize(data.indices.len());
    {
        let slice = packed_indices.as_mut_slice();
        slice.copy_from_slice(&data.indices);
    }

    let mut packed_uv2 = PackedVector2Array::new();
    packed_uv2.resize(data.uv2.len());
    {
        let slice = packed_uv2.as_mut_slice();
        for (i, value) in data.uv2.iter().enumerate() {
            slice[i] = Vector2::new(value[0], value[1]);
        }
    }

    let mut packed_appearance = PackedFloat32Array::new();
    packed_appearance.resize(data.appearance.len() * 4);
    {
        let slice = packed_appearance.as_mut_slice();
        for (i, color) in data.appearance.iter().enumerate() {
            let base = i * 4;
            slice[base] = color[0];
            slice[base + 1] = color[1];
            slice[base + 2] = color[2];
            slice[base + 3] = color[3];
        }
    }

    let mut arrays = Array::<Variant>::new();
    arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    arrays.set(
        ArrayType::VERTEX.ord() as usize,
        &packed_vertices.to_variant(),
    );
    arrays.set(
        ArrayType::NORMAL.ord() as usize,
        &packed_normals.to_variant(),
    );
    arrays.set(ArrayType::COLOR.ord() as usize, &packed_colors.to_variant());
    arrays.set(ArrayType::TEX_UV2.ord() as usize, &packed_uv2.to_variant());
    arrays.set(
        ArrayType::CUSTOM0.ord() as usize,
        &packed_appearance.to_variant(),
    );
    arrays.set(
        ArrayType::INDEX.ord() as usize,
        &packed_indices.to_variant(),
    );

    arrays
}

pub fn create_array_mesh(
    arrays: &Array<Variant>,
    material: Option<&Gd<Material>>,
) -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();
    let custom_format = ArrayFormat::from_ord(
        (ArrayCustomFormat::RGBA_FLOAT.ord() as u64) << ArrayFormat::CUSTOM0_SHIFT.ord(),
    );
    mesh.add_surface_from_arrays_ex(PrimitiveType::TRIANGLES, arrays)
        .flags(custom_format)
        .done();
    if let Some(material) = material {
        mesh.surface_set_material(0, material);
    }
    mesh
}

pub fn create_fallback_material() -> Gd<StandardMaterial3D> {
    let mut material = StandardMaterial3D::new_gd();
    material.set_flag(Flags::ALBEDO_FROM_VERTEX_COLOR, true);
    material.set_roughness(1.0);
    material
}

#[cfg(test)]
mod tests {
    use super::build_mesh_data;
    use crate::terrain::generator::{ChunkConfig, TerrainSettings, generate_with_config};

    #[test]
    fn configured_resolution_has_expected_vertices_indices_and_extent() {
        for config in [
            ChunkConfig {
                size: 18.0,
                resolution: 6,
                skirt_depth: 0.0,
            },
            ChunkConfig {
                size: 41.0,
                resolution: 17,
                skirt_depth: 0.0,
            },
        ] {
            let terrain = generate_with_config(9, -2, 3, &TerrainSettings::default(), config, false);
            let (mesh, _) = build_mesh_data(terrain.clone(), 0.0);
            let side = config.resolution + 1;
            assert_eq!(mesh.vertices.len(), side * side);
            assert_eq!(
                mesh.indices.len(),
                config.resolution * config.resolution * 6
            );
            assert_eq!(mesh.vertices[0][0], -(config.size as f32) * 0.5);
            assert_eq!(mesh.vertices[0][2], -(config.size as f32) * 0.5);
            assert_eq!(mesh.vertices[side * side - 1][0], config.size as f32 * 0.5);
            assert_eq!(mesh.vertices[side * side - 1][2], config.size as f32 * 0.5);
            assert_eq!(
                terrain.triangle_count,
                config.resolution * config.resolution * 2
            );
        }
    }

    #[test]
    fn skirt_geometry_vertex_and_index_counts() {
        for resolution in [4, 8] {
            let side = resolution + 1;
            let config = ChunkConfig {
                size: 32.0,
                resolution,
                skirt_depth: 2.0,
            };
            let terrain = generate_with_config(9, 0, 0, &TerrainSettings::default(), config, false);
            let (mesh, _) = build_mesh_data(terrain, config.skirt_depth);

            // Vertex count: side*side grid + 4*side skirt vertices
            assert_eq!(
                mesh.vertices.len(),
                side * side + 4 * side,
                "vertex count for resolution {resolution}"
            );
            // Index count: resolution*resolution*6 grid + 4*resolution*6 skirt
            assert_eq!(
                mesh.indices.len(),
                resolution * resolution * 6 + 4 * resolution * 6,
                "index count for resolution {resolution}"
            );
            // All indices must be valid
            for &idx in mesh.indices.iter() {
                assert!(
                    (idx as usize) < mesh.vertices.len(),
                    "index {idx} out of bounds for resolution {resolution}"
                );
            }

            // Every skirt vertex equals its border vertex with y - depth and same x/z
            let skirt_start = side * side;
            for edge in 0..4usize {
                let edge_start = skirt_start + edge * side;
                for i in 0..side {
                    let skirt_idx = edge_start + i;
                    let border_idx = match edge {
                        0 => i,                     // top edge: row 0
                        1 => resolution * side + i, // bottom edge
                        2 => i * side,              // left edge
                        _ => i * side + resolution, // right edge
                    };
                    let border = mesh.vertices[border_idx];
                    let skirt = mesh.vertices[skirt_idx];
                    assert!(
                        (skirt[0] - border[0]).abs() < f32::EPSILON,
                        "skirt x mismatch at edge {edge} i {i} for resolution {resolution}"
                    );
                    assert!(
                        (skirt[2] - border[2]).abs() < f32::EPSILON,
                        "skirt z mismatch at edge {edge} i {i} for resolution {resolution}"
                    );
                    assert!(
                        (skirt[1] - (border[1] - config.skirt_depth)).abs() < f32::EPSILON,
                        "skirt y mismatch at edge {edge} i {i} for resolution {resolution}"
                    );
                }
            }
        }
    }

    #[test]
    fn skirt_triangle_normals_point_outward() {
        let resolution = 8;
        let side = resolution + 1;
        let config = ChunkConfig {
            size: 32.0,
            resolution,
            skirt_depth: 2.0,
        };
        let terrain = generate_with_config(9, 0, 0, &TerrainSettings::default(), config, false);
        let (mesh, _) = build_mesh_data(terrain, config.skirt_depth);

        let skirt_start = side * side;

        // Helper to compute triangle right-hand cross normal
        let tri_normal = |v0: &[f32; 3], v1: &[f32; 3], v2: &[f32; 3]| -> [f32; 3] {
            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
            [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ]
        };
        // Derive convention from the grid: the first main-grid triangle's right-hand
        // cross normal should point -Y (visible side = -cross = +Y, facing upward).
        let a = mesh.vertices[0];
        let b = mesh.vertices[1];
        let d = mesh.vertices[side];
        let n_grid = tri_normal(&a, &b, &d);
        assert!(
            n_grid[1] < 0.0,
            "grid triangle normal Y should be negative (visible side = -cross), got {}",
            n_grid[1]
        );

        // For skirt triangles, the right-hand cross normal must point INWARD
        // (opposite of the outward direction), so that the visible side faces outward.
        // dot(-cross, outward) > 0  <=>  dot(cross, outward) < 0

        // Top edge: outward = -Z, so cross normal Z should be > 0 (pointing +Z = inward)
        for col in 0..resolution {
            let a = col as usize;
            let b = a + 1;
            let a_skirt = skirt_start + col;
            let b_skirt = a_skirt + 1;
            // Triangle 1: a -> a_skirt -> b_skirt
            let n1 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[a_skirt],
                &mesh.vertices[b_skirt],
            );
            assert!(
                n1[2] > 0.0,
                "top edge tri1 normal Z should be positive (inward), got {}",
                n1[2]
            );
            // Triangle 2: a -> b_skirt -> b
            let n2 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b_skirt],
                &mesh.vertices[b],
            );
            assert!(
                n2[2] > 0.0,
                "top edge tri2 normal Z should be positive (inward), got {}",
                n2[2]
            );
        }

        // Bottom edge: outward = +Z, so cross normal Z should be < 0 (pointing -Z = inward)
        for col in 0..resolution {
            let a = (resolution * side + col) as usize;
            let b = a + 1;
            let a_skirt = skirt_start + side + col;
            let b_skirt = a_skirt + 1;
            // Triangle 1: a -> b_skirt -> a_skirt
            let n1 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b_skirt],
                &mesh.vertices[a_skirt],
            );
            assert!(
                n1[2] < 0.0,
                "bottom edge tri1 normal Z should be negative (inward), got {}",
                n1[2]
            );
            // Triangle 2: a -> b -> b_skirt
            let n2 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b],
                &mesh.vertices[b_skirt],
            );
            assert!(
                n2[2] < 0.0,
                "bottom edge tri2 normal Z should be negative (inward), got {}",
                n2[2]
            );
        }

        // Left edge: outward = -X, so cross normal X should be > 0 (pointing +X = inward)
        for row in 0..resolution {
            let a = (row * side) as usize;
            let b = ((row + 1) * side) as usize;
            let a_skirt = skirt_start + 2 * side + row;
            let b_skirt = a_skirt + 1;
            // Triangle 1: a -> b_skirt -> a_skirt
            let n1 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b_skirt],
                &mesh.vertices[a_skirt],
            );
            assert!(
                n1[0] > 0.0,
                "left edge tri1 normal X should be positive (inward), got {}",
                n1[0]
            );
            // Triangle 2: a -> b -> b_skirt
            let n2 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b],
                &mesh.vertices[b_skirt],
            );
            assert!(
                n2[0] > 0.0,
                "left edge tri2 normal X should be positive (inward), got {}",
                n2[0]
            );
        }

        // Right edge: outward = +X, so cross normal X should be < 0 (pointing -X = inward)
        for row in 0..resolution {
            let a = (row * side + resolution) as usize;
            let b = ((row + 1) * side + resolution) as usize;
            let a_skirt = skirt_start + 3 * side + row;
            let b_skirt = a_skirt + 1;
            // Triangle 1: a -> a_skirt -> b_skirt
            let n1 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[a_skirt],
                &mesh.vertices[b_skirt],
            );
            assert!(
                n1[0] < 0.0,
                "right edge tri1 normal X should be negative (inward), got {}",
                n1[0]
            );
            // Triangle 2: a -> b_skirt -> b
            let n2 = tri_normal(
                &mesh.vertices[a],
                &mesh.vertices[b_skirt],
                &mesh.vertices[b],
            );
            assert!(
                n2[0] < 0.0,
                "right edge tri2 normal X should be negative (inward), got {}",
                n2[0]
            );
        }
    }

    #[test]
    fn skirt_triangles_non_degenerate() {
        let resolution = 8;
        let side = resolution + 1;
        let config = ChunkConfig {
            size: 32.0,
            resolution,
            skirt_depth: 2.0,
        };
        let terrain = generate_with_config(9, 0, 0, &TerrainSettings::default(), config, false);
        let (mesh, _) = build_mesh_data(terrain, config.skirt_depth);

        let skirt_start = side * side;

        // Verify every skirt triangle has non-zero area
        for edge in 0..4usize {
            for i in 0..resolution {
                let tri = match edge {
                    0 => [skirt_start + i, skirt_start + i + 1, i],
                    1 => [
                        resolution * side + i,
                        skirt_start + side + i,
                        skirt_start + side + i + 1,
                    ],
                    2 => [
                        i * side,
                        skirt_start + 2 * side + i,
                        skirt_start + 2 * side + i + 1,
                    ],
                    _ => [
                        i * side + resolution,
                        skirt_start + 3 * side + i,
                        skirt_start + 3 * side + i + 1,
                    ],
                };
                let v0 = mesh.vertices[tri[0]];
                let v1 = mesh.vertices[tri[1]];
                let v2 = mesh.vertices[tri[2]];
                let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
                let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
                let cross_x = e1[1] * e2[2] - e1[2] * e2[1];
                let cross_y = e1[2] * e2[0] - e1[0] * e2[2];
                let cross_z = e1[0] * e2[1] - e1[1] * e2[0];
                let area_sq = cross_x * cross_x + cross_y * cross_y + cross_z * cross_z;
                assert!(
                    area_sq > f32::EPSILON * f32::EPSILON,
                    "skirt triangle at edge {} i {} is degenerate",
                    edge,
                    i
                );
            }
        }
    }

    #[test]
    fn adjacent_chunks_share_border_positions() {
        let resolution = 8;
        let config_a = ChunkConfig {
            size: 32.0,
            resolution,
            skirt_depth: 2.0,
        };
        let config_b = ChunkConfig {
            size: 32.0,
            resolution,
            skirt_depth: 2.0,
        };
        // Chunk A at (0, 0), Chunk B at (1, 0) - adjacent in X
        let terrain_a = generate_with_config(9, 0, 0, &TerrainSettings::default(), config_a, false);
        let terrain_b = generate_with_config(9, 1, 0, &TerrainSettings::default(), config_b, false);
        let (mesh_a, _) = build_mesh_data(terrain_a, config_a.skirt_depth);
        let (mesh_b, _) = build_mesh_data(terrain_b, config_b.skirt_depth);

        let side = resolution + 1;
        // Chunk A's right edge (col = resolution) should match Chunk B's left edge (col = 0)
        // World x = chunk_x * size + local_x; chunk A at x=0, chunk B at x=1
        for row in 0..side {
            let idx_a = row * side + resolution; // right edge of chunk A
            let idx_b = row * side; // left edge of chunk B
            let world_x_a = 0.0 * 32.0 + mesh_a.vertices[idx_a][0];
            let world_x_b = 1.0 * 32.0 + mesh_b.vertices[idx_b][0];
            assert!(
                (world_x_a - world_x_b).abs() < f32::EPSILON,
                "adjacent chunks world x mismatch at row {row}: {} vs {}",
                world_x_a,
                world_x_b
            );
            assert!(
                (mesh_a.vertices[idx_a][2] - mesh_b.vertices[idx_b][2]).abs() < f32::EPSILON,
                "adjacent chunks z mismatch at row {row}"
            );
        }
    }
}
