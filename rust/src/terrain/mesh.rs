use godot::classes::{
    ArrayMesh, Material, StandardMaterial3D,
    base_material_3d::Flags,
    mesh::{ArrayCustomFormat, ArrayFormat, ArrayType, PrimitiveType},
};
use godot::obj::{EngineBitfield, EngineEnum};
use godot::prelude::*;

use super::generator::TerrainData;

#[derive(Clone, Debug)]
pub struct MeshData {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub appearance: Vec<[f32; 4]>,
    pub uv2: Vec<[f32; 2]>,
    pub indices: Vec<i32>,
    pub min_height: f32,
    pub max_height: f32,
}

pub fn build_mesh_data(data: &TerrainData, skirt_depth: f32) -> MeshData {
    let resolution = data.resolution;
    let side = resolution + 1;
    let half_size = data.size * 0.5;
    let spacing = data.size / resolution as f32;
    let mut vertices = Vec::with_capacity(side * side);
    let mut normals = Vec::with_capacity(side * side);
    let mut colors = Vec::with_capacity(side * side);
    let mut appearance = Vec::with_capacity(side * side);
    let mut uv2 = Vec::with_capacity(side * side);
    let mut indices = Vec::with_capacity(resolution * resolution * 6);

    for row in 0..side {
        let z = row as f32 * spacing - half_size;
        for column in 0..side {
            let x = column as f32 * spacing - half_size;
            let index = row * side + column;
            let normal = data.normals[index];
            let weights = data.surface_data[index];

            vertices.push([x, data.heights[index], z]);
            normals.push(normal);
            colors.push([weights[0], weights[1], weights[2], weights[3]]);
            appearance.push(data.appearance[index]);
            uv2.push(data.surface_aux[index]);
        }
    }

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

    // Add skirt geometry along all four edges.
    if skirt_depth > 0.0 {
        let skirt_start = vertices.len() as i32;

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
        let bottom_skirt_start = skirt_start + side as i32;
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

        // Left edge (col = 0, excluding corners): outward is -X.
        let left_skirt_start = skirt_start + 2 * side as i32;
        for row in 1..resolution {
            let idx = row * side;
            vertices.push([
                vertices[idx][0] - skirt_depth,
                vertices[idx][1],
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }

        // Right edge (col = resolution, excluding corners): outward is +X.
        let right_skirt_start = skirt_start + 2 * side as i32 + (side - 2) as i32;
        for row in 1..resolution {
            let idx = row * side + resolution;
            vertices.push([
                vertices[idx][0] + skirt_depth,
                vertices[idx][1],
                vertices[idx][2],
            ]);
            normals.push(normals[idx]);
            colors.push(colors[idx]);
            appearance.push(appearance[idx]);
            uv2.push(uv2[idx]);
        }

        // Top edge quads (outward -Z): a -> a_skirt -> b_skirt, a -> b_skirt -> b
        for col in 0..resolution {
            let a = col as i32;
            let b = a + 1;
            let a_skirt = skirt_start + col as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, a_skirt, b_skirt, a, b_skirt, b]);
        }

        // Bottom edge quads (outward +Z): a -> b -> b_skirt, a -> b_skirt -> a_skirt
        for col in 0..resolution {
            let a = (resolution * side + col) as i32;
            let b = a + 1;
            let a_skirt = bottom_skirt_start + col as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, b, b_skirt, a, b_skirt, a_skirt]);
        }

        // Left edge quads (outward -X): a -> a_skirt -> b_skirt, a -> b_skirt -> b
        for row in 0..resolution {
            let a = (row * side) as i32;
            let b = ((row + 1) * side) as i32;
            let a_skirt = left_skirt_start + row as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, a_skirt, b_skirt, a, b_skirt, b]);
        }

        // Right edge quads (outward +X): a -> b -> b_skirt, a -> b_skirt -> a_skirt
        for row in 0..resolution {
            let a = (row * side + resolution) as i32;
            let b = ((row + 1) * side + resolution) as i32;
            let a_skirt = right_skirt_start + row as i32;
            let b_skirt = a_skirt + 1;
            indices.extend_from_slice(&[a, b, b_skirt, a, b_skirt, a_skirt]);
        }
    }

    MeshData {
        vertices,
        normals,
        colors,
        appearance,
        uv2,
        indices,
        min_height: data.min_height,
        max_height: data.max_height,
    }
}

pub fn pack_mesh_arrays(data: &MeshData) -> Array<Variant> {
    let packed_vertices = PackedVector3Array::from(
        data.vertices
            .iter()
            .map(|vertex| Vector3::new(vertex[0], vertex[1], vertex[2]))
            .collect::<Vec<_>>(),
    );
    let packed_normals = PackedVector3Array::from(
        data.normals
            .iter()
            .map(|normal| Vector3::new(normal[0], normal[1], normal[2]))
            .collect::<Vec<_>>(),
    );
    let packed_colors = PackedColorArray::from(
        data.colors
            .iter()
            .map(|color| Color::from_rgba(color[0], color[1], color[2], color[3]))
            .collect::<Vec<_>>(),
    );
    let packed_indices = PackedInt32Array::from(data.indices.clone());
    let packed_uv2 = PackedVector2Array::from(
        data.uv2
            .iter()
            .map(|value| Vector2::new(value[0], value[1]))
            .collect::<Vec<_>>(),
    );
    let mut appearance_values = Vec::with_capacity(data.appearance.len() * 4);
    for color in &data.appearance {
        appearance_values.extend_from_slice(color);
    }
    let packed_appearance = PackedFloat32Array::from(appearance_values);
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
            let terrain = generate_with_config(9, -2, 3, &TerrainSettings::default(), config);
            let mesh = build_mesh_data(&terrain, 0.0);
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
}
