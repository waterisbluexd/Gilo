use godot::classes::Camera3D;
use godot::prelude::*;
use std::time::Instant;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::noise::ValueNoise2;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::scheduling::plan_and_submit;
use crate::terrain::workers::ChunkCoord;

impl GiloChunkManager {
    /// Orchestrates one frame of chunk streaming. Called from `process`.
    pub(super) fn update_stream(
        &mut self,
        camera: &Gd<Camera3D>,
        settings: &TerrainSettings,
    ) {
        let update_started = self.profiling_enabled.then(Instant::now);
        if self.profiling_enabled {
            self.attached_chunks_this_frame = 0;
        }
        if self.profiling_enabled && self.fill_started.is_none() {
            self.fill_started = Some(Instant::now());
        }

        let center_height = (self.terrain_min_height + self.terrain_max_height) * 0.5;
        let (camera_x, camera_z) = self.camera_center(camera, center_height);
        let camera_chunk = (camera_x, camera_z);
        let revision = self.generation_revision;
        let signature = self.current_signature();
        let chunk_size = self.active_chunk_config.size;

        // Throttle: skip expensive required/visible/obsolete work when camera
        // chunk, chunk size, generation revision, and settings signature are
        // all unchanged since the last full update. Results, scheduling of
        // already-needed chunks, and uploads still run each frame.
        let should_full_update = self.throttle_camera_chunk != Some(camera_chunk)
            || self.throttle_chunk_size != Some(chunk_size)
            || self.throttle_revision != Some(revision)
            || self.throttle_signature != Some(signature);

        if should_full_update {
            self.required = self.required_chunks(camera);
            let visible = self
                .profiling_enabled
                .then(|| self.visible_chunks(camera));
            let visible_ref = visible.as_ref();

            self.prune_obsolete(camera_x, camera_z);
            self.drain_and_apply_results(revision);
            self.schedule_jobs(camera_x, camera_z, revision, settings);
            self.upload_pending(settings);

            self.throttle_camera_chunk = Some(camera_chunk);
            self.throttle_chunk_size = Some(chunk_size);
            self.throttle_revision = Some(revision);
            self.throttle_signature = Some(signature);

            self.finish_profiling(update_started, visible_ref);
        } else {
            // Throttled frame: still drain results, schedule jobs, and upload.
            let visible_ref: Option<&Vec<ChunkKey>> = None;
            self.drain_and_apply_results(revision);
            self.schedule_jobs(camera_x, camera_z, revision, settings);
            self.upload_pending(settings);

            if let Some(started) = update_started {
                let update_micros = started.elapsed().as_micros();
                self.attached_count_profile
                    .record(self.attached_chunks_this_frame as u128);
                self.update_stream_profile.record(update_micros);
            }
            let _ = visible_ref;
        }
    }

    /// Step 1: discard obsolete queued jobs, remove obsolete loaded chunks,
    /// trim queues to required set.
    fn prune_obsolete(&mut self, camera_x: i32, camera_z: i32) {
        if let Some(workers) = self.workers.as_deref() {
            let required_coords: std::collections::HashSet<_> = self
                .required
                .iter()
                .map(|key| (key.coord.x, key.coord.z))
                .collect();
            let discarded = workers.retain_queued(
                self.generation_revision,
                &required_coords,
                ChunkCoord { x: camera_x, z: camera_z },
            );
            for job in discarded {
                self.state
                    .generating
                    .remove(&self.key(job.coord.x, job.coord.z));
            }
        }

        let obsolete = self.find_obsolete();
        for key in obsolete {
            self.remove_loaded_chunk(key);
        }

        self.state.prune_required(&self.required);
    }

    /// Step 2: drain results from workers and apply them to state/cache/uploads.
    fn drain_and_apply_results(&mut self, revision: u64) {
        let mut received = Vec::new();
        if let Some(workers) = self.workers.as_deref() {
            received.extend(workers.drain_results());
        }
        for result in received {
            self.handle_result(result, revision);
        }
    }

    /// Step 3: schedule generation/upload jobs for needed chunks.
    fn schedule_jobs(
        &mut self,
        camera_x: i32,
        camera_z: i32,
        revision: u64,
        settings: &TerrainSettings,
    ) {
        let loaded: &dyn Fn(&ChunkKey) -> bool = &|key| self.loaded.contains_key(key);
        let active_chunk_config = self.active_chunk_config;
        let profiling_enabled = self.profiling_enabled;
        let job_factory: &dyn Fn(&ChunkKey, i64, i64, u64, &TerrainSettings, bool) -> crate::terrain::workers::GenerationJob =
            &|key, dx, dz, rev, settings, pond_only| {
                crate::terrain::workers::GenerationJob {
                    seed: key.seed,
                    coord: crate::terrain::workers::ChunkCoord { x: key.coord.x, z: key.coord.z },
                    settings: settings.clone(),
                    chunk_config: active_chunk_config,
                    revision: rev,
                    priority: (dx * dx + dz * dz) as u64,
                    profile: profiling_enabled,
                    pond_only,
                }
            };

        let workers: &dyn crate::terrain::streaming::manager::jobs::ChunkWorkers =
            match self.workers.as_deref() {
                Some(w) => w,
                None => return,
            };

        let _summary = plan_and_submit(
            &mut self.state,
            &mut self.cache,
            loaded,
            &self.required,
            (camera_x, camera_z),
            workers,
            settings,
            revision,
            &job_factory,
        );
    }

    /// Step 4: upload pending chunks (up to budget) to the scene tree.
    fn upload_pending(&mut self, settings: &TerrainSettings) {
        let upload_budget = self.max_uploads_per_frame.clamp(1, 16) as usize;
        for _ in 0..upload_budget {
            let Some((key, mesh_data, pond_data)) = self.state.pop_upload() else {
                break;
            };
            if !self.required.contains(&key) {
                continue;
            }
            let upload_started = self.profiling_enabled.then(Instant::now);
            let noise = ValueNoise2::new(self.seed as u32);
            self.attach_chunk(key, &mesh_data, pond_data.as_ref(), &noise, settings);
            if let Some(started) = upload_started {
                self.upload_profile.record(started.elapsed().as_micros());
                self.attached_chunks_this_frame += 1;
            }
        }
    }

    /// Step 5: finish profiling and check invariants.
    fn finish_profiling(
        &mut self,
        update_started: Option<Instant>,
        visible: Option<&Vec<ChunkKey>>,
    ) {
        if self.profiling_enabled
            && self.fill_started.is_some()
            && visible
                .map(|chunks| chunks.iter().all(|key| self.loaded.contains_key(key)))
                .unwrap_or(false)
        {
            self.last_fill_micros = self
                .fill_started
                .take()
                .expect("checked fill timer")
                .elapsed()
                .as_micros();
        }

        // Update state bounds before invariant check.
        self.state
            .set_cache_capacity(self.cache_capacity_chunks.clamp(1, 512) as usize);
        self.state.set_loaded_count(self.loaded.len());

        debug_assert!(
            self.state.check_invariants(),
            "pending_keys contains keys not present in pending_uploads, \
             or pending_keys and generating overlap"
        );

        if let Some(started) = update_started {
            let update_micros = started.elapsed().as_micros();
            self.attached_count_profile
                .record(self.attached_chunks_this_frame as u128);
            self.update_stream_profile.record(update_micros);
        }
    }
}
