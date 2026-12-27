#![allow(clippy::type_complexity)]

use godot::classes::Camera3D;
use godot::prelude::*;
use std::time::Instant;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::noise::ValueNoise2;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::required::RequiredKey;
use crate::terrain::workers::ChunkCoord;

/// Pure decision: whether scheduling should run this frame.
///
/// All inputs except `required_changed` describe state carried over from
/// previous frames (stored in `schedule_dirty`). The function is pure so it
/// can be unit-tested without Godot.
pub(crate) fn should_schedule(
    dirty: bool,
    required_changed: bool,
    results_applied: bool,
    uploads_popped: bool,
    queue_full_last: bool,
) -> bool {
    dirty || required_changed || results_applied || uploads_popped || queue_full_last
}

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

        // Compute LOD resolution from camera zoom. Exactly three tiers:
        // base_res, base_res/2, base_res/4.
        let lod_resolution = if self.lod_enabled {
            // Horizontal pixels per world unit: viewport width px / visible width units.
            let viewport = camera.get_viewport();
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
            let camera_size = camera.get_size();
            let px_per_unit =
                crate::terrain::streaming::lod::px_per_unit(viewport_width_px, camera_size, aspect);
            crate::terrain::streaming::lod::lod_resolution(
                px_per_unit,
                chunk_size,
                self.active_chunk_config.resolution,
                self.lod_target_spacing_px as f32,
                self.lod_hysteresis as f32,
                Some(self.lod_resolution),
            )
        } else {
            self.active_chunk_config.resolution
        };
        self.lod_resolution = lod_resolution;

        // Compute the throttle key every frame. It captures the frustum bounds,
        // chunk size, revision, settings signature, height bounds, and LOD resolution.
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
            lod_resolution,
            self.max_required_chunks,
        );

        // Rebuild required set only when the key changed.
        let required_changed = self.last_required_key != Some(required_key);
        if required_changed {
            self.required = self.required_chunks(camera, lod_resolution);
            self.last_required_key = Some(required_key);
            self.schedule_dirty = true;

            // Prune obsolete loaded chunks when the required set changes.
            self.prune_obsolete(camera_x, camera_z);

            if self.profiling_enabled {
                self.last_visible = Some(self.visible_chunks(camera, lod_resolution));
            }
        }

        // Always drain results and upload every frame.
        let results_applied = {
            let mut received = Vec::new();
            if let Some(workers) = self.workers.as_deref() {
                received.extend(workers.drain_results());
            }
            let applied = !received.is_empty();
            for result in received {
                self.handle_result(result, revision);
            }
            applied
        };
        if results_applied {
            self.schedule_dirty = true;
        }

        // Schedule only when dirty.
        // schedule_dirty already captures: results_applied (just set above),
        // uploads_popped (set by upload_pending on previous frames), and
        // queue_full_last (set by schedule_jobs when the queue was full).
        let schedule_now = should_schedule(
            self.schedule_dirty,
            required_changed,
            results_applied,
            false, // uploads_popped: captured by schedule_dirty from previous frame
            self.schedule_dirty, // queue_full_last: same as dirty flag
        );
        if schedule_now {
            self.schedule_dirty = false;
            self.schedule_jobs(camera_x, camera_z, revision, settings);
            // If plan_and_submit reported queue_full, it already set schedule_dirty = true.
        }

        self.upload_pending(settings);

        // Evaluate fill-timer completion on every frame, using the visible
        // list cached from the last required-set rebuild (borrowed, not cloned).
        if self.profiling_enabled
            && self.fill_started.is_some()
            && self
                .last_visible
                .as_ref()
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
            self.discarded_jobs = self.discarded_jobs.saturating_add(discarded.len() as u64);
            for job in discarded {
                self.state.generating.remove(&self.key(
                    job.coord.x,
                    job.coord.z,
                    job.chunk_config.resolution,
                ));
            }
        }

        let obsolete = self.find_obsolete();
        for key in obsolete {
            self.remove_loaded_chunk(key);
        }

        self.state.prune_required(&self.required);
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
                chunk_config: crate::terrain::generator::ChunkConfig {
                    size: active_chunk_config.size,
                    resolution: key.chunk_resolution,
                    skirt_depth: self.lod_skirt_depth as f32,
                },
                revision: rev,
                priority: (dx * dx + dz * dz) as u64,
                profile: profiling_enabled,
                pond_only,
                cached_trees: None,
            };

        let workers: &dyn crate::terrain::streaming::manager::jobs::ChunkWorkers =
            match self.workers.as_deref() {
                Some(w) => w,
                None => return,
            };

        let summary = crate::terrain::streaming::manager::scheduling::plan_and_submit(
            crate::terrain::streaming::manager::scheduling::ScheduleContext {
                state: &mut self.state,
                cache: &mut self.cache,
                tree_cache: &mut self.tree_cache,
                tree_cache_capacity: self.tree_cache_capacity_chunks as usize,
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
