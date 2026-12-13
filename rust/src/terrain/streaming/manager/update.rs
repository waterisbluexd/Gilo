use godot::classes::Camera3D;
use godot::prelude::*;
use std::time::Instant;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::noise::ValueNoise2;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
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

        self.required = self.required_chunks(camera);
        let visible = self
            .profiling_enabled
            .then(|| self.visible_chunks(camera));

        let center_height = (self.terrain_min_height + self.terrain_max_height) * 0.5;
        let (camera_x, camera_z) = self.camera_center(camera, center_height);
        let revision = self.generation_revision;

        self.prune_obsolete(camera_x, camera_z);
        self.drain_and_apply_results(revision);
        self.schedule_jobs(camera_x, camera_z, revision, settings);
        self.upload_pending(settings);

        let visible_ref = visible.as_ref();
        self.finish_profiling(update_started, visible_ref);
    }

    /// Step 1: discard obsolete queued jobs, remove obsolete loaded chunks,
    /// trim queues to required set.
    fn prune_obsolete(&mut self, camera_x: i32, camera_z: i32) {
        let _ = (camera_x, camera_z);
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

        let required_set: std::collections::HashSet<ChunkKey> =
            self.required.iter().copied().collect();
        let obsolete = self.find_obsolete(camera_x, camera_z);
        for key in obsolete {
            self.remove_loaded_chunk(key);
        }

        self.state.prune_required(&required_set);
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
        let mut needed: Vec<ChunkKey> = self
            .required
            .iter()
            .copied()
            .filter(|key| {
                (!self.loaded.contains_key(key) || self.bootstrap_key == Some(*key))
                    && !self.state.is_pending(key)
                    && !self.state.is_generating(key)
                    && !self.state.is_failed(key)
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
                if self.state.has_ponds.get(&key) == Some(&false) {
                    self.state.queue_upload(key, mesh_data, None);
                    continue;
                }

                // Submit a pond-only worker job to obtain pond mesh data
                // asynchronously, since the terrain mesh is already cached.
                let job = self.build_pond_only_job(&key, dx, dz, revision, settings);
                let workers_ref = self.workers.as_deref();
                if let Some(workers) = workers_ref {
                    if Self::submit_job(workers, job, key, &mut self.state) {
                        continue;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }

            let job = self.build_full_job(&key, dx, dz, revision, settings);
            let workers_ref = self.workers.as_deref();
            if let Some(workers) = workers_ref {
                if Self::submit_job(workers, job, key, &mut self.state) {
                    continue;
                } else {
                    break;
                }
            } else {
                break;
            }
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
