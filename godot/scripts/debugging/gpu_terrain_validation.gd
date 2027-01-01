extends Node3D

@export var seed: int = 42
@export var chunk_x: int = 0
@export var chunk_z: int = 0
@export var run_all_tests: bool = true
@export var run_benchmark: bool = false

var gpu_test: GpuTerrainTest
var rendering_device: RenderingDevice

const TOLERANCE := 0.001

var height_stats := new_stats()
var curvature_stats := new_stats()
var curvature_edge_stats := new_stats()

var TEST_CASES = [
	["FlatMeadow default (0,0)", 42, 0, 0, 0, true, 128],
	["FlatMeadow negative (-1,-1)", 42, -1, -1, 0, true, 128],
	["FlatMeadow far (500,500)", 42, 500, 500, 0, true, 128],
	["FlatMeadow far neg (-500,-500)", 42, -500, -500, 0, true, 128],
	["FlatMeadow adjacent (9,0)", 42, 9, 0, 0, true, 128],
	["FlatMeadow adjacent (10,0)", 42, 10, 0, 0, true, 128],
	["FlatMeadow adjacent (11,0)", 42, 11, 0, 0, true, 128],
	["FlatMeadow adjacent (0,9)", 42, 0, 9, 0, true, 128],
	["FlatMeadow adjacent (0,10)", 42, 0, 10, 0, true, 128],
	["FlatMeadow adjacent (0,11)", 42, 0, 11, 0, true, 128],
	["FlatMeadow seed 1 (0,0)", 1, 0, 0, 0, true, 128],
	["FlatMeadow seed 12345 (0,0)", 12345, 0, 0, 0, true, 128],
	["FlatMeadow seed 99999 (0,0)", 99999, 0, 0, 0, true, 128],
	["FlatMeadow seed 1 far (100,100)", 1, 100, 100, 0, true, 128],
	["FlatMeadow seed 99999 far (-500,500)", 99999, -500, 500, 0, true, 128],
	["FlatMeadow no ponds (0,0)", 42, 0, 0, 0, false, 128],
	["FlatMeadow no ponds far (500,500)", 42, 500, 500, 0, false, 128],
	["RollingHills default (0,0)", 42, 0, 0, 1, true, 128],
	["RollingHills negative (-1,-1)", 42, -1, -1, 1, true, 128],
	["RollingHills far (500,500)", 42, 500, 500, 1, true, 128],
	["RollingHills no ponds (0,0)", 42, 0, 0, 1, false, 128],
	["RollingHills seed 1 (0,0)", 1, 0, 0, 1, true, 128],
	["Blended default (0,0)", 42, 0, 0, 2, true, 128],
	["Blended negative (-1,-1)", 42, -1, -1, 2, true, 128],
	["Blended far (500,500)", 42, 500, 500, 2, true, 128],
	["Blended no ponds (0,0)", 42, 0, 0, 2, false, 128],
	["Blended seed 12345 (0,0)", 12345, 0, 0, 2, true, 128],
	# 64x64 gameplay resolution tests
	["FlatMeadow 64x64 (0,0)", 42, 0, 0, 0, true, 64],
	["FlatMeadow 64x64 negative (-1,-1)", 42, -1, -1, 0, true, 64],
	["FlatMeadow 64x64 far (500,500)", 42, 500, 500, 0, true, 64],
	["RollingHills 64x64 (0,0)", 42, 0, 0, 1, true, 64],
	["RollingHills 64x64 far (500,500)", 42, 500, 500, 1, true, 64],
	["Blended 64x64 (0,0)", 42, 0, 0, 2, true, 64],
]

func _ready():
	var test_node = get_node_or_null("GpuTerrainTest")
	if test_node == null:
		test_node = GpuTerrainTest.new()
		add_child(test_node)
	gpu_test = test_node

	if not gpu_test.init_gpu():
		print("ERROR: Failed to initialize GpuTerrainTest")
		get_tree().quit(1)
		return

	rendering_device = RenderingServer.create_local_rendering_device()
	if rendering_device == null:
		print("ERROR: RenderingDevice not available")
		get_tree().quit(1)
		return

	if run_benchmark:
		run_benchmark_suite()
		return

	print("=== GPU Terrain Validation ===")
	var cases = TEST_CASES if run_all_tests else [["Single", seed, chunk_x, chunk_z, 0, true, 128]]
	for tc in cases:
		var results = run_gpu_vs_cpu(tc[1], tc[2], tc[3], tc[4], tc[5], tc[6]).split("\n")
		var height_text: String = results[0]
		var curvature_text: String = results[1] if results.size() > 1 else "ERROR: not run"
		var h := record(height_stats, height_text, true)
		var c := record(curvature_stats, curvature_text, true)
		var ce := record(curvature_edge_stats, curvature_text, false)
		print("Test: %s [H=%s C=%s CE=%s]" % [tc[0], h, c, ce])
		print("  Height: ", height_text)
		print("  Curvature: ", curvature_text)

	print_summary("Height", height_stats)
	print_summary("Curvature", curvature_stats)
	print_summary("Curvature Edges", curvature_edge_stats)

	var bad: int = height_stats.failed + height_stats.error + curvature_stats.failed + curvature_stats.error + curvature_edge_stats.failed + curvature_edge_stats.error
	gpu_test.free_gpu()
	rendering_device.free()
	get_tree().quit(1 if bad > 0 else 0)

func new_stats() -> Dictionary:
	return {"passed": 0, "failed": 0, "error": 0, "max": 0.0, "mean": 0.0, "rms": 0.0}

func record(stats: Dictionary, text: String, is_interior: bool) -> String:
	# Split on "|" to separate interior from boundary stats.
	var sections := text.split("|")
	var section := sections[0]  # interior is always first
	if not is_interior and sections.size() > 1:
		section = sections[1]   # boundary is second

	var values := {}
	for part in section.split(" "):
		var pair = part.split("=")
		if pair.size() == 2:
			values[pair[0]] = pair[1]

	var compared := section.begins_with("PASS:") or section.begins_with("FAIL:")
	if not compared or not values.has("max_err") or not values.has("mismatches"):
		stats.error += 1
		return "ERROR"

	var max_err := float(values["max_err"])
	stats.max = max(stats.max, max_err)
	stats.mean += float(values.get("mean_err", "0"))
	stats.rms += pow(float(values.get("rms_err", "0")), 2)

	var mismatches := int(values["mismatches"].split("/")[0])
	if section.begins_with("FAIL:") or max_err >= TOLERANCE or mismatches > 0:
		stats.failed += 1
		return "FAIL"
	stats.passed += 1
	return "PASS"

func print_summary(label: String, stats: Dictionary):
	print("=== %s ===" % label)
	print("Passed: %d  Failed: %d  Error: %d" % [stats.passed, stats.failed, stats.error])
	var compared: int = stats.passed + stats.failed
	if compared > 0:
		print("Max error:  ", stats.max)
		print("Mean error: ", stats.mean / compared)
		print("RMS error:  ", sqrt(stats.rms / compared))

func run_gpu_vs_cpu(seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool, resolution: int) -> String:
	var settings_bytes: PackedByteArray = gpu_test.pack_settings_custom(seed_val, cx, cz, biome_type, pond_enabled, resolution)
	if settings_bytes.size() != 480:
		return "ERROR: Settings buffer size mismatch: " + str(settings_bytes.size())

	var perm_bytes: PackedByteArray = gpu_test.get_permutation_table(seed_val)
	if perm_bytes.size() != 512 * 4:
		return "ERROR: Permutation buffer size mismatch: " + str(perm_bytes.size())

	var resources: Array[RID] = []
	var result := dispatch(resources, settings_bytes, perm_bytes, seed_val, cx, cz, biome_type, pond_enabled, resolution)
	for i in range(resources.size() - 1, -1, -1):
		if resources[i].is_valid():
			rendering_device.free_rid(resources[i])
	return result

func dispatch(resources: Array[RID], settings_bytes: PackedByteArray, perm_bytes: PackedByteArray,
		seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool, resolution: int) -> String:
	var shaders: Array[RID] = []
	var pipelines: Array[RID] = []
	for path in ["res://terrain/terrain_shadow/terrain_height.glsl", "res://terrain/terrain_shadow/terrain_curvature.glsl"]:
		var file: RDShaderFile = load(path)
		if file == null:
			return "ERROR: Could not load " + path
		if not file.base_error.is_empty():
			return "ERROR: " + path + ": " + file.base_error
		var spirv := file.get_spirv()
		if spirv.compile_error_compute != "":
			return "ERROR: " + path + ": " + spirv.compile_error_compute.replace("\n", " ")
		var shader := rendering_device.shader_create_from_spirv(spirv)
		if not shader.is_valid():
			return "ERROR: Shader creation failed: " + path
		resources.append(shader)
		shaders.append(shader)
		var pipeline := rendering_device.compute_pipeline_create(shader)
		if not pipeline.is_valid():
			return "ERROR: Pipeline creation failed: " + path
		resources.append(pipeline)
		pipelines.append(pipeline)

	var perm_buffer := rendering_device.storage_buffer_create(perm_bytes.size(), perm_bytes)
	if not perm_buffer.is_valid():
		return "ERROR: Permutation buffer creation failed"
	var settings_buffer := rendering_device.uniform_buffer_create(settings_bytes.size(), settings_bytes)
	if not settings_buffer.is_valid():
		return "ERROR: Settings buffer creation failed"
	resources.append_array([perm_buffer, settings_buffer])

	var side := resolution + 1
	var padded_side := side + 4

	var height_format := RDTextureFormat.new()
	height_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	height_format.width = padded_side
	height_format.height = padded_side
	height_format.usage_bits = (RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT)

	var curvature_format := RDTextureFormat.new()
	curvature_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	curvature_format.width = side
	curvature_format.height = side
	curvature_format.usage_bits = (RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT)

	var height_texture := rendering_device.texture_create(height_format, RDTextureView.new())
	if not height_texture.is_valid():
		return "ERROR: Height texture creation failed"
	resources.append(height_texture)

	var curvature_texture := rendering_device.texture_create(curvature_format, RDTextureView.new())
	if not curvature_texture.is_valid():
		return "ERROR: Curvature texture creation failed"
	resources.append(curvature_texture)

	var permutation := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, perm_buffer)
	var settings := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
	var height_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, height_texture)
	var curvature_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 3, curvature_texture)
	var shadow_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 4, curvature_texture)

	var height_set := rendering_device.uniform_set_create(
		[permutation, settings, height_img, curvature_img, shadow_img], shaders[0], 0)
	if not height_set.is_valid():
		return "ERROR: Height uniform set failed"
	resources.append(height_set)
	var curvature_set := rendering_device.uniform_set_create(
		[settings, height_img, curvature_img], shaders[1], 0)
	if not curvature_set.is_valid():
		return "ERROR: Curvature uniform set failed"
	resources.append(curvature_set)

	var height_groups := ceili(padded_side / 8.0)
	var curv_groups := ceili(side / 8.0)
	var list := rendering_device.compute_list_begin()
	rendering_device.compute_list_bind_compute_pipeline(list, pipelines[0])
	rendering_device.compute_list_bind_uniform_set(list, height_set, 0)
	rendering_device.compute_list_dispatch(list, height_groups, height_groups, 1)
	rendering_device.compute_list_add_barrier(list)
	rendering_device.compute_list_bind_compute_pipeline(list, pipelines[1])
	rendering_device.compute_list_bind_uniform_set(list, curvature_set, 0)
	rendering_device.compute_list_dispatch(list, curv_groups, curv_groups, 1)
	rendering_device.compute_list_end()
	rendering_device.submit()
	rendering_device.sync()

	var padded_height_bytes := rendering_device.texture_get_data(height_texture, 0)
	var curvature_bytes := rendering_device.texture_get_data(curvature_texture, 0)
	if padded_height_bytes.size() != padded_side * padded_side * 4:
		return "ERROR: Height readback size mismatch: expected %d got %d" % [padded_side * padded_side * 4, padded_height_bytes.size()]
	if curvature_bytes.size() != side * side * 4:
		return "ERROR: Curvature readback size mismatch: expected %d got %d" % [side * side * 4, curvature_bytes.size()]

	# Extract interior vertices from padded height output.
	# Padded grid: interior vertex (row,col) is at padded index (row+2, col+2).
	var interior_height_bytes := PackedByteArray()
	interior_height_bytes.resize(side * side * 4)
	for row in range(side):
		for col in range(side):
			var src_idx := (row + 2) * padded_side + (col + 2)
			var dst_idx := row * side + col
			for b in range(4):
				interior_height_bytes[dst_idx * 4 + b] = padded_height_bytes[src_idx * 4 + b]

	var height_result: String = gpu_test.compare_heights(seed_val, cx, cz, biome_type, pond_enabled, resolution, interior_height_bytes)
	var curvature_text: String = gpu_test.compare_curvature_edges(seed_val, cx, cz, biome_type, pond_enabled, resolution, curvature_bytes)
	var c := record(curvature_stats, curvature_text, true)
	var ce := record(curvature_edge_stats, curvature_text, false)
	return height_result + "\n" + curvature_text

func make_uniform(type: RenderingDevice.UniformType, binding: int, id: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.uniform_type = type
	uniform.binding = binding
	uniform.add_id(id)
	return uniform

const BENCH_RESOLUTIONS := [32, 64, 128]
const BENCH_BATCH_SIZES := [1, 4, 16, 64]
const BENCH_WARMUP: int = 3
const BENCH_ITERATIONS: int = 10

func run_benchmark_suite():
	print("=== GPU vs CPU Terrain Benchmark ===")
	print("Resolutions: %s" % [str(BENCH_RESOLUTIONS)])
	print("Batch sizes: %s" % [str(BENCH_BATCH_SIZES)])
	print("Warmup iterations: %d" % BENCH_WARMUP)
	print("Measured iterations: %d" % BENCH_ITERATIONS)
	print("")

	for resolution in BENCH_RESOLUTIONS:
		for batch_size in BENCH_BATCH_SIZES:
			run_benchmark_case(seed, chunk_x, chunk_z, 0, true, resolution, batch_size)

	print("")
	print("=== Benchmark Complete ===")
	gpu_test.free_gpu()
	rendering_device.free()
	get_tree().quit(0)

func run_benchmark_case(seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool, resolution: int, batch_size: int):
	# Warmup (not timed).
	for i in range(BENCH_WARMUP):
		run_gpu_batch_dispatch(seed_val, cx, cz, biome_type, pond_enabled, resolution, batch_size)

	# Measured GPU: end-to-end including allocation, dispatch, readback, cleanup.
	var gpu_times := []
	for i in range(BENCH_ITERATIONS):
		var start_us: int = Time.get_ticks_usec()
		run_gpu_batch_dispatch(seed_val, cx, cz, biome_type, pond_enabled, resolution, batch_size)
		var end_us: int = Time.get_ticks_usec()
		gpu_times.append(end_us - start_us)

	# Measured CPU via Rust (heights + curvature, authoritative reference).
	var cpu_stats: Dictionary = gpu_test.benchmark_cpu_full(seed_val, cx, cz, biome_type, pond_enabled, resolution, batch_size)
	var cpu_avg_us: int = cpu_stats["avg_us"]
	var cpu_min_us: int = cpu_stats["min_us"]
	var cpu_max_us: int = cpu_stats["max_us"]

	# GPU stats.
	gpu_times.sort()
	var gpu_sum: int = 0
	for t in gpu_times:
		gpu_sum += t
	var gpu_avg_us: int = gpu_sum / gpu_times.size()
	var gpu_min_us: int = gpu_times[0]
	var gpu_max_us: int = gpu_times[gpu_times.size() - 1]

	# Per-chunk times and speedup.
	var gpu_avg_per_chunk: float = float(gpu_avg_us) / float(batch_size)
	var cpu_avg_per_chunk: float = float(cpu_avg_us) / float(batch_size)
	var speedup: float = 0.0
	if cpu_avg_per_chunk > 0.0:
		speedup = cpu_avg_per_chunk / gpu_avg_per_chunk

	print("Resolution %d, Batch %d:" % [resolution, batch_size])
	print("  GPU avg: %d us  min: %d us  max: %d us  (per chunk: %.2f us)" % [gpu_avg_us, gpu_min_us, gpu_max_us, gpu_avg_per_chunk])
	print("  CPU avg: %d us  min: %d us  max: %d us  (per chunk: %.2f us)" % [cpu_avg_us, cpu_min_us, cpu_max_us, cpu_avg_per_chunk])
	print("  Speedup: %.2fx" % speedup)
	print("")

func run_gpu_batch_dispatch(seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool, resolution: int, batch_size: int):
	var shaders := []
	var pipelines := []

	# Create shaders and pipelines (included in end-to-end timing).
	for path in ["res://terrain/terrain_shadow/terrain_height.glsl", "res://terrain/terrain_shadow/terrain_curvature.glsl"]:
		var file: RDShaderFile = load(path)
		if file == null:
			continue
		var spirv := file.get_spirv()
		var shader := rendering_device.shader_create_from_spirv(spirv)
		if not shader.is_valid():
			continue
		shaders.append(shader)
		var pipeline := rendering_device.compute_pipeline_create(shader)
		if not pipeline.is_valid():
			continue
		pipelines.append(pipeline)

	if shaders.size() < 2:
		for s in shaders:
			if s.is_valid():
				rendering_device.free_rid(s)
		for p in pipelines:
			if p.is_valid():
				rendering_device.free_rid(p)
		return

	# Run a batch of chunks.
	for i in range(batch_size):
		var bx: int = cx + i
		var settings_bytes: PackedByteArray = gpu_test.pack_settings_custom(seed_val, bx, cz, biome_type, pond_enabled, resolution)
		var perm_bytes: PackedByteArray = gpu_test.get_permutation_table(seed_val)

		var resources := []

		var perm_buffer := rendering_device.storage_buffer_create(perm_bytes.size(), perm_bytes)
		var settings_buffer := rendering_device.uniform_buffer_create(settings_bytes.size(), settings_bytes)
		resources.append_array([perm_buffer, settings_buffer])

		var side := resolution + 1
		var padded_side := side + 4

		var height_format := RDTextureFormat.new()
		height_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
		height_format.width = padded_side
		height_format.height = padded_side
		height_format.usage_bits = (RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT)

		var curvature_format := RDTextureFormat.new()
		curvature_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
		curvature_format.width = side
		curvature_format.height = side
		curvature_format.usage_bits = (RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT)

		var height_texture := rendering_device.texture_create(height_format, RDTextureView.new())
		var curvature_texture := rendering_device.texture_create(curvature_format, RDTextureView.new())
		resources.append_array([height_texture, curvature_texture])

		var permutation := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, perm_buffer)
		var settings := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
		var height_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, height_texture)
		var curvature_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 3, curvature_texture)
		var shadow_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 4, curvature_texture)

		var height_set := rendering_device.uniform_set_create([permutation, settings, height_img, curvature_img, shadow_img], shaders[0], 0)
		var curvature_set := rendering_device.uniform_set_create([settings, height_img, curvature_img], shaders[1], 0)
		resources.append_array([height_set, curvature_set])

		var height_groups := ceili(padded_side / 8.0)
		var curv_groups := ceili(side / 8.0)
		var list := rendering_device.compute_list_begin()
		rendering_device.compute_list_bind_compute_pipeline(list, pipelines[0])
		rendering_device.compute_list_bind_uniform_set(list, height_set, 0)
		rendering_device.compute_list_dispatch(list, height_groups, height_groups, 1)
		rendering_device.compute_list_add_barrier(list)
		rendering_device.compute_list_bind_compute_pipeline(list, pipelines[1])
		rendering_device.compute_list_bind_uniform_set(list, curvature_set, 0)
		rendering_device.compute_list_dispatch(list, curv_groups, curv_groups, 1)
		rendering_device.compute_list_end()
		rendering_device.submit()
		rendering_device.sync()

		var _padded_height_bytes := rendering_device.texture_get_data(height_texture, 0)
		var _curvature_bytes := rendering_device.texture_get_data(curvature_texture, 0)

		# Free all resources for this chunk.
		for j in range(resources.size() - 1, -1, -1):
			if resources[j].is_valid():
				rendering_device.free_rid(resources[j])

	# Free shaders and pipelines.
	for s in shaders:
		if s.is_valid():
			rendering_device.free_rid(s)
	for p in pipelines:
		if p.is_valid():
			rendering_device.free_rid(p)
