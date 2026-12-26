use godot::classes::{
    ArrayMesh, Camera3D, Material, ShaderMaterial,
    mesh::{ArrayType, PrimitiveType},
};
use godot::prelude::*;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generator::ChunkConfig;
use crate::terrain::streaming::cache::{ChunkCoordKey, ChunkKey};
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::profiling::advance_generation_revision;

impl GiloChunkManager {
    pub(super) fn terrain_settings(&self) -> TerrainSettings {
        self.config
            .as_ref()
            .map(|config| config.bind().snapshot())
            .unwrap_or_default()
    }

    pub(super) fn sync_tree_variant_materials(&mut self) {
        let mut mats: Vec<Option<Gd<Material>>> = Vec::new();
        if let Some(config) = &self.config {
            if let Some(ts) = config.bind().tree_settings.clone() {
                for v in ts.bind().variants.iter_shared() {
                    let variant = v.bind();
                    let mut material = variant.material.clone();
                    if let Some(mat) = material.take() {
                        if mat.is_class("ShaderMaterial") {
                            let mut sm = mat.cast::<ShaderMaterial>();
                            sm.set_shader_parameter(
                                "shadow_color",
                                &variant.shadow_color.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "midtone_color",
                                &variant.midtone_color.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "highlight_color",
                                &variant.highlight_color.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "shadow_strength",
                                &variant.shadow_strength.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "highlight_strength",
                                &variant.highlight_strength.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "directional_shading_strength",
                                &variant.directional_shading_strength.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "color_variation_strength",
                                &variant.color_variation_strength.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "color_ramp_enabled",
                                &variant.color_ramp_enabled.to_variant(),
                            );
                            sm.set_shader_parameter(
                                "albedo_color",
                                &variant.albedo_color.to_variant(),
                            );
                            material = Some(sm.upcast());
                        } else {
                            material = Some(mat);
                        }
                    }
                    mats.push(material);
                }
            }
        }
        if mats.is_empty() {
            mats.push(self.oak_tree_material.clone());
            mats.push(self.pine_tree_material.clone());
            mats.push(self.third_tree_material.clone());
        }
        self.tree_variant_materials = mats;
    }

    pub(super) fn sync_tree_silhouette_meshes(&mut self) {
        let mut meshes: Vec<Option<Gd<ArrayMesh>>> = Vec::new();
        if let Some(config) = &self.config {
            if let Some(ts) = config.bind().tree_settings.clone() {
                for (i, v) in ts.bind().variants.iter_shared().enumerate() {
                    if v.bind().use_silhouette_mesh {
                        meshes.push(Some(Self::create_tree_silhouette_mesh(
                            v.bind().tree_type_index.max(i as u8),
                        )));
                    } else {
                        meshes.push(None);
                    }
                }
            }
        }
        if meshes.is_empty() {
            meshes.push(None);
            meshes.push(None);
            meshes.push(None);
        }
        self.tree_silhouette_meshes = meshes;
    }

    pub(super) fn create_tree_silhouette_mesh(tree_type: u8) -> Gd<ArrayMesh> {
        let (vertices, uvs): (Vec<[f32; 3]>, Vec<[f32; 2]>) = match tree_type {
            0 => {
                // Oak: rounded canopy silhouette
                let verts: Vec<[f32; 3]> = vec![
                    [-0.12, -0.50, 0.0],
                    [0.12, -0.50, 0.0],
                    [0.40, -0.20, 0.0],
                    [0.48, 0.10, 0.0],
                    [0.32, 0.45, 0.0],
                    [0.00, 0.60, 0.0],
                    [-0.32, 0.45, 0.0],
                    [-0.48, 0.10, 0.0],
                    [-0.40, -0.20, 0.0],
                ];
                let uvs: Vec<[f32; 2]> = verts.iter().map(|v| [v[0] + 0.5, 0.5 - v[1]]).collect();
                (verts, uvs)
            }
            1 => {
                // Pine: cone-shaped silhouette
                let verts: Vec<[f32; 3]> = vec![
                    [-0.20, -0.50, 0.0],
                    [0.20, -0.50, 0.0],
                    [0.45, -0.10, 0.0],
                    [0.52, 0.20, 0.0],
                    [0.30, 0.50, 0.0],
                    [0.00, 0.70, 0.0],
                    [-0.30, 0.50, 0.0],
                    [-0.52, 0.20, 0.0],
                    [-0.45, -0.10, 0.0],
                ];
                let uvs: Vec<[f32; 2]> = verts.iter().map(|v| [v[0] + 0.5, 0.5 - v[1]]).collect();
                (verts, uvs)
            }
            _ => {
                // Third: mixed canopy silhouette
                let verts: Vec<[f32; 3]> = vec![
                    [-0.10, -0.50, 0.0],
                    [0.10, -0.50, 0.0],
                    [0.38, -0.15, 0.0],
                    [0.50, 0.05, 0.0],
                    [0.28, 0.40, 0.0],
                    [0.00, 0.55, 0.0],
                    [-0.28, 0.40, 0.0],
                    [-0.50, 0.05, 0.0],
                    [-0.38, -0.15, 0.0],
                ];
                let uvs: Vec<[f32; 2]> = verts.iter().map(|v| [v[0] + 0.5, 0.5 - v[1]]).collect();
                (verts, uvs)
            }
        };
        let normals: Vec<[f32; 3]> = vec![[0.0, 0.0, 1.0]; vertices.len()];
        let mut indices: Vec<i32> = Vec::new();
        for i in 1..(vertices.len() - 1) {
            indices.push(0);
            indices.push(i as i32);
            indices.push((i + 1) as i32);
        }
        let mut arrays = Array::<Variant>::new();
        arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
        arrays.set(
            ArrayType::VERTEX.ord() as usize,
            &PackedVector3Array::from(
                vertices
                    .iter()
                    .map(|v| Vector3::new(v[0], v[1], v[2]))
                    .collect::<Vec<_>>(),
            )
            .to_variant(),
        );
        arrays.set(
            ArrayType::NORMAL.ord() as usize,
            &PackedVector3Array::from(
                normals
                    .iter()
                    .map(|n| Vector3::new(n[0], n[1], n[2]))
                    .collect::<Vec<_>>(),
            )
            .to_variant(),
        );
        arrays.set(
            ArrayType::TEX_UV.ord() as usize,
            &PackedVector2Array::from(
                uvs.iter()
                    .map(|uv| Vector2::new(uv[0], uv[1]))
                    .collect::<Vec<_>>(),
            )
            .to_variant(),
        );
        arrays.set(
            ArrayType::INDEX.ord() as usize,
            &PackedInt32Array::from(indices).to_variant(),
        );
        let mut mesh = ArrayMesh::new_gd();
        mesh.add_surface_from_arrays_ex(PrimitiveType::TRIANGLES, &arrays)
            .done();
        mesh
    }

    pub(super) fn chunk_config(&self) -> ChunkConfig {
        ChunkConfig {
            size: self.chunk_size,
            resolution: self.chunk_resolution.max(1) as usize,
            skirt_depth: self.lod_skirt_depth as f32,
        }
        .sanitized()
    }

    pub(super) fn current_signature(&self) -> u64 {
        self.terrain_settings().signature()
    }

    pub(super) fn key(&self, x: i32, z: i32, resolution: usize) -> ChunkKey {
        ChunkKey {
            seed: self.seed as u32,
            coord: ChunkCoordKey { x, z },
            settings: self.settings_signature,
            chunk_size_bits: self.active_chunk_config.size.to_bits(),
            chunk_resolution: resolution,
            skirt_depth_bits: self.active_chunk_config.skirt_depth.to_bits(),
        }
    }

    pub(super) fn camera(&self) -> Option<Gd<Camera3D>> {
        self.base()
            .get_node_or_null(&self.camera_path)?
            .try_cast::<Camera3D>()
            .ok()
    }

    /// Apply settings change: detect signature/seed/config drift, bump
    /// revision, clear all transient state, reset height bounds.
    pub(super) fn apply_settings_change(&mut self, same_chunk_size: bool) {
        self.settings_signature = self.current_signature();
        self.generation_revision = advance_generation_revision(self.generation_revision);
        self.active_seed = self.seed as u32;
        self.active_chunk_config = self.chunk_config();
        self.required.clear();
        self.state.clear_for_revision();
        self.bootstrap_key = None;
        self.fill_started = None;
        self.reset_height_bounds();
        self.last_required_key = None;
        self.schedule_dirty = true;

        if !same_chunk_size {
            let loaded_keys: Vec<_> = self.loaded.keys().copied().collect();
            for key in loaded_keys {
                self.remove_loaded_chunk(key);
            }
        }
        self.sync_tree_variant_materials();
        self.sync_tree_silhouette_meshes();
    }
}
