use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::terrain::generation::StageTimings;
use crate::terrain::streaming::manager::jobs::ChunkWorkers;
use crate::terrain::water::pond_mesh::PondMeshData;
use crate::terrain::workers::{ChunkCoord, GenerationJob, GenerationResult};

/// A stub worker pool for testing.
///
/// Configurable:
/// - `submit_ok`: whether `try_submit` returns true or false
/// - `scripted_results`: results to return from `drain_results` (in order)
/// Records all submitted jobs for inspection.
#[derive(Default)]
pub struct StubWorkers {
    submit_ok: bool,
    scripted_results: Mutex<Vec<GenerationResult>>,
    submitted_jobs: Mutex<Vec<GenerationJob>>,
}

impl StubWorkers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_submit_ok(mut self, ok: bool) -> Self {
        self.submit_ok = ok;
        self
    }

    pub fn with_scripted_result(self, result: GenerationResult) -> Self {
        self.scripted_results.lock().unwrap().push(result);
        self
    }

    pub fn submitted_jobs(&self) -> Vec<GenerationJob> {
        self.submitted_jobs.lock().unwrap().clone()
    }
}

impl ChunkWorkers for StubWorkers {
    fn try_submit(&self, job: GenerationJob) -> bool {
        self.submitted_jobs.lock().unwrap().push(job);
        self.submit_ok
    }

    fn drain_results(&self) -> Vec<GenerationResult> {
        self.scripted_results.lock().unwrap().drain(..).collect()
    }

    fn retain_queued(
        &self,
        _revision: u64,
        _required: &HashSet<(i32, i32)>,
        _center: ChunkCoord,
    ) -> Vec<GenerationJob> {
        Vec::new()
    }

    fn queue_stats(&self) -> (usize, usize) {
        (0, 0)
    }
}

/// Create a test GenerationResult for a full job.
pub fn full_result(
    seed: u32,
    x: i32,
    z: i32,
    revision: u64,
    pond_data: Option<PondMeshData>,
) -> GenerationResult {
    GenerationResult {
        seed,
        coord: ChunkCoord { x, z },
        revision,
        generation_micros: 0,
        mesh_data_micros: 0,
        pond_micros: 0,
        profiled: false,
        pond_only: false,
        resolution: 128,
        mesh: Some(Arc::new(test_mesh())),
        pond_mesh_data: pond_data,
        shadow_trees: None,
    }
}

/// Create a test GenerationResult for a pond-only job.
pub fn pond_only_result(
    seed: u32,
    x: i32,
    z: i32,
    revision: u64,
    pond_data: Option<PondMeshData>,
) -> GenerationResult {
    GenerationResult {
        seed,
        coord: ChunkCoord { x, z },
        revision,
        generation_micros: 0,
        mesh_data_micros: 0,
        pond_micros: 0,
        profiled: false,
        pond_only: true,
        resolution: 128,
        mesh: None,
        pond_mesh_data: pond_data,
        shadow_trees: None,
    }
}

/// Create a test GenerationResult for a failed full job.
pub fn failed_result(seed: u32, x: i32, z: i32, revision: u64) -> GenerationResult {
    GenerationResult {
        seed,
        coord: ChunkCoord { x, z },
        revision,
        generation_micros: 0,
        mesh_data_micros: 0,
        pond_micros: 0,
        profiled: false,
        pond_only: false,
        resolution: 128,
        mesh: None,
        pond_mesh_data: None,
        shadow_trees: None,
    }
}

fn test_mesh() -> crate::terrain::mesh::MeshData {
    crate::terrain::mesh::MeshData {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        appearance: Vec::new(),
        uv2: Vec::new(),
        indices: Arc::new(Vec::new()),
        min_height: 0.0,
        max_height: 0.0,
        trees: Vec::new(),
        tree_placement_micros: 0,
        tree_candidates: 0,
        tree_rejected_density_bound: 0,
        tree_rejected_patch_bound: 0,
        tree_rejected_full_density: 0,
        tree_rejected_probability: 0,
        tree_rejected_underwater: 0,
        tree_rejected_slope: 0,
        tree_accepted: 0,
        tree_patch_noise_evals: 0,
        tree_clearing_noise_evals: 0,
        mesh_packing_micros: 0,
        stage_timings: StageTimings::default(),
    }
}

/// Make a test ChunkKey.
pub fn make_key(x: i32, z: i32) -> crate::terrain::streaming::cache::ChunkKey {
    crate::terrain::streaming::cache::ChunkKey {
        seed: 42,
        coord: crate::terrain::streaming::cache::ChunkCoordKey { x, z },
        settings: 9,
        chunk_size_bits: 32.0_f64.to_bits(),
        chunk_resolution: 128,
        skirt_depth_bits: 0.0_f32.to_bits(),
    }
}

/// Make a test PondMeshData with vertices.
pub fn pond_with_vertices() -> PondMeshData {
    PondMeshData {
        vertices: vec![[0.0; 3], [1.0; 3], [2.0; 3]],
        colors: vec![[0.0; 4], [0.0; 4], [0.0; 4]],
        indices: vec![0, 1, 2],
        uvs: vec![[0.0, 1.0], [1.0, 1.0], [0.5, 1.0]],
        water_level: 0.0,
        far_pond: false,
    }
}

/// Make an empty PondMeshData.
pub fn pond_empty() -> PondMeshData {
    PondMeshData {
        vertices: Vec::new(),
        colors: Vec::new(),
        indices: Vec::new(),
        uvs: Vec::new(),
        water_level: 0.0,
        far_pond: false,
    }
}
