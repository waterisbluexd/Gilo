use std::time::Instant;

use godot::classes::{Material, Mesh};
use godot::prelude::*;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generator::ChunkConfig;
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
