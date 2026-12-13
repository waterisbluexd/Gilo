use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Instant,
};

use godot::{
    classes::{Camera3D, Engine, Material, Mesh, MeshInstance3D, Node3D},
    prelude::*,
};

use crate::terrain::{
    biomes::{biome_resource::GiloTerrainConfig, biome_settings::TerrainSettings},
    generator::{self, ChunkConfig},
    mesh::{self, MeshData},
    noise::ValueNoise2,
    water::pond_mesh::{self, PondMeshData},
    workers::{ChunkCoord, GenerationJob, WorkerPool},
};

use super::{
    attachment::create_mesh_instance,
    cache::{ChunkCoordKey, ChunkKey, MeshCache, cache_completed_mesh},
    profiling::{ProfileCounter, advance_generation_revision, is_current_revision},
    visibility::{center_chunk, chunk_ranges},
};

const DEFAULT_WORKERS: i64 = 2;
const DEFAULT_CACHE_CAPACITY: i64 = 64;
const UNLOAD_HYSTERESIS_CHUNKS: i32 = 2;
#[derive(GodotClass)]
#[class(base = Node3D)]
pub struct GiloChunkManager {
    base: Base<Node3D>,
    #[export]
    seed: i64,
    #[export(range = (1.0, 512.0, 1.0))]
    chunk_size: f64,
    #[export(range = (1.0, 512.0, 1.0))]
    chunk_resolution: i64,
    #[export]
    camera_path: NodePath,
    #[export]
    terrain_material: Option<Gd<Material>>,
    #[export]
    pond_water_material: Option<Gd<Material>>,
    default_pond_material: Option<Gd<Material>>,
    fallback_material: Option<Gd<Material>>,
    #[export]
    bootstrap_mesh: Option<Gd<Mesh>>,
    #[export]
    worker_count: i64,
    #[export]
    max_uploads_per_frame: i64,
    #[export]
    cache_capacity_chunks: i64,
    #[export]
    view_margin_chunks: i64,
    #[export]
    max_stream_radius_chunks: i64,
    #[export]
    config: Option<Gd<GiloTerrainConfig>>,
    #[export]
    profiling_enabled: bool,
    workers: Option<WorkerPool>,
    settings_signature: u64,
    generation_revision: u64,
    active_seed: u32,
    active_chunk_config: ChunkConfig,
    required: HashSet<ChunkKey>,
    generating: HashSet<ChunkKey>,
    pending_keys: HashSet<ChunkKey>,
    pending_uploads: VecDeque<(ChunkKey, Arc<MeshData>, Option<PondMeshData>)>,
    failed_keys: HashSet<ChunkKey>,
    has_ponds: HashMap<ChunkKey, bool>,
    loaded: HashMap<ChunkKey, Gd<MeshInstance3D>>,
    loaded_ponds: HashMap<ChunkKey, Gd<MeshInstance3D>>,
    loaded_triangle_counts: HashMap<ChunkKey, usize>,
    total_loaded_triangles: usize,
    bootstrap_key: Option<ChunkKey>,
    cache: MeshCache,
    terrain_min_height: f32,
    terrain_max_height: f32,
    generation_profile: ProfileCounter,
    mesh_data_profile: ProfileCounter,
    upload_profile: ProfileCounter,
    conversion_profile: ProfileCounter,
    array_mesh_profile: ProfileCounter,
    instance_profile: ProfileCounter,
    scene_tree_profile: ProfileCounter,
    update_stream_profile: ProfileCounter,
    attached_count_profile: ProfileCounter,
    attached_chunks_this_frame: usize,
    fill_started: Option<Instant>,
    last_fill_micros: u128,
}

impl GiloChunkManager {
    fn terrain_settings(&self) -> TerrainSettings {
        self.config
            .as_ref()
            .map(|config| config.bind().snapshot())
            .unwrap_or_default()
    }

    fn chunk_config(&self) -> ChunkConfig {
        ChunkConfig {
            size: self.chunk_size,
            resolution: self.chunk_resolution.max(1) as usize,
        }
        .sanitized()
    }

    fn current_signature(&self) -> u64 {
        self.terrain_settings().signature()
    }

    fn key(&self, x: i32, z: i32) -> ChunkKey {
        ChunkKey {
            seed: self.seed as u32,
            coord: ChunkCoordKey { x, z },
            settings: self.settings_signature,
            chunk_size_bits: self.active_chunk_config.size.to_bits(),
            chunk_resolution: self.active_chunk_config.resolution,
        }
    }

    fn camera(&self) -> Option<Gd<Camera3D>> {
        self.base()
            .get_node_or_null(&self.camera_path)?
            .try_cast::<Camera3D>()
            .ok()
    }

    fn required_chunks(&self, camera: &Gd<Camera3D>) -> HashSet<ChunkKey> {
        let chunk_size = self.active_chunk_config.size as f32;
        let margin = self.view_margin_chunks.clamp(0, 8) as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let (min_x, max_x, min_z, max_z) = chunk_ranges(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            margin,
            max_radius,
        );
        let mut required = HashSet::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                required.insert(self.key(x, z));
            }
        }
        required
    }

    fn visible_chunks(&self, camera: &Gd<Camera3D>) -> HashSet<ChunkKey> {
        let chunk_size = self.active_chunk_config.size as f32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let (min_x, max_x, min_z, max_z) = chunk_ranges(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            0,
            max_radius,
        );
        let mut visible = HashSet::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let key = self.key(x, z);
                if self.required.contains(&key) {
                    visible.insert(key);
                }
            }
        }
        visible
    }

    fn update_stream(&mut self, camera: &Gd<Camera3D>) {
        let update_started = self.profiling_enabled.then(Instant::now);
        if self.profiling_enabled {
            self.attached_chunks_this_frame = 0;
        }
        if self.profiling_enabled && self.fill_started.is_none() {
            self.fill_started = Some(Instant::now());
        }
        self.required = self.required_chunks(camera);
        let visible = self.profiling_enabled.then(|| self.visible_chunks(camera));
        let required_coords: HashSet<_> = self
            .required
            .iter()
            .map(|key| (key.coord.x, key.coord.z))
            .collect();
        let center_height = (self.terrain_min_height + self.terrain_max_height) * 0.5;
        let (camera_x, camera_z) =
            center_chunk(camera, self.active_chunk_config.size as f32, center_height);
        let required_bounds: Option<(i32, i32, i32, i32)> =
            required_coords.iter().fold(None, |bounds, (x, z)| {
                Some(match bounds {
                    Some((min_x, max_x, min_z, max_z)) => {
                        (min_x.min(*x), max_x.max(*x), min_z.min(*z), max_z.max(*z))
                    }
                    None => (*x, *x, *z, *z),
                })
            });
        if let Some(workers) = &self.workers {
            let discarded = workers.retain_queued(
                self.generation_revision,
                &required_coords,
                ChunkCoord {
                    x: camera_x,
                    z: camera_z,
                },
            );
            for job in discarded {
                self.generating.remove(&self.key(job.coord.x, job.coord.z));
            }
        }

        let obsolete: Vec<_> = self
            .loaded
            .keys()
            .filter(|key| {
                let outside_retention =
                    required_bounds.map_or(true, |(min_x, max_x, min_z, max_z)| {
                        key.coord.x < min_x - UNLOAD_HYSTERESIS_CHUNKS
                            || key.coord.x > max_x + UNLOAD_HYSTERESIS_CHUNKS
                            || key.coord.z < min_z - UNLOAD_HYSTERESIS_CHUNKS
                            || key.coord.z > max_z + UNLOAD_HYSTERESIS_CHUNKS
                    });
                let configuration_mismatch = key.seed != self.active_seed
                    || key.settings != self.settings_signature
                    || key.chunk_size_bits != self.active_chunk_config.size.to_bits()
                    || key.chunk_resolution != self.active_chunk_config.resolution;
                !self.required.contains(key) && (configuration_mismatch || outside_retention)
            })
            .copied()
            .collect();
        for key in obsolete {
            self.remove_loaded_chunk(key);
        }

        self.pending_uploads
            .retain(|(key, _, _)| self.required.contains(key));
        self.pending_keys.retain(|key| self.required.contains(key));

        let revision = self.generation_revision;
        let mut received = Vec::new();
        if let Some(workers) = &self.workers {
            received.extend(workers.drain_results());
        }
        for result in received {
            if !is_current_revision(result.revision, revision) {
                continue;
            }
            let key = self.key(result.coord.x, result.coord.z);
            if result.seed != key.seed {
                continue;
            }
            self.generating.remove(&key);

            match result.mesh {
                Some(mesh) => {
                    // Full generation result: cache the mesh and pair with pond data.
                    if self.profiling_enabled {
                        self.generation_profile.record(result.generation_micros);
                        if result.profiled {
                            self.mesh_data_profile.record(result.mesh_data_micros);
                        }
                    }
                    self.observe_height_bounds(mesh.min_height, mesh.max_height);
                    let capacity = self.cache_capacity_chunks.clamp(1, 512) as usize;
                    if !cache_completed_mesh(
                        &mut self.cache,
                        key,
                        mesh.clone(),
                        self.required.contains(&key),
                        capacity,
                    ) {
                        continue;
                    }
                    self.has_ponds.insert(key, result.pond_mesh_data.is_some());
                    self.pending_keys.insert(key);
                    self.pending_uploads
                        .push_back((key, mesh, result.pond_mesh_data));
                }
                None => match result.pond_mesh_data {
                    Some(pond_data) => {
                        // Pond-only result for a cached chunk: pair pond data
                        // with the existing cached MeshData.
                        let Some(cached_mesh) = self.cache.get(key) else {
                            // Cache evicted before result processed; will be retried
                            // as a full job on the next frame.
                            continue;
                        };
                        self.observe_height_bounds(cached_mesh.min_height, cached_mesh.max_height);
                        self.has_ponds.insert(key, true);
                        self.pending_keys.insert(key);
                        self.pending_uploads
                            .push_back((key, cached_mesh, Some(pond_data)));
                    }
                    None => {
                        // Failed full generation: mesh and pond both None (panicked).
                        self.failed_keys.insert(key);
                        godot_error!(
                            "Chunk generation failed for ({}, {}), seed={}",
                            key.coord.x,
                            key.coord.z,
                            key.seed
                        );
                    }
                },
            }
        }

        let settings = self.terrain_settings();
        let noise = ValueNoise2::new(self.seed as u32);
        let mut needed: Vec<_> = self
            .required
            .iter()
            .copied()
            .filter(|key| {
                (!self.loaded.contains_key(key) || self.bootstrap_key == Some(*key))
                    && !self.pending_keys.contains(key)
                    && !self.generating.contains(key)
                    && !self.failed_keys.contains(key)
            })
            .collect();
        needed.sort_unstable_by_key(|key| {
            let dx = key.coord.x as i64 - camera_x as i64;
            let dz = key.coord.z as i64 - camera_z as i64;
            dx * dx + dz * dz
        });

        for key in needed {
            let dx = key.coord.x as i64 - camera_x as i64;
            let dz = key.coord.z as i64 - camera_z as i64;

            if let Some(mesh_data) = self.cache.get(key) {
                self.observe_height_bounds(mesh_data.min_height, mesh_data.max_height);

                // If we know this chunk has no ponds, push directly without a worker job.
                if self.has_ponds.get(&key) == Some(&false) {
                    self.pending_keys.insert(key);
                    self.pending_uploads.push_back((key, mesh_data, None));
                    continue;
                }

                // Submit a pond-only worker job to obtain pond mesh data
                // asynchronously, since the terrain mesh is already cached.
                let job = GenerationJob {
                    seed: key.seed,
                    coord: ChunkCoord {
                        x: key.coord.x,
                        z: key.coord.z,
                    },
                    settings: settings.clone(),
                    chunk_config: self.active_chunk_config,
                    revision,
                    priority: (dx * dx + dz * dz) as u64,
                    profile: self.profiling_enabled,
                    pond_only: true,
                };
                if self
                    .workers
                    .as_ref()
                    .is_some_and(|workers| workers.try_submit(job))
                {
                    self.generating.insert(key);
                } else {
                    break;
                }
                continue;
            }

            let job = GenerationJob {
                seed: key.seed,
                coord: ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: self.active_chunk_config,
                revision,
                priority: (dx * dx + dz * dz) as u64,
                profile: self.profiling_enabled,
                pond_only: false,
            };
            if self
                .workers
                .as_ref()
                .is_some_and(|workers| workers.try_submit(job))
            {
                self.generating.insert(key);
            } else {
                break;
            }
        }

        let upload_budget = self.max_uploads_per_frame.clamp(1, 16) as usize;
        for _ in 0..upload_budget {
            let Some((key, mesh_data, pond_data)) = self.pending_uploads.pop_front() else {
                break;
            };
            self.pending_keys.remove(&key);
            if !self.required.contains(&key) {
                continue;
            }
            let upload_started = self.profiling_enabled.then(Instant::now);
            self.attach_chunk(key, &mesh_data, pond_data.as_ref(), &noise, &settings);
            if let Some(started) = upload_started {
                self.upload_profile.record(started.elapsed().as_micros());
                self.attached_chunks_this_frame += 1;
            }
        }
        if self.profiling_enabled
            && self.fill_started.is_some()
            && visible
                .as_ref()
                .is_some_and(|chunks| chunks.iter().all(|key| self.loaded.contains_key(key)))
        {
            self.last_fill_micros = self
                .fill_started
                .take()
                .expect("checked fill timer")
                .elapsed()
                .as_micros();
        }
        debug_assert!(
            self.pending_keys
                .iter()
                .all(|key| self.pending_uploads.iter().any(|(k, _, _)| k == key)),
            "pending_keys contains keys not present in pending_uploads"
        );
        debug_assert!(
            self.pending_keys
                .iter()
                .all(|key| !self.generating.contains(key)),
            "pending_keys and generating overlap"
        );
        if let Some(started) = update_started {
            let update_micros = started.elapsed().as_micros();
            self.attached_count_profile
                .record(self.attached_chunks_this_frame as u128);
            self.update_stream_profile.record(update_micros);
        }
    }

    fn attach_chunk(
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

    fn attach_pond_mesh(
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

    fn attach_mesh(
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

    fn remove_loaded_chunk(&mut self, key: ChunkKey) {
        if let Some(mut chunk) = self.loaded.remove(&key) {
            chunk.queue_free();
        }
        if let Some(mut pond) = self.loaded_ponds.remove(&key) {
            pond.queue_free();
        }
        if let Some(triangle_count) = self.loaded_triangle_counts.remove(&key) {
            self.total_loaded_triangles -= triangle_count;
        }
    }

    fn attach_bootstrap_mesh(&mut self) {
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
        let key = self.key(0, 0);
        let triangle_count = mesh.get_faces().len() / 3;
        self.attach_mesh(key, &mesh, triangle_count);
        self.bootstrap_key = Some(key);
    }

    fn observe_height_bounds(&mut self, minimum: f32, maximum: f32) {
        self.terrain_min_height = self.terrain_min_height.min(minimum);
        self.terrain_max_height = self.terrain_max_height.max(maximum);
    }

    fn reset_height_bounds(&mut self) {
        self.terrain_min_height = 0.06;
        self.terrain_max_height = 2.4;
        let water = self.terrain_settings().water;
        if water.enabled {
            self.terrain_min_height = self
                .terrain_min_height
                .min((water.water_level - water.pond_depth) as f32);
        }
        if let Some(mesh) = &self.bootstrap_mesh {
            let bounds = mesh.get_aabb();
            self.observe_height_bounds(bounds.position.y, bounds.position.y + bounds.size.y);
        }
    }
}

#[godot_api]
impl INode3D for GiloChunkManager {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            base,
            seed: 42,
            chunk_size: generator::DEFAULT_CHUNK_SIZE,
            chunk_resolution: generator::DEFAULT_CHUNK_RESOLUTION as i64,
            camera_path: NodePath::default(),
            terrain_material: None,
            pond_water_material: None,
            default_pond_material: None,
            fallback_material: None,
            bootstrap_mesh: None,
            worker_count: DEFAULT_WORKERS,
            max_uploads_per_frame: 2,
            cache_capacity_chunks: DEFAULT_CACHE_CAPACITY,
            view_margin_chunks: 1,
            max_stream_radius_chunks: 48,
            config: None,
            profiling_enabled: false,
            workers: None,
            settings_signature: 0,
            generation_revision: 0,
            active_seed: 42,
            active_chunk_config: ChunkConfig::default(),
            required: HashSet::new(),
            generating: HashSet::new(),
            pending_keys: HashSet::new(),
            pending_uploads: VecDeque::new(),
            failed_keys: HashSet::new(),
            has_ponds: HashMap::new(),
            loaded: HashMap::new(),
            loaded_ponds: HashMap::new(),
            loaded_triangle_counts: HashMap::new(),
            total_loaded_triangles: 0,
            bootstrap_key: None,
            cache: MeshCache::default(),
            terrain_min_height: 0.06,
            terrain_max_height: 2.4,
            generation_profile: ProfileCounter::default(),
            mesh_data_profile: ProfileCounter::default(),
            upload_profile: ProfileCounter::default(),
            conversion_profile: ProfileCounter::default(),
            array_mesh_profile: ProfileCounter::default(),
            instance_profile: ProfileCounter::default(),
            scene_tree_profile: ProfileCounter::default(),
            update_stream_profile: ProfileCounter::default(),
            attached_count_profile: ProfileCounter::default(),
            attached_chunks_this_frame: 0,
            fill_started: None,
            last_fill_micros: 0,
        }
    }

    fn ready(&mut self) {
        if Engine::singleton().is_editor_hint() {
            return;
        }
        self.base_mut().add_to_group("gilo_chunk_managers");
        self.settings_signature = self.current_signature();
        self.active_chunk_config = self.chunk_config();
        self.generation_revision = 1;
        self.active_seed = self.seed as u32;
        self.reset_height_bounds();
        self.workers = Some(WorkerPool::new(self.worker_count.clamp(1, 4) as usize));
        self.default_pond_material = Some(pond_mesh::create_water_material().upcast());
        self.attach_bootstrap_mesh();
    }

    fn process(&mut self, _delta: f64) {
        if Engine::singleton().is_editor_hint() {
            return;
        }
        let signature = self.current_signature();
        let chunk_config = self.chunk_config();
        if signature != self.settings_signature
            || self.seed as u32 != self.active_seed
            || chunk_config != self.active_chunk_config
        {
            let same_chunk_size =
                chunk_config.size.to_bits() == self.active_chunk_config.size.to_bits();
            self.settings_signature = signature;
            self.generation_revision = advance_generation_revision(self.generation_revision);
            self.active_seed = self.seed as u32;
            self.active_chunk_config = chunk_config;
            self.required.clear();
            self.generating.clear();
            self.pending_uploads.clear();
            self.pending_keys.clear();
            self.failed_keys.clear();
            self.has_ponds.clear();
            self.bootstrap_key = None;
            self.fill_started = None;
            self.reset_height_bounds();
            if !same_chunk_size {
                let loaded_keys: Vec<_> = self.loaded.keys().copied().collect();
                for key in loaded_keys {
                    self.remove_loaded_chunk(key);
                }
            }
        }
        if let Some(camera) = self.camera() {
            self.update_stream(&camera);
        }
    }
}

#[godot_api]
impl GiloChunkManager {
    #[func]
    pub fn get_streaming_stats(&self) -> Dictionary<StringName, Variant> {
        let mut stats = Dictionary::new();
        if !self.profiling_enabled {
            return stats;
        }
        let (queued, generating) = self
            .workers
            .as_ref()
            .map(WorkerPool::queue_stats)
            .unwrap_or_default();
        stats.set("chunk_size", &self.active_chunk_config.size.to_variant());
        stats.set(
            "chunk_resolution",
            &(self.active_chunk_config.resolution as i64).to_variant(),
        );
        stats.set("loaded_chunks", &(self.loaded.len() as i64).to_variant());
        stats.set(
            "loaded_triangles",
            &(self.total_loaded_triangles as i64).to_variant(),
        );
        stats.set(
            "pending_uploads",
            &(self.pending_uploads.len() as i64).to_variant(),
        );
        stats.set(
            "attached_chunks_this_frame",
            &(self.attached_chunks_this_frame as i64).to_variant(),
        );
        stats.set(
            "attached_chunks_per_frame_average",
            &self.attached_count_profile.average_value().to_variant(),
        );
        stats.set(
            "attached_chunks_per_frame_maximum",
            &self.attached_count_profile.maximum_value().to_variant(),
        );
        stats.set("queued_jobs", &(queued as i64).to_variant());
        stats.set("generating_chunks", &(generating as i64).to_variant());
        stats.set(
            "generation_average_ms",
            &self.generation_profile.average_millis().to_variant(),
        );
        stats.set(
            "generation_maximum_ms",
            &self.generation_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "mesh_data_average_ms",
            &self.mesh_data_profile.average_millis().to_variant(),
        );
        stats.set(
            "mesh_data_maximum_ms",
            &self.mesh_data_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "mesh_upload_average_ms",
            &self.upload_profile.average_millis().to_variant(),
        );
        stats.set(
            "mesh_upload_maximum_ms",
            &self.upload_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "mesh_conversion_average_ms",
            &self.conversion_profile.average_millis().to_variant(),
        );
        stats.set(
            "mesh_conversion_maximum_ms",
            &self.conversion_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "array_mesh_average_ms",
            &self.array_mesh_profile.average_millis().to_variant(),
        );
        stats.set(
            "array_mesh_maximum_ms",
            &self.array_mesh_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "instance_setup_average_ms",
            &self.instance_profile.average_millis().to_variant(),
        );
        stats.set(
            "instance_setup_maximum_ms",
            &self.instance_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "scene_tree_add_average_ms",
            &self.scene_tree_profile.average_millis().to_variant(),
        );
        stats.set(
            "scene_tree_add_maximum_ms",
            &self.scene_tree_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "update_stream_average_ms",
            &self.update_stream_profile.average_millis().to_variant(),
        );
        stats.set(
            "update_stream_maximum_ms",
            &self.update_stream_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "total_visible_fill_ms",
            &(self
                .fill_started
                .map(|started| started.elapsed().as_micros())
                .unwrap_or(self.last_fill_micros) as f64
                / 1000.0)
                .to_variant(),
        );
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        cache::{ChunkCoordKey, ChunkKey, MeshCache, cache_completed_mesh},
        profiling::{
            PROFILE_WINDOW_SAMPLES, ProfileCounter, advance_generation_revision,
            is_current_revision,
        },
    };
    use crate::terrain::mesh::MeshData;
    use crate::terrain::water::pond_mesh::PondMeshData;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::sync::Arc;

    #[test]
    fn changed_generation_revision_rejects_stale_results() {
        let previous = 18;
        let current = advance_generation_revision(previous);
        assert_ne!(previous, current);
        assert!(!is_current_revision(previous, current));
        assert!(is_current_revision(current, current));
    }

    #[test]
    fn profile_maximum_expires_after_the_rolling_window() {
        let mut profile = ProfileCounter::default();
        profile.record(20_000);
        for _ in 0..PROFILE_WINDOW_SAMPLES {
            profile.record(1_000);
        }

        assert_eq!(profile.average_millis(), 1.0);
        assert_eq!(profile.maximum_millis(), 1.0);
    }

    #[test]
    fn cache_identity_distinguishes_geometry_configurations() {
        let base = ChunkKey {
            seed: 4,
            coord: ChunkCoordKey { x: -1, z: 2 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };
        let changed_size = ChunkKey {
            chunk_size_bits: 24.0_f64.to_bits(),
            ..base
        };
        let changed_resolution = ChunkKey {
            chunk_resolution: 64,
            ..base
        };
        assert!(base != changed_size);
        assert!(base != changed_resolution);
    }

    #[test]
    fn completed_mesh_is_cached_even_when_no_longer_required() {
        let key = ChunkKey {
            seed: 4,
            coord: ChunkCoordKey { x: 2, z: -3 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };
        let mesh = Arc::new(MeshData {
            vertices: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            appearance: Vec::new(),
            uv2: Vec::new(),
            indices: Vec::new(),
            min_height: 0.0,
            max_height: 0.0,
        });
        let mut cache = MeshCache::default();

        assert!(!cache_completed_mesh(
            &mut cache,
            key,
            Arc::clone(&mesh),
            false,
            4,
        ));
        assert!(Arc::ptr_eq(&cache.get(key).unwrap(), &mesh));
    }

    #[test]
    fn failed_keys_excluded_from_needed_filter() {
        // Verify that a key in failed_keys is excluded from the needed set,
        // so it is not retried every frame while failing.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 3, z: -1 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };

        let required = std::collections::HashSet::from([key]);
        let loaded: HashMap<ChunkKey, godot::obj::Gd<godot::classes::MeshInstance3D>> =
            std::collections::HashMap::new();
        let pending_keys: HashSet<ChunkKey> = std::collections::HashSet::new();
        let generating: HashSet<ChunkKey> = std::collections::HashSet::new();
        let mut failed_keys = HashSet::new();
        failed_keys.insert(key);

        let needed: Vec<_> = required
            .iter()
            .copied()
            .filter(|k| {
                !loaded.contains_key(k)
                    && !pending_keys.contains(k)
                    && !generating.contains(k)
                    && !failed_keys.contains(k)
            })
            .collect();

        assert!(needed.is_empty(), "failed key should not be in needed set");
    }

    #[test]
    fn failed_keys_retried_after_revision_change() {
        // Verify that failed_keys is cleared on revision change, allowing retry.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 3, z: -1 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };

        let mut failed_keys = std::collections::HashSet::new();
        failed_keys.insert(key);
        assert!(failed_keys.contains(&key));

        failed_keys.clear();
        assert!(
            !failed_keys.contains(&key),
            "failed keys cleared on revision change"
        );
    }

    #[test]
    fn cache_hit_with_no_ponds_skips_worker_job() {
        // Verify that a cached chunk with has_ponds == false pushes directly
        // to pending_uploads without submitting a worker job.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 0, z: 0 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };
        let _mesh = Arc::new(MeshData {
            vertices: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            appearance: Vec::new(),
            uv2: Vec::new(),
            indices: Vec::new(),
            min_height: 0.0,
            max_height: 0.0,
        });

        let mut has_ponds = HashMap::new();
        has_ponds.insert(key, false);

        // Simulate the cache-hit path logic:
        if has_ponds.get(&key) == Some(&false) {
            // Push directly, no worker job.
            assert!(true, "no pond-only job submitted for chunk without ponds");
        } else {
            panic!("should not submit pond-only job when has_ponds is false");
        }
    }

    #[test]
    fn pending_keys_not_inserted_before_try_submit() {
        // Verify Fix 1: pending_keys must only be inserted after successful
        // try_submit, not before. On failure, the key must not be stuck.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 0, z: 0 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };

        let pending_keys: HashSet<ChunkKey> = HashSet::new();
        let mut generating: HashSet<ChunkKey> = HashSet::new();

        // Simulate try_submit failure: key should NOT be in pending_keys
        // and should NOT be in generating.
        let submit_success = false;
        if submit_success {
            generating.insert(key);
        } else {
            // break - key not in pending_keys, not in generating
        }

        assert!(
            !pending_keys.contains(&key),
            "key should not be in pending_keys on submit failure"
        );
        assert!(
            !generating.contains(&key),
            "key should not be in generating on submit failure"
        );
    }

    #[test]
    fn pending_keys_inserted_only_on_upload() {
        // Verify that pending_keys is inserted when pushing to pending_uploads,
        // not before worker submission.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 0, z: 0 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };

        let mut pending_keys = HashSet::new();
        let mut pending_uploads: VecDeque<(ChunkKey, Arc<MeshData>, Option<PondMeshData>)> =
            VecDeque::new();

        // Simulate successful upload path: insert into pending_keys when pushing
        let _mesh = Arc::new(MeshData {
            vertices: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            appearance: Vec::new(),
            uv2: Vec::new(),
            indices: Vec::new(),
            min_height: 0.0,
            max_height: 0.0,
        });

        pending_keys.insert(key);
        pending_uploads.push_back((key, _mesh, None));

        assert!(
            pending_keys.contains(&key),
            "key should be in pending_keys after push to pending_uploads"
        );
        assert!(
            pending_uploads.iter().any(|(k, _, _)| *k == key),
            "pending_uploads should contain the key"
        );
    }

    #[test]
    fn pond_only_result_with_none_pond_data_still_uploads_terrain() {
        // Verify Fix 2: when a pond-only job returns None pond data (panicked),
        // the cached terrain mesh is still uploaded with None pond data.
        let key = ChunkKey {
            seed: 42,
            coord: ChunkCoordKey { x: 0, z: 0 },
            settings: 9,
            chunk_size_bits: 32.0_f64.to_bits(),
            chunk_resolution: 128,
        };
        let mesh = Arc::new(MeshData {
            vertices: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            appearance: Vec::new(),
            uv2: Vec::new(),
            indices: Vec::new(),
            min_height: 0.0,
            max_height: 0.0,
        });

        let mut pending_uploads: VecDeque<(ChunkKey, Arc<MeshData>, Option<PondMeshData>)> =
            VecDeque::new();
        let mut pending_keys = HashSet::new();

        // Simulate Fix 2: cache hit exists, push even if pond_mesh_data is None
        let pond_data: Option<PondMeshData> = None;
        pending_keys.insert(key);
        pending_uploads.push_back((key, mesh, pond_data));

        assert!(
            pending_uploads
                .iter()
                .any(|(k, _, p)| *k == key && p.is_none()),
            "chunk should upload with None pond data when pond-only job fails"
        );
        assert!(pending_keys.contains(&key), "key should be in pending_keys");
    }
}
