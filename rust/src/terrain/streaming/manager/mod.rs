use std::collections::{HashMap, HashSet};
use std::time::Instant;

use godot::classes::{
    ArrayMesh, Engine, Material, Mesh, MeshInstance3D, MultiMeshInstance3D, Node3D,
};
use godot::prelude::*;

use crate::terrain::biomes::biome_resource::GiloTerrainConfig;
use crate::terrain::generator::ChunkConfig;
use crate::terrain::streaming::cache::{ChunkKey, MeshCache};
use crate::terrain::streaming::profiling::ProfileCounter;

pub mod attach;
pub mod jobs;
pub mod required;
pub mod results;
pub mod results_free;
pub mod scheduling;
pub mod settings;
pub mod state;
pub mod update;

#[cfg(test)]
mod tests;

pub use required::RequiredKey;
pub use state::StreamState;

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
    #[export]
    oak_tree_material: Option<Gd<Material>>,
    #[export]
    pine_tree_material: Option<Gd<Material>>,
    #[export]
    third_tree_material: Option<Gd<Material>>,
    tree_variant_materials: Vec<Option<Gd<Material>>>,
    tree_silhouette_meshes: Vec<Option<Gd<ArrayMesh>>>,
    cached_quad_mesh: Option<Gd<Mesh>>,
    default_pond_material: Option<Gd<Material>>,
    fallback_material: Option<Gd<Material>>,
    #[export]
    bootstrap_mesh: Option<Gd<Mesh>>,
    #[export]
    /// Performance preset: 0=Low, 1=Medium, 2=High, 3=Custom.
    performance_preset: i64,
    #[export]
    /// Number of worker threads for terrain generation.
    /// 0 = auto (max(2, logical_cpus / 2)); otherwise explicit (1 to 16).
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
    /// Enable LOD resolution based on camera zoom.
    lod_enabled: bool,
    #[export]
    /// Target pixel spacing between adjacent vertices (lower = higher res).
    lod_target_spacing_px: f64,
    #[export]
    /// Minimum LOD resolution (power of two).
    lod_min_resolution: i64,
    #[export]
    /// Hysteresis band to prevent flapping around LOD thresholds.
    lod_hysteresis: f64,
    #[export]
    /// Vertical skirt depth added to chunk edges to hide LOD seams.
    lod_skirt_depth: f64,
    #[export]
    /// Maximum required chunks (0 = unlimited). If > 0, keep nearest N to centre.
    max_required_chunks: i64,
    #[export]
    config: Option<Gd<GiloTerrainConfig>>,
    #[export]
    profiling_enabled: bool,
    #[export]
    /// Enable GPU compute shader for terrain height generation (experimental).
    /// When OFF, CPU generation is used.
    gpu_terrain: bool,
    workers: Option<Box<dyn jobs::ChunkWorkers>>,
    settings_signature: u64,
    generation_revision: u64,
    active_seed: u32,
    active_chunk_config: ChunkConfig,
    required: HashSet<ChunkKey>,
    state: StreamState,
    loaded: HashMap<ChunkKey, Gd<MeshInstance3D>>,
    loaded_ponds: HashMap<ChunkKey, Gd<MeshInstance3D>>,
    /// One entry per tree type (oak / pine / third) per chunk.
    loaded_trees: HashMap<ChunkKey, Vec<Gd<MultiMeshInstance3D>>>,
    loaded_triangle_counts: HashMap<ChunkKey, usize>,
    total_loaded_triangles: usize,
    trees_generated: u64,
    trees_attached: u64,
    discarded_jobs: u64,
    trees_visible: u64,
    trees_rendered: u64,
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
    tree_forest_density_profile: ProfileCounter,
    tree_patch_noise_profile: ProfileCounter,
    tree_biome_field_profile: ProfileCounter,
    tree_placement_prob_profile: ProfileCounter,
    tree_terrain_height_profile: ProfileCounter,
    tree_variant_scale_profile: ProfileCounter,
    tree_loop_total_profile: ProfileCounter,
    tree_hashing_early_reject_profile: ProfileCounter,
    tree_unaccounted_profile: ProfileCounter,
    tree_candidates_count: ProfileCounter,
    tree_accepted_count: ProfileCounter,
    tree_underwater_rejected_count: ProfileCounter,
    generation_height_profile: ProfileCounter,
    generation_normals_profile: ProfileCounter,
    generation_curvature_profile: ProfileCounter,
    generation_shadow_profile: ProfileCounter,
    generation_tree_placement_profile: ProfileCounter,
    generation_tree_shadow_profile: ProfileCounter,
    generation_surface_profile: ProfileCounter,
    generation_pond_profile: ProfileCounter,
    attached_count_profile: ProfileCounter,
    attached_chunks_this_frame: usize,
    fill_started: Option<Instant>,
    last_fill_micros: u128,
    // Throttle key: reuse the required set when the frustum bounds,
    // settings, revision, chunk size, or LOD resolution are unchanged.
    last_required_key: Option<RequiredKey>,
    // Cached visible chunk list from the last required-set rebuild, used to
    // evaluate fill-timer completion on throttled frames.
    last_visible: Option<Vec<ChunkKey>>,
    // Set when the required set was rebuilt, a result was applied,
    // an upload was popped, or plan_and_submit reported queue_full last time.
    schedule_dirty: bool,
    // Current LOD resolution computed from camera zoom.
    lod_resolution: usize,
}

#[godot_api]
impl INode3D for GiloChunkManager {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            base,
            seed: 42,
            chunk_size: crate::terrain::generator::DEFAULT_CHUNK_SIZE,
            chunk_resolution: crate::terrain::generator::DEFAULT_CHUNK_RESOLUTION as i64,
            camera_path: NodePath::default(),
            terrain_material: None,
            pond_water_material: None,
            oak_tree_material: None,
            pine_tree_material: None,
            third_tree_material: None,
            tree_variant_materials: Vec::new(),
            tree_silhouette_meshes: Vec::new(),
            cached_quad_mesh: None,
            default_pond_material: None,
            fallback_material: None,
            bootstrap_mesh: None,
            performance_preset: 0,
            worker_count: 0,
            max_uploads_per_frame: 2,
            cache_capacity_chunks: 64,
            view_margin_chunks: 1,
            max_stream_radius_chunks: 48,
            // Enable LOD resolution based on camera zoom.
            lod_enabled: true,
            // Target pixel spacing between adjacent vertices (lower = higher res).
            lod_target_spacing_px: 16.0,
            // Minimum LOD resolution (power of two). Not directly used by
            // lod_resolution (which derives base_res/4 from base_res), kept
            // for API compatibility.
            lod_min_resolution: 32,
            // Hysteresis band to prevent flapping around LOD thresholds.
            lod_hysteresis: 0.12,
            // Vertical skirt depth added to chunk edges to hide LOD seams.
            lod_skirt_depth: 1.5,
            // Maximum required chunks (0 = unlimited).
            max_required_chunks: 0,
            config: None,
            profiling_enabled: false,
            gpu_terrain: false,
            workers: None,
            settings_signature: 0,
            generation_revision: 0,
            active_seed: 42,
            active_chunk_config: ChunkConfig::default(),
            required: HashSet::new(),
            state: StreamState::new(),
            loaded: HashMap::new(),
            loaded_ponds: HashMap::new(),
            loaded_trees: HashMap::new(),
            loaded_triangle_counts: HashMap::new(),
            total_loaded_triangles: 0,
            trees_generated: 0,
            trees_attached: 0,
            discarded_jobs: 0,
            trees_visible: 0,
            trees_rendered: 0,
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
            tree_forest_density_profile: ProfileCounter::default(),
            tree_patch_noise_profile: ProfileCounter::default(),
            tree_biome_field_profile: ProfileCounter::default(),
            tree_placement_prob_profile: ProfileCounter::default(),
            tree_terrain_height_profile: ProfileCounter::default(),
            tree_variant_scale_profile: ProfileCounter::default(),
            tree_loop_total_profile: ProfileCounter::default(),
            tree_hashing_early_reject_profile: ProfileCounter::default(),
            tree_unaccounted_profile: ProfileCounter::default(),
            tree_candidates_count: ProfileCounter::default(),
            tree_accepted_count: ProfileCounter::default(),
            tree_underwater_rejected_count: ProfileCounter::default(),
            generation_height_profile: ProfileCounter::default(),
            generation_normals_profile: ProfileCounter::default(),
            generation_curvature_profile: ProfileCounter::default(),
            generation_shadow_profile: ProfileCounter::default(),
            generation_tree_placement_profile: ProfileCounter::default(),
            generation_tree_shadow_profile: ProfileCounter::default(),
            generation_surface_profile: ProfileCounter::default(),
            generation_pond_profile: ProfileCounter::default(),
            attached_count_profile: ProfileCounter::default(),
            attached_chunks_this_frame: 0,
            fill_started: None,
            last_fill_micros: 0,
            last_required_key: None,
            last_visible: None,
            schedule_dirty: true,
            lod_resolution: crate::terrain::generator::DEFAULT_CHUNK_RESOLUTION,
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
        let available = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let resolved_worker_count =
            crate::terrain::workers::resolve_worker_count(self.worker_count, available);
        godot_print!(
            "GiloChunkManager: using {} worker threads (logical CPUs: {}, requested: {})",
            resolved_worker_count,
            available,
            self.worker_count
        );
        self.workers = Some(Box::new(crate::terrain::workers::WorkerPool::new(
            resolved_worker_count,
        )));
        self.default_pond_material =
            Some(crate::terrain::water::pond_mesh::create_water_material().upcast());
        self.sync_tree_variant_materials();
        self.sync_tree_silhouette_meshes();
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
            self.apply_settings_change(same_chunk_size);
        }
        if let Some(camera) = self.camera() {
            let settings = self.terrain_settings();
            self.update_stream(&camera, &settings);
        }
    }
}

#[godot_api]
impl GiloChunkManager {
    #[func]
    pub fn get_terrain_min_height(&self) -> f32 {
        self.terrain_min_height
    }

    #[func]
    pub fn get_terrain_max_height(&self) -> f32 {
        self.terrain_max_height
    }

    #[func]
    pub fn get_streaming_stats(&self) -> Dictionary<StringName, Variant> {
        let mut stats = Dictionary::new();
        if !self.profiling_enabled {
            return stats;
        }
        let (queued, generating) = self
            .workers
            .as_deref()
            .map(|w| w.queue_stats())
            .unwrap_or_default();
        let available = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let resolved_worker_count =
            crate::terrain::workers::resolve_worker_count(self.worker_count, available);
        stats.set("worker_count", &(resolved_worker_count as i64).to_variant());
        stats.set(
            "queue_capacity",
            &(crate::terrain::workers::MAX_QUEUED_JOBS as i64).to_variant(),
        );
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
            "trees_generated",
            &(self.trees_generated as i64).to_variant(),
        );
        stats.set("trees_attached", &(self.trees_attached as i64).to_variant());
        stats.set("trees_visible", &(self.trees_visible as i64).to_variant());
        stats.set("trees_rendered", &(self.trees_rendered as i64).to_variant());
        stats.set(
            "tree_forest_density_average_ms",
            &(self.tree_forest_density_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_patch_noise_average_ms",
            &(self.tree_patch_noise_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_biome_field_average_ms",
            &(self.tree_biome_field_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_placement_prob_average_ms",
            &(self.tree_placement_prob_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_terrain_height_average_ms",
            &(self.tree_terrain_height_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_variant_scale_average_ms",
            &(self.tree_variant_scale_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_loop_total_average_ms",
            &(self.tree_loop_total_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_hashing_early_reject_average_ms",
            &(self.tree_hashing_early_reject_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_unaccounted_average_ms",
            &(self.tree_unaccounted_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_candidates_average",
            &(self.tree_candidates_count.average_value()).to_variant(),
        );
        stats.set(
            "tree_accepted_average",
            &(self.tree_accepted_count.average_value()).to_variant(),
        );
        stats.set(
            "tree_underwater_rejected_average",
            &(self.tree_underwater_rejected_count.average_value()).to_variant(),
        );
        stats.set(
            "tree_forest_density_maximum_ms",
            &(self.tree_forest_density_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_patch_noise_maximum_ms",
            &(self.tree_patch_noise_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_biome_field_maximum_ms",
            &(self.tree_biome_field_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_placement_prob_maximum_ms",
            &(self.tree_placement_prob_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_terrain_height_maximum_ms",
            &(self.tree_terrain_height_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_variant_scale_maximum_ms",
            &(self.tree_variant_scale_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_loop_total_average_ms",
            &(self.tree_loop_total_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_loop_total_maximum_ms",
            &(self.tree_loop_total_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_hashing_early_reject_average_ms",
            &(self.tree_hashing_early_reject_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_hashing_early_reject_maximum_ms",
            &(self.tree_hashing_early_reject_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "tree_unaccounted_average_ms",
            &(self.tree_unaccounted_profile.average_millis()).to_variant(),
        );
        stats.set(
            "tree_unaccounted_maximum_ms",
            &(self.tree_unaccounted_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "generation_maximum_ms",
            &(self.generation_profile.maximum_millis()).to_variant(),
        );
        stats.set(
            "mesh_upload_maximum_ms",
            &(self.upload_profile.maximum_millis()).to_variant(),
        );
        stats.set("discarded_jobs", &(self.discarded_jobs as i64).to_variant());
        stats.set(
            "generation_samples",
            &(self.generation_profile.len() as i64).to_variant(),
        );
        let queued_now = self
            .workers
            .as_deref()
            .map(|w| w.queue_stats().0)
            .unwrap_or(0) as i64;
        stats.set("queue_samples", &queued_now.to_variant());
        stats.set(
            "pending_uploads",
            &(self.state.pending_uploads.len() as i64).to_variant(),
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
            "generation_height_average_ms",
            &self.generation_height_profile.average_millis().to_variant(),
        );
        stats.set(
            "generation_height_maximum_ms",
            &self.generation_height_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "generation_normals_average_ms",
            &self
                .generation_normals_profile
                .average_millis()
                .to_variant(),
        );
        stats.set(
            "generation_normals_maximum_ms",
            &self
                .generation_normals_profile
                .maximum_millis()
                .to_variant(),
        );
        stats.set(
            "generation_curvature_average_ms",
            &self
                .generation_curvature_profile
                .average_millis()
                .to_variant(),
        );
        stats.set(
            "generation_curvature_maximum_ms",
            &self
                .generation_curvature_profile
                .maximum_millis()
                .to_variant(),
        );
        stats.set(
            "generation_shadow_average_ms",
            &self.generation_shadow_profile.average_millis().to_variant(),
        );
        stats.set(
            "generation_shadow_maximum_ms",
            &self.generation_shadow_profile.maximum_millis().to_variant(),
        );
        stats.set(
            "generation_tree_placement_average_ms",
            &self
                .generation_tree_placement_profile
                .average_millis()
                .to_variant(),
        );
        stats.set(
            "generation_tree_placement_maximum_ms",
            &self
                .generation_tree_placement_profile
                .maximum_millis()
                .to_variant(),
        );
        stats.set(
            "generation_tree_shadow_average_ms",
            &self
                .generation_tree_shadow_profile
                .average_millis()
                .to_variant(),
        );
        stats.set(
            "generation_tree_shadow_maximum_ms",
            &self
                .generation_tree_shadow_profile
                .maximum_millis()
                .to_variant(),
        );
        stats.set(
            "generation_surface_average_ms",
            &self
                .generation_surface_profile
                .average_millis()
                .to_variant(),
        );
        stats.set(
            "generation_surface_maximum_ms",
            &self
                .generation_surface_profile
                .maximum_millis()
                .to_variant(),
        );
        stats.set(
            "generation_pond_average_ms",
            &self.generation_pond_profile.average_millis().to_variant(),
        );
        stats.set(
            "generation_pond_maximum_ms",
            &self.generation_pond_profile.maximum_millis().to_variant(),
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
        // LOD panel fields
        stats.set("lod_resolution", &(self.lod_resolution as i64).to_variant());
        let vertex_spacing_world = if self.lod_resolution > 0 {
            self.active_chunk_config.size as f32 / self.lod_resolution as f32
        } else {
            0.0
        };
        stats.set(
            "vertex_spacing_world",
            &(vertex_spacing_world as f64).to_variant(),
        );
        let px_per_unit = self
            .camera()
            .map(|c| {
                let viewport = c.get_viewport();
                let viewport_width_px = viewport
                    .as_ref()
                    .map(|v| v.get_visible_rect().size.x)
                    .unwrap_or(800.0);
                let aspect = viewport
                    .as_ref()
                    .map(|v| {
                        let visible = v.get_visible_rect();
                        if visible.size.y > 0.0 {
                            visible.size.x / visible.size.y
                        } else {
                            16.0 / 9.0
                        }
                    })
                    .unwrap_or(16.0 / 9.0);
                crate::terrain::streaming::lod::px_per_unit(viewport_width_px, c.get_size(), aspect)
            })
            .unwrap_or(1.0);
        stats.set(
            "vertex_spacing_px",
            &(vertex_spacing_world * px_per_unit).to_variant(),
        );
        // Count loaded chunks per resolution
        let mut lod_histogram: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for key in self.loaded.keys() {
            *lod_histogram.entry(key.chunk_resolution).or_insert(0) += 1;
        }
        let mut lod_entries: Vec<(usize, usize)> = lod_histogram.into_iter().collect();
        lod_entries.sort_by_key(|(res, _)| *res);
        for (res, count) in lod_entries {
            stats.set(&format!("lod_chunks_{res}"), &(count as i64).to_variant());
        }

        // Camera zoom (orthographic size in world units).
        let camera_zoom = self.camera().map(|c| c.get_size()).unwrap_or(0.0);
        stats.set("camera_zoom", &(camera_zoom as f64).to_variant());

        // Current LOD level: 1 = high (128), 2 = medium (64), 3 = far (32).
        let lod_level = match self.lod_resolution {
            128 => 1,
            64 => 2,
            32 => 3,
            _ => 0,
        };
        stats.set("lod_level", &(lod_level as i64).to_variant());

        stats
    }
}
