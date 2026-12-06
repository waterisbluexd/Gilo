use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Instant,
};

use godot::{
    classes::{Camera3D, Engine, Material, Mesh, MeshInstance3D, Node3D, Viewport},
    prelude::*,
};

use super::{
    biomes::{biome_resource::GiloTerrainConfig, biome_settings::TerrainSettings},
    generator::{self, ChunkConfig},
    mesh::{self, MeshData},
    workers::{ChunkCoord, GenerationJob, WorkerPool},
};

const DEFAULT_WORKERS: i64 = 2;
const DEFAULT_CACHE_CAPACITY: i64 = 64;
const UNLOAD_HYSTERESIS_CHUNKS: i32 = 2;
const PROFILE_WINDOW_SAMPLES: usize = 120;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct ChunkKey {
    seed: u32,
    coord: ChunkCoordKey,
    settings: u64,
    chunk_size_bits: u64,
    chunk_resolution: usize,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct ChunkCoordKey {
    x: i32,
    z: i32,
}

impl From<ChunkCoord> for ChunkCoordKey {
    fn from(coord: ChunkCoord) -> Self {
        Self {
            x: coord.x,
            z: coord.z,
        }
    }
}

#[derive(Clone)]
struct CachedMesh {
    mesh: Arc<MeshData>,
}

#[derive(Default)]
struct MeshCache {
    meshes: HashMap<ChunkKey, CachedMesh>,
    least_recent: VecDeque<ChunkKey>,
}

impl MeshCache {
    fn get(&mut self, key: ChunkKey) -> Option<Arc<MeshData>> {
        let mesh = self.meshes.get(&key)?.mesh.clone();
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        Some(mesh)
    }

    fn insert(&mut self, key: ChunkKey, mesh: Arc<MeshData>, capacity: usize) {
        self.meshes.insert(key, CachedMesh { mesh });
        self.least_recent.retain(|entry| *entry != key);
        self.least_recent.push_back(key);
        while self.meshes.len() > capacity {
            if let Some(oldest) = self.least_recent.pop_front() {
                self.meshes.remove(&oldest);
            } else {
                break;
            }
        }
    }
}

fn cache_completed_mesh(
    cache: &mut MeshCache,
    key: ChunkKey,
    mesh: Arc<MeshData>,
    required: bool,
    capacity: usize,
) -> bool {
    cache.insert(key, mesh, capacity);
    required
}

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
    pending_uploads: VecDeque<(ChunkKey, Arc<MeshData>)>,
    loaded: HashMap<ChunkKey, Gd<MeshInstance3D>>,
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

struct ProfileCounter {
    samples: VecDeque<u128>,
}

impl ProfileCounter {
    fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    fn record(&mut self, micros: u128) {
        if self.samples.len() == PROFILE_WINDOW_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(micros);
    }

    fn average_millis(&self) -> f64 {
        if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().sum::<u128>() as f64 / self.samples.len() as f64 / 1000.0
        }
    }

    fn maximum_millis(&self) -> f64 {
        self.samples.iter().copied().max().unwrap_or_default() as f64 / 1000.0
    }

    fn average_value(&self) -> f64 {
        if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().sum::<u128>() as f64 / self.samples.len() as f64
        }
    }

    fn maximum_value(&self) -> f64 {
        self.samples.iter().copied().max().unwrap_or_default() as f64
    }
}

impl Default for ProfileCounter {
    fn default() -> Self {
        Self::new()
    }
}

fn is_current_revision(result_revision: u64, current_revision: u64) -> bool {
    result_revision == current_revision
}

fn advance_generation_revision(revision: u64) -> u64 {
    revision.wrapping_add(1)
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
        let bounds = camera_ground_bounds(camera, self.terrain_min_height, self.terrain_max_height);
        let chunk_size = self.active_chunk_config.size as f32;
        let to_chunk = |world: f32| ((world + chunk_size * 0.5) / chunk_size).floor() as i32;
        let margin = self.view_margin_chunks.clamp(0, 8) as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let view_center = camera_ground_center(
            camera,
            (self.terrain_min_height + self.terrain_max_height) * 0.5,
        );
        let center_x = to_chunk(view_center.x);
        let center_z = to_chunk(view_center.y);
        let min_x = (to_chunk(bounds.min.x) - margin).max(center_x - max_radius);
        let max_x = (to_chunk(bounds.max.x) + margin).min(center_x + max_radius);
        let min_z = (to_chunk(bounds.min.y) - margin).max(center_z - max_radius);
        let max_z = (to_chunk(bounds.max.y) + margin).min(center_z + max_radius);
        let mut required = HashSet::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                required.insert(self.key(x, z));
            }
        }
        required
    }

    fn visible_chunks(&self, camera: &Gd<Camera3D>) -> HashSet<ChunkKey> {
        let bounds = camera_ground_bounds(camera, self.terrain_min_height, self.terrain_max_height);
        let chunk_size = self.active_chunk_config.size as f32;
        let to_chunk = |world: f32| ((world + chunk_size * 0.5) / chunk_size).floor() as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let view_center = camera_ground_center(
            camera,
            (self.terrain_min_height + self.terrain_max_height) * 0.5,
        );
        let center_x = to_chunk(view_center.x);
        let center_z = to_chunk(view_center.y);
        let min_x = to_chunk(bounds.min.x).max(center_x - max_radius);
        let max_x = to_chunk(bounds.max.x).min(center_x + max_radius);
        let min_z = to_chunk(bounds.min.y).max(center_z - max_radius);
        let max_z = to_chunk(bounds.max.y).min(center_z + max_radius);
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
            let discarded = workers.retain_queued(self.generation_revision, &required_coords);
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
                !self.required.contains(key)
                    && (key.chunk_size_bits != self.active_chunk_config.size.to_bits()
                        || outside_retention)
            })
            .copied()
            .collect();
        for key in obsolete {
            self.remove_loaded_chunk(key);
        }

        self.pending_uploads
            .retain(|(key, _)| self.required.contains(key));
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
            if self.profiling_enabled {
                self.generation_profile.record(result.generation_micros);
                if result.profiled {
                    self.mesh_data_profile.record(result.mesh_data_micros);
                }
            }
            self.observe_height_bounds(result.mesh.min_height, result.mesh.max_height);
            let capacity = self.cache_capacity_chunks.clamp(1, 512) as usize;
            if !cache_completed_mesh(
                &mut self.cache,
                key,
                result.mesh.clone(),
                self.required.contains(&key),
                capacity,
            ) {
                continue;
            }
            self.pending_keys.insert(key);
            self.pending_uploads.push_back((key, result.mesh));
        }

        let settings = self.terrain_settings();
        let mut needed: Vec<_> = self
            .required
            .iter()
            .copied()
            .filter(|key| {
                (!self.loaded.contains_key(key) || self.bootstrap_key == Some(*key))
                    && !self.pending_keys.contains(key)
                    && !self.generating.contains(key)
            })
            .collect();
        let center_height = (self.terrain_min_height + self.terrain_max_height) * 0.5;
        let (camera_x, camera_z) =
            center_chunk(camera, self.active_chunk_config.size as f32, center_height);
        needed.sort_unstable_by_key(|key| {
            let dx = key.coord.x as i64 - camera_x as i64;
            let dz = key.coord.z as i64 - camera_z as i64;
            dx * dx + dz * dz
        });

        for key in needed {
            if let Some(mesh_data) = self.cache.get(key) {
                self.observe_height_bounds(mesh_data.min_height, mesh_data.max_height);
                self.pending_keys.insert(key);
                self.pending_uploads.push_back((key, mesh_data));
                continue;
            }
            let dx = key.coord.x as i64 - camera_x as i64;
            let dz = key.coord.z as i64 - camera_z as i64;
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
            let Some((key, mesh_data)) = self.pending_uploads.pop_front() else {
                break;
            };
            self.pending_keys.remove(&key);
            if !self.required.contains(&key) {
                continue;
            }
            let upload_started = self.profiling_enabled.then(Instant::now);
            self.attach_chunk(key, &mesh_data);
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
        if let Some(started) = update_started {
            let update_micros = started.elapsed().as_micros();
            self.attached_count_profile
                .record(self.attached_chunks_this_frame as u128);
            self.update_stream_profile.record(update_micros);
        }
    }

    fn attach_chunk(&mut self, key: ChunkKey, mesh_data: &MeshData) {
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
        let instance_started = self.profiling_enabled.then(Instant::now);
        let mut instance = MeshInstance3D::new_alloc();
        instance.set_name(format!("Chunk_{}_{}", key.coord.x, key.coord.z).as_str());
        instance.set_mesh(mesh);
        if let Some(material) = &self.terrain_material {
            instance.set_material_override(material);
        }
        instance.set_position(Vector3::new(
            key.coord.x as f32 * self.active_chunk_config.size as f32,
            0.0,
            key.coord.z as f32 * self.active_chunk_config.size as f32,
        ));
        let instance_micros = instance_started
            .map(|started| started.elapsed().as_micros())
            .unwrap_or_default();
        let scene_tree_started = self.profiling_enabled.then(Instant::now);
        self.base_mut().add_child(&instance);
        let scene_tree_micros = scene_tree_started
            .map(|started| started.elapsed().as_micros())
            .unwrap_or_default();
        self.loaded.insert(key, instance);
        if self.profiling_enabled {
            self.loaded_triangle_counts.insert(key, triangle_count);
            self.total_loaded_triangles += triangle_count;
        }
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
        if let Some(triangle_count) = self.loaded_triangle_counts.remove(&key) {
            self.total_loaded_triangles -= triangle_count;
        }
    }

    fn ensure_loaded_triangle_counts(&mut self) {
        if self.loaded_triangle_counts.len() == self.loaded.len() {
            return;
        }
        self.loaded_triangle_counts.clear();
        self.total_loaded_triangles = 0;
        for (key, instance) in &self.loaded {
            let triangles = instance
                .get_mesh()
                .map(|mesh| mesh.get_faces().len() / 3)
                .unwrap_or_default();
            self.loaded_triangle_counts.insert(*key, triangles);
            self.total_loaded_triangles += triangles;
        }
    }

    fn attach_bootstrap_mesh(&mut self) {
        if self.current_signature() != self.default_signature() {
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

    fn default_signature(&self) -> u64 {
        TerrainSettings::default().signature()
    }

    fn observe_height_bounds(&mut self, minimum: f32, maximum: f32) {
        self.terrain_min_height = self.terrain_min_height.min(minimum);
        self.terrain_max_height = self.terrain_max_height.max(maximum);
    }

    fn reset_height_bounds(&mut self) {
        self.terrain_min_height = 0.06;
        self.terrain_max_height = 2.4;
        if let Some(mesh) = &self.bootstrap_mesh {
            let bounds = mesh.get_aabb();
            self.observe_height_bounds(bounds.position.y, bounds.position.y + bounds.size.y);
        }
    }
}

#[derive(Clone, Copy)]
struct GroundBounds {
    min: Vector2,
    max: Vector2,
}

const FRUSTUM_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 0),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 4),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

fn camera_ground_bounds(camera: &Gd<Camera3D>, min_height: f32, max_height: f32) -> GroundBounds {
    let position = camera.get_global_position();
    let basis = camera.get_global_basis();
    let axes = basis.transposed();
    let right = axes.rows[0];
    let up = axes.rows[1];
    let forward = -axes.rows[2];
    let viewport = camera.get_viewport();
    let (half_width, half_height) = viewport
        .map(|viewport| viewport_dimensions(&viewport, camera.get_size()))
        .unwrap_or((camera.get_size() * 8.0 / 9.0, camera.get_size() * 0.5));
    let mut corners = [Vector3::ZERO; 8];
    let near = camera.get_near();
    let far = camera.get_far();
    let screen_corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for (depth_index, depth) in [near, far].into_iter().enumerate() {
        let center = position + forward * depth;
        for (index, (x, y)) in screen_corners.iter().copied().enumerate() {
            corners[depth_index * 4 + index] =
                center + right * (half_width * x) + up * (half_height * y);
        }
    }

    let fallback = camera_ground_center(camera, (min_height + max_height) * 0.5);
    frustum_ground_bounds(&corners, min_height, max_height, fallback)
}

fn frustum_ground_bounds(
    corners: &[Vector3; 8],
    min_height: f32,
    max_height: f32,
    fallback: Vector2,
) -> GroundBounds {
    let mut min = Vector2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Vector2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for terrain_height in [min_height, max_height] {
        for (start, end) in FRUSTUM_EDGES {
            let first = corners[start];
            let second = corners[end];
            let first_delta = first.y - terrain_height;
            let second_delta = second.y - terrain_height;
            if first_delta == 0.0 {
                include_ground_point(first, &mut min, &mut max);
            }
            if second_delta == 0.0 {
                include_ground_point(second, &mut min, &mut max);
            }
            if (first_delta < 0.0 && second_delta > 0.0)
                || (first_delta > 0.0 && second_delta < 0.0)
            {
                let amount = first_delta / (first_delta - second_delta);
                include_ground_point(first + (second - first) * amount, &mut min, &mut max);
            }
        }
    }
    if !min.x.is_finite() {
        min = fallback;
        max = fallback;
    }
    GroundBounds { min, max }
}

fn include_ground_point(point: Vector3, min: &mut Vector2, max: &mut Vector2) {
    min.x = min.x.min(point.x);
    min.y = min.y.min(point.z);
    max.x = max.x.max(point.x);
    max.y = max.y.max(point.z);
}

fn camera_ground_center(camera: &Gd<Camera3D>, terrain_height: f32) -> Vector2 {
    let position = camera.get_global_position();
    let forward = -camera.get_global_basis().transposed().rows[2];
    let distance = if forward.y.abs() > f32::EPSILON {
        ((terrain_height - position.y) / forward.y).clamp(camera.get_near(), camera.get_far())
    } else {
        camera.get_near()
    };
    let point = position + forward * distance;
    Vector2::new(point.x, point.z)
}

fn viewport_dimensions(viewport: &Viewport, size: f32) -> (f32, f32) {
    let visible = viewport.get_visible_rect();
    let aspect = if visible.size.y > 0.0 {
        visible.size.x / visible.size.y
    } else {
        16.0 / 9.0
    };
    (size * aspect * 0.5, size * 0.5)
}

fn center_chunk(camera: &Gd<Camera3D>, chunk_size: f32, terrain_height: f32) -> (i32, i32) {
    let center = camera_ground_center(camera, terrain_height);
    (
        ((center.x + chunk_size * 0.5) / chunk_size).floor() as i32,
        ((center.y + chunk_size * 0.5) / chunk_size).floor() as i32,
    )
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
            loaded: HashMap::new(),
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
            self.bootstrap_key = None;
            self.fill_started = None;
            self.reset_height_bounds();
            if !same_chunk_size {
                for (_, mut chunk) in self.loaded.drain() {
                    chunk.queue_free();
                }
                self.loaded_triangle_counts.clear();
                self.total_loaded_triangles = 0;
            }
        }
        if let Some(camera) = self.camera() {
            if self.profiling_enabled {
                self.ensure_loaded_triangle_counts();
            } else if !self.loaded_triangle_counts.is_empty() {
                self.loaded_triangle_counts.clear();
                self.total_loaded_triangles = 0;
            }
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
    use super::{
        ChunkCoordKey, ChunkKey, MeshCache, PROFILE_WINDOW_SAMPLES, ProfileCounter,
        advance_generation_revision, cache_completed_mesh, frustum_ground_bounds,
        is_current_revision,
    };
    use crate::terrain::mesh::MeshData;
    use godot::prelude::{Vector2, Vector3};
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
    fn ground_bounds_include_intersections_at_the_far_frustum_face() {
        let corners = [
            Vector3::new(-1.0, 1.0, 1.0),
            Vector3::new(1.0, 1.0, 1.0),
            Vector3::new(1.0, 1.0, 3.0),
            Vector3::new(-1.0, 1.0, 3.0),
            Vector3::new(-3.0, -1.0, 7.0),
            Vector3::new(3.0, -1.0, 7.0),
            Vector3::new(3.0, -1.0, 9.0),
            Vector3::new(-3.0, -1.0, 9.0),
        ];

        let bounds = frustum_ground_bounds(&corners, 0.0, 0.0, Vector2::ZERO);

        assert_eq!(bounds.min, Vector2::new(-2.0, 4.0));
        assert_eq!(bounds.max, Vector2::new(2.0, 6.0));
    }
}
