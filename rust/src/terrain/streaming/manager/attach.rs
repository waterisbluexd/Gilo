use std::time::Instant;

use godot::classes::{
    Material, Mesh, MultiMesh, MultiMeshInstance3D, PlaneMesh, StandardMaterial3D,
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
        self.attach_trees(key, &mesh_data.trees, settings);
    }

    /// Attach billboarded tree instances for a chunk as MultiMeshInstance3D
    /// nodes. One node per tree type (oak / pine) so each can use its own
    /// material and texture region.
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

        let mut oak: Vec<&TreeInstance> = Vec::new();
        let mut pine: Vec<&TreeInstance> = Vec::new();
        for tree in trees {
            if tree.is_oak {
                oak.push(tree);
            } else {
                pine.push(tree);
            }
        }

        if !oak.is_empty() {
            self.attach_tree_type(key, &oak, true, settings);
        }
        if !pine.is_empty() {
            self.attach_tree_type(key, &pine, false, settings);
        }
    }

    fn attach_tree_type(
        &mut self,
        key: ChunkKey,
        trees: &[&TreeInstance],
        is_oak: bool,
        _settings: &TerrainSettings,
    ) {
        let material: Gd<Material> = if is_oak {
            self.oak_tree_material
                .clone()
                .unwrap_or_else(|| create_default_tree_material(true).upcast())
        } else {
            self.pine_tree_material
                .clone()
                .unwrap_or_else(|| create_default_tree_material(false).upcast())
        };

        // Match Sprite3D texture region: region_rect = (18, 7, 19, 42) on a
        // 160x160 texture. UV range: u in [0.1125, 0.23125], v in [0.04375, 0.30625].
        // The material's uv1_scale/uv1_offset are already set in the scene file
        // for both oak and pine, matching the Sprite3D trees. No override needed.

        // PlaneMesh is horizontal by default; rotate 90° around X so the quad
        // stands vertical and FIXED_Y billboard (set on the material) rotates
        // around Y to face the camera while staying upright, matching Sprite3D.
        let rotate_x =
            Basis::from_axis_angle(Vector3::new(1.0, 0.0, 0.0), -std::f32::consts::FRAC_PI_2);

        let mut quad = PlaneMesh::new_gd();
        // Match Sprite3D pixel_size = 0.351211.
        quad.set_size(Vector2::new(0.351211, 0.351211));

        let mut multimesh = MultiMesh::new_gd();
        multimesh.set_mesh(&quad);
        multimesh.set_instance_count(trees.len() as i32);

        let size = self.active_chunk_config.size as f32;
        let chunk_origin = Vector3::new(key.coord.x as f32 * size, 0.0, key.coord.z as f32 * size);
        for (i, tree) in trees.iter().enumerate() {
            let scale = tree.scale;
            let basis = rotate_x * Basis::from_scale(Vector3::ONE * scale);
            // Tree positions are world-space (from generate_trees). Convert to
            // chunk-local so the MultiMeshInstance3D (positioned at chunk
            // origin) does not double-offset them.
            let origin = Vector3::new(
                tree.position[0] - chunk_origin.x,
                tree.position[1] - chunk_origin.y,
                tree.position[2] - chunk_origin.z,
            );
            let transform = Transform3D { basis, origin };
            multimesh.set_instance_transform(i as i32, transform);
        }

        let mut instance = MultiMeshInstance3D::new_alloc();
        instance.set_name(
            format!(
                "Trees_{}_{}_{}",
                if is_oak { "Oak" } else { "Pine" },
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
        if self.profiling_enabled {
            godot_print!(
                "GiloChunkManager: attached {} {} tree(s) for chunk ({}, {})",
                trees.len(),
                if is_oak { "oak" } else { "pine" },
                key.coord.x,
                key.coord.z
            );
        }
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

fn create_default_tree_material(is_oak: bool) -> Gd<StandardMaterial3D> {
    let mut material = StandardMaterial3D::new_gd();
    material.set_albedo(if is_oak {
        Color::from_rgba(0.5, 0.75, 0.35, 1.0)
    } else {
        Color::from_rgba(0.25, 0.45, 0.25, 1.0)
    });
    material.set_transparency(Transparency::ALPHA);
    material.set_billboard_mode(BillboardMode::FIXED_Y);
    material.set_roughness(1.0);
    material
}
