use godot::classes::Camera3D;
use godot::prelude::*;
use std::time::Instant;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::noise::ValueNoise2;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::required::RequiredKey;
use crate::terrain::streaming::manager::scheduling::plan_and_submit;
use crate::terrain::workers::ChunkCoord;

impl GiloChunkManager {
    /// Orchestrates one frame of chunk streaming. Called from `process`.
    pub(super) fn update_stream(&mut self, camera: &Gd<Camera3D>, settings: &TerrainSettings) {
        let update_started = self.profiling_enabled.then(Instant::now);
        if self.profiling_enabled {
            self.attached_chunks_this_frame = 0;
        }
        if self.profiling_enabled && self.fill_started.is_none() {
            self.fill_started = Some(Instant::now());
        }

        let center_height = (self.terrain_min_height + self.terrain_max_height) * 0.5;
        let (camera_x, camera_z) = self.camera_center(camera, center_height);
        let revision = self.generation_revision;
        let chunk_size = self.active_chunk_config.size as f32;

        // Compute the throttle key every frame. It captures the frustum bounds,
        // chunk size, revision, settings signature, and height bounds.
        let margin = self.view_margin_chunks.clamp(0, 8) as i32;
        let max_radius = self.max_stream_radius_chunks.clamp(1, 64) as i32;
        let required_key = RequiredKey::compute(
            camera,
            self.terrain_min_height,
            self.terrain_max_height,
            chunk_size,
            margin,
            max_radius,
            revision,
            self.settings_signature,
        );

        // Rebuild required set only when the key changed.
        let required_changed = self.last_required_key != Some(required_key);
        let mut visible: Option<Vec<ChunkKey>> = None;
        if required_changed {
            self.required = self.required_chunks_from_key(camera, &required_key);
            self.last_required_key = Some(required_key);
            self.schedule_dirty = true;

            // Prune obsolete loaded chunks when the required set changes.
            self.prune_obsolete(camera_x, camera_z);

            if self.profiling_enabled {
                let vis = self.visible_chunks(camera);
                self.last_visible = Some(vis.clone());
                visible = Some(vis);
            }
        } else {
            visible = self.last_visible.clone();
        }

        // Always drain results and upload every frame.
        self.drain_and_apply_results(revision);

        // Schedule only when dirty.
        if self.schedule_dirty {
            self.schedule_dirty = false;
            self.schedule_jobs(camera_x, camera_z, revision, settings);
            if self.schedule_dirty {
                // plan_and_submit reported queue_full; keep dirty to retry.
                self.schedule_dirty = true;
            }
        }

        self.upload_pending(settings);

        // Evaluate fill-timer completion on every frame, using the visible
        // list cached from the last required-set rebuild.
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

        self.finish_profiling(update_started);
    }

    /// Build the required set from a precomputed RequiredKey.
    fn required_chunks_from_key(
        &self,
        camera: &Gd<Camera3D>,
        key: &RequiredKey,
    ) -> std::collections::HashSet<ChunkKey> {
        let mut required = std::collections::HashSet::new();
        for z in key.min_z..=key.max_z {
            for x in key.min_x..=key.max_x {
                required.insert(self.key(x, z));
            }
        }
        required
    }

    /// Step 1: discard obsolete queued jobs, remove obsolete loaded chunks,
    /// trim queues to required set.
    fn prune_obsolete(&mut self, _camera_x: i32, _camera_z: i32) {
        if let Some(workers) = self.workers.as_deref() {
            let required_coords: std::collections::HashSet<_> = self
                .required
                .iter()
                .map(|key| (key.coord.x, key.coord.z))
                .collect();
            let discarded = workers.retain_queued(
                self.generation_revision,
                &required_coords,
                ChunkCoord {
                    x: _camera_x,
                    z: _camera_z,
                },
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
        let mut any_applied = false;
        for result in received {
            self.handle_result(result, revision);
            any_applied = true;
        }
        if any_applied {
            self.schedule_dirty = true;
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
        let job_factory: &dyn Fn(
            &ChunkKey,
            i64,
            i64,
            u64,
            &TerrainSettings,
            bool,
        ) -> crate::terrain::workers::GenerationJob =
            &|key, dx, dz, rev, settings, pond_only| crate::terrain::workers::GenerationJob {
                seed: key.seed,
                coord: crate::terrain::workers::ChunkCoord {
                    x: key.coord.x,
                    z: key.coord.z,
                },
                settings: settings.clone(),
                chunk_config: active_chunk_config,
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: profiling_enabled,
                pond_only,
            };

        let workers: &dyn crate::terrain::streaming::manager::jobs::ChunkWorkers =
            match self.workers.as_deref() {
                Some(w) => w,
                None => return,
            };

        let summary = plan_and_submit(
            crate::terrain::streaming::manager::scheduling::ScheduleContext {
                state: &mut self.state,
                cache: &mut self.cache,
                loaded,
                required: &self.required,
                camera_chunk: (camera_x, camera_z),
                workers,
                settings,
                revision,
                job_factory: &job_factory,
            },
        );

        if summary.queue_full {
            self.schedule_dirty = true;
        }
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
            // Popping an upload dirties scheduling so the next frame can
            // consider newly-freed chunks.
            self.schedule_dirty = true;
        }
    }

    /// Step 5: record profiling metrics and check invariants.
    fn finish_profiling(&mut self, update_started: Option<Instant>) {
        if let Some(started) = update_started {
            let update_micros = started.elapsed().as_micros();
            self.attached_count_profile
                .record(self.attached_chunks_this_frame as u128);
            self.update_stream_profile.record(update_micros);
        }

        debug_assert!(
            self.state.check_invariants(
                &self.cache.keys().collect(),
                &self.loaded.keys().copied().collect(),
            ),
            "pending_keys contains keys not present in pending_uploads, \
             or pending_keys and generating overlap"
        );
    }
}
