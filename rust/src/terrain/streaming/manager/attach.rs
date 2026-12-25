use std::time::Instant;

use godot::classes::multi_mesh::TransformFormat;
use godot::classes::{
    Material, Mesh, MultiMesh, MultiMeshInstance3D, QuadMesh, StandardMaterial3D,
    base_material_3d::{BillboardMode, Transparency},
};
use godot::prelude::*;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generator::{ChunkConfig, TreeInstance};
use crate::terrain::mesh::{self, MeshData};
use crate::terrain::noise::ValueNoise2;
use crate::terrain::streaming::attachment::create_mesh_instance;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::water::pond_mesh::{self, PondMeshData};

impl GiloChunkManager {
    pub(super) fn attach_chunk(
        &mut self,
        key: ChunkKey,
        mesh_data: &MeshData,
        pond_data: Option<&PondMeshData>,
        _noise: &ValueNoise2,
        settings: &TerrainSettings,
    ) {
        if self.terrain_material.is_none() && self.fallback_material.is_none() {
            self.fallback_material = Some(mesh::create_fallback_material().upcast());
        }
        let surface_material = if self.terrain_material.is_none() {
            self.fallback_material.clone()
        } else {
            None
        };

        let conversion_started = self.profiling_enabled.then(Instant::now);
        let arrays = mesh::pack_mesh_arrays(mesh_data);
        if let Some(started) = conversion_started {
            self.conversion_profile
                .record(started.elapsed().as_micros());
        }

        let array_mesh_started = self.profiling_enabled.then(Instant::now);
        let mesh = mesh::create_array_mesh(&arrays, surface_material.as_ref());
        if let Some(started) = array_mesh_started {
            self.array_mesh_profile
                .record(started.elapsed().as_micros());
        }
        let triangle_count = mesh_data.indices.len() / 3;
        let mesh: Gd<Mesh> = mesh.upcast();
        let (instance_micros, scene_tree_micros) = self.attach_mesh(key, &mesh, triangle_count);
        if self.profiling_enabled {
            self.instance_profile.record(instance_micros);
            self.scene_tree_profile.record(scene_tree_micros);
        }
        if let Some(pond_data) = pond_data {
            self.attach_pond_mesh(key, pond_data, settings);
        }

        self.trees_generated += mesh_data.trees.len() as u64;
        self.trees_visible += mesh_data.trees.len() as u64;
        self.trees_rendered += mesh_data.trees.len() as u64;
        self.attach_trees(key, &mesh_data.trees, settings);
    }

    /// Attach billboarded tree instances for a chunk as MultiMeshInstance3D
    /// nodes. One node per tree type (oak / pine / third) so each can use its
    /// own material and texture.
    pub(super) fn attach_trees(
        &mut self,
        key: ChunkKey,
        trees: &[TreeInstance],
        settings: &TerrainSettings,
    ) {
        // Remove any existing trees for this chunk before re-attaching.
        if let Some(existing) = self.loaded_trees.remove(&key) {
            for mut tree_node in existing {
                tree_node.queue_free();
            }
        }

        let num_variants = settings.forest.variants.len().max(1);
        let batch_size = settings.forest.vegetation_batch_size as f32;
        let batching_enabled = settings.forest.vegetation_batching_enabled;
        let size = self.active_chunk_config.size as f32;
        let chunk_origin = Vector3::new(key.coord.x as f32 * size, 0.0, key.coord.z as f32 * size);

        if !batching_enabled || batch_size <= 0.0 {
            let mut by_type: Vec<Vec<&TreeInstance>> =
                (0..num_variants).map(|_| Vec::new()).collect();
            for tree in trees {
                let t = (tree.tree_type as usize).min(num_variants - 1);
                by_type[t].push(tree);
            }
            for (tree_type, group) in by_type.iter().enumerate() {
                if !group.is_empty() {
                    self.attach_tree_batch(
                        key,
                        group,
                        tree_type as u8,
                        settings,
                        0,
                        0,
                        batch_size,
                        chunk_origin,
                    );
                }
            }
            return;
        }

        use std::collections::BTreeMap;
        let mut groups: BTreeMap<(i32, i32, usize), Vec<&TreeInstance>> = BTreeMap::new();
        for tree in trees {
            let t = (tree.tree_type as usize).min(num_variants - 1);
            let cx = ((tree.position[0] - chunk_origin.x) / batch_size).floor() as i32;
            let cz = ((tree.position[2] - chunk_origin.z) / batch_size).floor() as i32;
            groups.entry((cx, cz, t)).or_default().push(tree);
        }

        for ((cx, cz, tree_type), group) in groups.iter() {
            self.attach_tree_batch(
                key,
                group,
                *tree_type as u8,
                settings,
                *cx,
                *cz,
                batch_size,
                chunk_origin,
            );
        }
    }

    fn attach_tree_batch(
        &mut self,
        key: ChunkKey,
        trees: &[&TreeInstance],
        tree_type: u8,
        _settings: &TerrainSettings,
        _cell_x: i32,
        _cell_z: i32,
        _batch_size: f32,
        _chunk_origin: Vector3,
    ) {
        let material: Gd<Material> = self
            .tree_variant_materials
            .get(tree_type as usize)
            .cloned()
            .flatten()
            .unwrap_or_else(|| create_default_tree_material(tree_type).upcast());

        let mesh: Gd<Mesh> = match self
            .tree_silhouette_meshes
            .get(tree_type as usize)
            .cloned()
            .flatten()
        {
            Some(silhouette) => silhouette.upcast(),
            None => {
                if self.cached_quad_mesh.is_none() {
                    let mut quad = QuadMesh::new_gd();
                    quad.set_size(Vector2::new(1.0, 1.0));
                    self.cached_quad_mesh = Some(quad.upcast());
                }
                self.cached_quad_mesh.clone().unwrap()
            }
        };

        let mut multimesh = MultiMesh::new_gd();
        multimesh.set_transform_format(TransformFormat::TRANSFORM_3D);
        multimesh.set_mesh(&mesh);
        multimesh.set_instance_count(trees.len() as i32);

        let size = self.active_chunk_config.size as f32;
        let chunk_origin = Vector3::new(key.coord.x as f32 * size, 0.0, key.coord.z as f32 * size);

        let mut buffer = PackedFloat32Array::new();
        buffer.resize(trees.len() * 12);
        for (i, tree) in trees.iter().enumerate() {
            let scale = tree.scale;
            let s = 8.0 * scale;
            let base = i * 12;
            buffer[base] = s;
            buffer[base + 1] = 0.0;
            buffer[base + 2] = 0.0;
            buffer[base + 3] = tree.position[0] - chunk_origin.x;
            buffer[base + 4] = 0.0;
            buffer[base + 5] = s;
            buffer[base + 6] = 0.0;
            buffer[base + 7] = tree.position[1] - chunk_origin.y + 4.0 * scale;
            buffer[base + 8] = 0.0;
            buffer[base + 9] = 0.0;
            buffer[base + 10] = s;
            buffer[base + 11] = tree.position[2] - chunk_origin.z;
        }
        multimesh.set_buffer(&buffer);

        let mut instance = MultiMeshInstance3D::new_alloc();
        instance.set_name(
            format!(
                "Trees_{}_{}_{}",
                match tree_type {
                    0 => "Oak",
                    1 => "Pine",
                    _ => "Type2",
                },
                key.coord.x,
                key.coord.z
            )
            .as_str(),
        );
        instance.set_multimesh(&multimesh);
        instance.set_material_override(&material);
        instance.set_position(chunk_origin);

        let scene_tree_started = self.profiling_enabled.then(std::time::Instant::now);
        self.base_mut().add_child(&instance);
        if self.profiling_enabled {
            let scene_tree_micros = scene_tree_started
                .map(|started| started.elapsed().as_micros())
                .unwrap_or_default();
            self.scene_tree_profile.record(scene_tree_micros);
        }
        self.loaded_trees.entry(key).or_default().push(instance);
        self.trees_attached += trees.len() as u64;
    }

    pub(super) fn attach_pond_mesh(
        &mut self,
        key: ChunkKey,
        pond_data: &PondMeshData,
        settings: &TerrainSettings,
    ) {
        if !settings.water.enabled || !settings.water.pond_enabled {
            return;
        }
        if pond_data.vertices.is_empty() || pond_data.indices.is_empty() {
            return;
        }

        let pond_material: Gd<Material> = self
            .pond_water_material
            .clone()
            .or(self.default_pond_material.clone())
            .expect("default pond material is always initialized in ready");

        let size = self.active_chunk_config.size as f32;
        let arrays = pond_mesh::pack_pond_mesh_arrays(pond_data);
        let mesh = pond_mesh::create_pond_array_mesh(&arrays, Some(&pond_material));
        let mesh: Gd<Mesh> = mesh.upcast();

        let (mut instance, instance_micros) = create_mesh_instance(
            key,
            &mesh,
            Some(&pond_material),
            size,
            self.profiling_enabled,
        );
        instance.set_name(format!("Pond_{}_{}", key.coord.x, key.coord.z).as_str());
        let scene_tree_started = self.profiling_enabled.then(Instant::now);
        self.base_mut().add_child(&instance);
        let scene_tree_micros = scene_tree_started
            .map(|started| started.elapsed().as_micros())
            .unwrap_or_default();
        self.loaded_ponds.insert(key, instance);
        if self.profiling_enabled {
            self.instance_profile.record(instance_micros);
            self.scene_tree_profile.record(scene_tree_micros);
        }
    }

    pub(super) fn attach_mesh(
        &mut self,
        key: ChunkKey,
        mesh: &Gd<Mesh>,
        triangle_count: usize,
    ) -> (u128, u128) {
        if self.loaded.contains_key(&key) {
            self.remove_loaded_chunk(key);
        }
        let (instance, instance_micros) = create_mesh_instance(
            key,
            mesh,
            self.terrain_material.as_ref(),
            self.active_chunk_config.size as f32,
            self.profiling_enabled,
        );
        let scene_tree_started = self.profiling_enabled.then(Instant::now);
        self.base_mut().add_child(&instance);
        let scene_tree_micros = scene_tree_started
            .map(|started| started.elapsed().as_micros())
            .unwrap_or_default();
        self.loaded.insert(key, instance);
        self.loaded_triangle_counts.insert(key, triangle_count);
        self.total_loaded_triangles += triangle_count;
        let replaced: Vec<_> = self
            .loaded
            .keys()
            .filter(|loaded_key| loaded_key.coord == key.coord && **loaded_key != key)
            .copied()
            .collect();
        for old_key in replaced {
            self.remove_loaded_chunk(old_key);
        }
        if self.bootstrap_key == Some(key) {
            self.bootstrap_key = None;
        }
        (instance_micros, scene_tree_micros)
    }

    pub(super) fn remove_loaded_chunk(&mut self, key: ChunkKey) {
        if let Some(mut chunk) = self.loaded.remove(&key) {
            chunk.queue_free();
        }
        if let Some(mut pond) = self.loaded_ponds.remove(&key) {
            pond.queue_free();
        }
        if let Some(tree_nodes) = self.loaded_trees.remove(&key) {
            for mut tree_node in tree_nodes {
                tree_node.queue_free();
            }
        }
        if let Some(triangle_count) = self.loaded_triangle_counts.remove(&key) {
            self.total_loaded_triangles -= triangle_count;
        }
        self.state.remove_key(&key);
        // has_ponds is NOT removed here; it is pruned when the mesh cache
        // evicts the entry, and on clear_for_revision.
    }

    pub(super) fn attach_bootstrap_mesh(&mut self) {
        let settings = self.terrain_settings();
        let mut bootstrap_settings = TerrainSettings::default();
        bootstrap_settings.water.enabled = false;
        let mut active_settings = settings.clone();
        active_settings.water.enabled = false;
        if settings.water.enabled
            || active_settings.signature() != bootstrap_settings.signature()
            || self.active_seed != 42
            || self.active_chunk_config != ChunkConfig::default()
        {
            return;
        }
        let Some(mesh) = self.bootstrap_mesh.clone() else {
            return;
        };
        let bounds = mesh.get_aabb();
        self.observe_height_bounds(bounds.position.y, bounds.position.y + bounds.size.y);
        let key = self.key(0, 0, self.lod_resolution);
        let triangle_count = mesh.get_faces().len() / 3;
        self.attach_mesh(key, &mesh, triangle_count);
        self.bootstrap_key = Some(key);
    }
}

fn create_default_tree_material(tree_type: u8) -> Gd<StandardMaterial3D> {
    let mut material = StandardMaterial3D::new_gd();
    material.set_albedo(match tree_type {
        0 => Color::from_rgba(0.5, 0.75, 0.35, 1.0),
        1 => Color::from_rgba(0.25, 0.45, 0.25, 1.0),
        _ => Color::from_rgba(0.45, 0.4, 0.6, 1.0),
    });
    material.set_transparency(Transparency::ALPHA_SCISSOR);
    material.set_alpha_scissor_threshold(0.5);
    material.set_billboard_mode(BillboardMode::FIXED_Y);
    material.set_roughness(1.0);
    material
}
