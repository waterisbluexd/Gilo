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

var test_cases = [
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
		_run_benchmark()
		return

	print("=== GPU Terrain Validation ===")
	var cases = test_cases if run_all_tests else [
		["Single", seed, chunk_x, chunk_z, 0, true, 128]
	]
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

	var bad: int = (
		height_stats.failed + height_stats.error
		+ curvature_stats.failed + curvature_stats.error
		+ curvature_edge_stats.failed + curvature_edge_stats.error
	)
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

func run_gpu_vs_cpu(
		seed_val: int, cx: int, cz: int, biome_type: int,
		pond_enabled: bool, resolution: int) -> String:
	var settings_bytes: PackedByteArray = gpu_test.pack_settings_custom(
		seed_val, cx, cz, biome_type, pond_enabled, resolution
	)
	if settings_bytes.size() != 480:
		return "ERROR: Settings buffer size mismatch: " + str(settings_bytes.size())

	var perm_bytes: PackedByteArray = gpu_test.get_permutation_table(seed_val)
	if perm_bytes.size() != 512 * 4:
		return "ERROR: Permutation buffer size mismatch: " + str(perm_bytes.size())

	var resources: Array[RID] = []
	var result := dispatch(
		resources, settings_bytes, perm_bytes, seed_val, cx, cz,
		biome_type, pond_enabled, resolution
	)
	for i in range(resources.size() - 1, -1, -1):
		if resources[i].is_valid():
			rendering_device.free_rid(resources[i])
	return result

func dispatch(resources: Array[RID], settings_bytes: PackedByteArray, perm_bytes: PackedByteArray,
		seed_val: int, cx: int, cz: int, biome_type: int,
		pond_enabled: bool, resolution: int) -> String:
	var shaders: Array[RID] = []
	var pipelines: Array[RID] = []
	for path in [
		"res://shaders/compute/terrain_height.glsl",
		"res://shaders/compute/terrain_curvature.glsl"
	]:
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
	var settings_buffer := rendering_device.uniform_buffer_create(
		settings_bytes.size(), settings_bytes
	)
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
		return "ERROR: Height readback size mismatch: expected %d got %d" % [
			padded_side * padded_side * 4, padded_height_bytes.size()
		]
	if curvature_bytes.size() != side * side * 4:
		return "ERROR: Curvature readback size mismatch: expected %d got %d" % [
			side * side * 4, curvature_bytes.size()
		]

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

	var height_result: String = gpu_test.compare_heights(
		seed_val, cx, cz, biome_type, pond_enabled, resolution, interior_height_bytes
	)
	var curvature_text: String = gpu_test.compare_curvature_edges(
		seed_val, cx, cz, biome_type, pond_enabled, resolution, curvature_bytes
	)
	var c := record(curvature_stats, curvature_text, true)
	var ce := record(curvature_edge_stats, curvature_text, false)
	return height_result + "\n" + curvature_text

func make_uniform(type: RenderingDevice.UniformType, binding: int, id: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.uniform_type = type
	uniform.binding = binding
	uniform.add_id(id)
	return uniform

# GPU vs CPU performance benchmarking.
# Uses existing dispatch infrastructure; all GPU resources freed after each test.

const BENCH_WARMUP := 5
const BENCH_ITERATIONS := 30

var bench_results := []

func benchmark_cpu(
		seed_val: int, cx: int, cz: int, biome_type: int,
		pond_enabled: bool, resolution: int) -> Dictionary:
	return gpu_test.benchmark_cpu(
		seed_val, cx, cz, biome_type, pond_enabled, resolution, BENCH_ITERATIONS
	)

# Dispatch with timing. Returns (result_string, dispatch_ms, readback_ms, total_ms).
func timed_dispatch(
		seed_val: int, cx: int, cz: int, biome_type: int,
		pond_enabled: bool, resolution: int) -> Array:
	var total_start := Time.get_ticks_usec()
	var settings_bytes: PackedByteArray = gpu_test.pack_settings_custom(
		seed_val, cx, cz, biome_type, pond_enabled, resolution
	)
	if settings_bytes.size() != 480:
		return ["ERROR: Settings buffer size mismatch: " + str(settings_bytes.size()), -1, -1, -1]

	var perm_bytes: PackedByteArray = gpu_test.get_permutation_table(seed_val)
	if perm_bytes.size() != 512 * 4:
		return ["ERROR: Permutation buffer size mismatch: " + str(perm_bytes.size()), -1, -1, -1]

	var resources: Array[RID] = []

	var shaders: Array[RID] = []
	var pipelines: Array[RID] = []
	for path in [
		"res://shaders/compute/terrain_height.glsl",
		"res://shaders/compute/terrain_curvature.glsl"
	]:
		var file: RDShaderFile = load(path)
		if file == null:
			free_benchmark_resources(resources)
			return ["ERROR: Could not load " + path, -1, -1, -1]
		if not file.base_error.is_empty():
			free_benchmark_resources(resources)
			return ["ERROR: " + path + ": " + file.base_error, -1, -1, -1]
		var spirv := file.get_spirv()
		if spirv.compile_error_compute != "":
			var compile_error := spirv.compile_error_compute.replace("\n", " ")
			free_benchmark_resources(resources)
			return ["ERROR: " + path + ": " + compile_error, -1, -1, -1]
		var shader := rendering_device.shader_create_from_spirv(spirv)
		if not shader.is_valid():
			free_benchmark_resources(resources)
			return ["ERROR: Shader creation failed: " + path, -1, -1, -1]
		resources.append(shader)
		shaders.append(shader)
		var pipeline := rendering_device.compute_pipeline_create(shader)
		if not pipeline.is_valid():
			free_benchmark_resources(resources)
			return ["ERROR: Pipeline creation failed: " + path, -1, -1, -1]
		resources.append(pipeline)
		pipelines.append(pipeline)

	var perm_buffer := rendering_device.storage_buffer_create(perm_bytes.size(), perm_bytes)
	if not perm_buffer.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Permutation buffer creation failed", -1, -1, -1]
	resources.append(perm_buffer)
	var settings_buffer := rendering_device.uniform_buffer_create(
		settings_bytes.size(), settings_bytes
	)
	if not settings_buffer.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Settings buffer creation failed", -1, -1, -1]
	resources.append(settings_buffer)

	var side := resolution + 1
	var padded_side := side + 4

	var height_format := RDTextureFormat.new()
	height_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	height_format.width = padded_side
	height_format.height = padded_side
	height_format.usage_bits = (
		RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
	)

	var curvature_format := RDTextureFormat.new()
	curvature_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	curvature_format.width = side
	curvature_format.height = side
	curvature_format.usage_bits = (
		RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
	)

	var height_texture := rendering_device.texture_create(height_format, RDTextureView.new())
	if not height_texture.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Height texture creation failed", -1, -1, -1]
	resources.append(height_texture)

	var curvature_texture := rendering_device.texture_create(curvature_format, RDTextureView.new())
	if not curvature_texture.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Curvature texture creation failed", -1, -1, -1]
	resources.append(curvature_texture)

	var permutation := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, perm_buffer)
	var settings := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
	var height_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, height_texture)
	var curvature_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 3, curvature_texture)
	var shadow_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 4, curvature_texture)

	var height_set := rendering_device.uniform_set_create(
		[permutation, settings, height_img, curvature_img, shadow_img], shaders[0], 0)
	if not height_set.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Height uniform set failed", -1, -1, -1]
	resources.append(height_set)
	var curvature_set := rendering_device.uniform_set_create(
		[settings, height_img, curvature_img], shaders[1], 0)
	if not curvature_set.is_valid():
		free_benchmark_resources(resources)
		return ["ERROR: Curvature uniform set failed", -1, -1, -1]
	resources.append(curvature_set)

	var height_groups := ceili(padded_side / 8.0)
	var curv_groups := ceili(side / 8.0)

	var dispatch_start := Time.get_ticks_usec()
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
	var dispatch_ms := (Time.get_ticks_usec() - dispatch_start) / 1000.0

	var readback_start := Time.get_ticks_usec()
	var padded_height_bytes := rendering_device.texture_get_data(height_texture, 0)
	var curvature_bytes := rendering_device.texture_get_data(curvature_texture, 0)
	var readback_ms := (Time.get_ticks_usec() - readback_start) / 1000.0
	if padded_height_bytes.size() != padded_side * padded_side * 4:
		free_benchmark_resources(resources)
		return ["ERROR: Height readback size mismatch", -1, -1, -1]
	if curvature_bytes.size() != side * side * 4:
		free_benchmark_resources(resources)
		return ["ERROR: Curvature readback size mismatch", -1, -1, -1]

	# Extract interior vertices from padded height output.
	var interior_height_bytes := PackedByteArray()
	interior_height_bytes.resize(side * side * 4)
	for row in range(side):
		for col in range(side):
			var src_idx := (row + 2) * padded_side + (col + 2)
			var dst_idx := row * side + col
			for b in range(4):
				interior_height_bytes[dst_idx * 4 + b] = padded_height_bytes[src_idx * 4 + b]

	free_benchmark_resources(resources)
	var total_ms := (Time.get_ticks_usec() - total_start) / 1000.0
	var height_result: String = gpu_test.compare_heights(
		seed_val, cx, cz, biome_type, pond_enabled, resolution, interior_height_bytes
	)
	var curvature_text: String = gpu_test.compare_curvature_edges(
		seed_val, cx, cz, biome_type, pond_enabled, resolution, curvature_bytes
	)
	var result := height_result + "\n" + curvature_text

	return [result, dispatch_ms, readback_ms, total_ms]

func free_benchmark_resources(resources: Array[RID]) -> void:
	for i in range(resources.size() - 1, -1, -1):
		if resources[i].is_valid():
			rendering_device.free_rid(resources[i])

func _run_bench_case(
		name: String, seed_val: int, cx: int, cz: int, biome_type: int,
		pond_enabled: bool, resolution: int) -> Dictionary:
	var bench := {
		"name": name,
		"seed": seed_val,
		"cx": cx,
		"cz": cz,
		"biome_type": biome_type,
		"pond_enabled": pond_enabled,
		"resolution": resolution,
		"cpu_avg": 0.0,
		"cpu_min": 0.0,
		"cpu_max": 0.0,
		"gpu_dispatch_avg": 0.0,
		"gpu_dispatch_min": 0.0,
		"gpu_dispatch_max": 0.0,
		"gpu_readback_avg": 0.0,
		"gpu_readback_min": 0.0,
		"gpu_readback_max": 0.0,
		"gpu_total_avg": 0.0,
		"gpu_total_min": 0.0,
		"gpu_total_max": 0.0,
	}

	var cpu_result := benchmark_cpu(seed_val, cx, cz, biome_type, pond_enabled, resolution)
	if not cpu_result.has_all([
		"avg_ms", "min_ms", "max_ms", "iterations", "warmup_iterations"
	]):
		bench["error"] = "CPU benchmark returned incomplete timing data"
		return bench
	if int(cpu_result["iterations"]) != BENCH_ITERATIONS \
			or int(cpu_result["warmup_iterations"]) != BENCH_WARMUP:
		bench["error"] = "CPU benchmark iteration counts do not match configuration"
		return bench
	bench["cpu_avg"] = float(cpu_result["avg_ms"])
	bench["cpu_min"] = float(cpu_result["min_ms"])
	bench["cpu_max"] = float(cpu_result["max_ms"])
	if not _valid_timings([
		bench["cpu_avg"], bench["cpu_min"], bench["cpu_max"]
	]):
		bench["error"] = "CPU benchmark returned invalid timing values"
		return bench

	# Warmup (not timed).
	for warmup_iteration in range(BENCH_WARMUP):
		var warmup_result := timed_dispatch(
			seed_val, cx, cz, biome_type, pond_enabled, resolution
		)
		if warmup_result.size() < 4 or str(warmup_result[0]).begins_with("ERROR:"):
			bench["error"] = warmup_result[0]
			return bench

	var disp_sum := 0.0
	var read_sum := 0.0
	var total_sum := 0.0
	var disp_min := 1e9
	var disp_max := 0.0
	var read_min := 1e9
	var read_max := 0.0
	var total_min := 1e9
	var total_max := 0.0

	for iteration in range(BENCH_ITERATIONS):
		var r := timed_dispatch(
			seed_val, cx, cz, biome_type, pond_enabled, resolution
		)
		if r.size() < 4 or str(r[0]).begins_with("ERROR:"):
			bench["error"] = r[0]
			return bench
		var disp := float(r[1])
		var read := float(r[2])
		var total := float(r[3])
		if not _valid_timings([disp, read, total]):
			bench["error"] = "GPU benchmark returned invalid timing values"
			return bench
		disp_sum += disp
		read_sum += read
		total_sum += total
		disp_min = min(disp_min, disp)
		disp_max = max(disp_max, disp)
		read_min = min(read_min, read)
		read_max = max(read_max, read)
		total_min = min(total_min, total)
		total_max = max(total_max, total)

	var count := float(BENCH_ITERATIONS)
	bench["gpu_dispatch_avg"] = disp_sum / count
	bench["gpu_dispatch_min"] = disp_min
	bench["gpu_dispatch_max"] = disp_max
	bench["gpu_readback_avg"] = read_sum / count
	bench["gpu_readback_min"] = read_min
	bench["gpu_readback_max"] = read_max
	bench["gpu_total_avg"] = total_sum / count
	bench["gpu_total_min"] = total_min
	bench["gpu_total_max"] = total_max

	return bench

func _valid_timings(values: Array) -> bool:
	for value in values:
		var timing := float(value)
		if not is_finite(timing) or timing <= 0.0:
			return false
	return true

func print_bench(bench: Dictionary):
	print("=== %s ===" % bench["name"])
	print("  Config: seed=%d cx=%d cz=%d biome=%d pond=%d resolution=%d" % [
		bench["seed"], bench["cx"], bench["cz"], bench["biome_type"],
		bench["pond_enabled"], bench["resolution"]
	])
	if bench.has("error"):
		print("  ERROR: %s" % bench["error"])
		return
	print("  CPU:    avg=%8.3f ms  min=%8.3f ms  max=%8.3f ms" % [
		bench["cpu_avg"], bench["cpu_min"], bench["cpu_max"]
	])
	print("  GPU disp:  avg=%8.3f ms  min=%8.3f ms  max=%8.3f ms" % [
		bench["gpu_dispatch_avg"], bench["gpu_dispatch_min"], bench["gpu_dispatch_max"]
	])
	print("  GPU read:  avg=%8.3f ms  min=%8.3f ms  max=%8.3f ms" % [
		bench["gpu_readback_avg"], bench["gpu_readback_min"], bench["gpu_readback_max"]
	])
	print("  GPU total: avg=%8.3f ms  min=%8.3f ms  max=%8.3f ms" % [
		bench["gpu_total_avg"], bench["gpu_total_min"], bench["gpu_total_max"]
	])
	var speedup: float = (
		bench["cpu_avg"] / bench["gpu_total_avg"]
		if bench["gpu_total_avg"] > 0.0 else NAN
	)
	if is_finite(speedup) and speedup > 0.0:
		print("  Speedup (CPU/GPU end-to-end): %.2fx" % speedup)
	else:
		print("  Speedup: invalid timing")

func _run_benchmark():
	print("=== GPU vs CPU Performance Benchmark ===")
	print("Warmup iterations: %d, Timed iterations: %d" % [BENCH_WARMUP, BENCH_ITERATIONS])

	bench_results = []

	# Single chunk tests across resolutions and coordinates.
	var cases = [
		["Single chunk origin 32x32", 42, 0, 0, 0, true, 32],
		["Single chunk origin 64x64", 42, 0, 0, 0, true, 64],
		["Single chunk origin 128x128", 42, 0, 0, 0, true, 128],
		["Single chunk far (500,500) 64x64", 42, 500, 500, 0, true, 64],
		["Single chunk far (500,500) 128x128", 42, 500, 500, 0, true, 128],
		["Single chunk negative (-1,-1) 64x64", 42, -1, -1, 0, true, 64],
		["Single chunk RollingHills 64x64", 42, 0, 0, 1, true, 64],
		["Single chunk RollingHills far 64x64", 42, 500, 500, 1, true, 64],
		["Single chunk Blended 64x64", 42, 0, 0, 2, true, 64],
	]

	for case in cases:
		var bench := _run_bench_case(case[0], case[1], case[2], case[3], case[4], case[5], case[6])
		bench_results.append(bench)
		print_bench(bench)

	# Sequential chunk groups; each chunk gets an independent GPU dispatch.
	print("=== Sequential Multi-Chunk Benchmark (separate GPU dispatch per chunk) ===")
	var batch_sizes := [4, 16, 64]
	for batch_size in batch_sizes:
		var batch_name := "Sequential chunk 64x64"
		var batch_cpu_sum := 0.0
		var batch_disp_sum := 0.0
		var batch_read_sum := 0.0
		var batch_total_sum := 0.0
		var batch_count := 0

		for i in range(batch_size):
			var cx := (i % 4) * 10  # spread chunks out
			var cz := (i / 4) * 10
			var bench := _run_bench_case(batch_name, 42, cx, cz, 0, true, 64)
			bench_results.append(bench)
			if not bench.has("error") and _valid_timings([
				bench["cpu_avg"], bench["gpu_dispatch_avg"],
				bench["gpu_readback_avg"], bench["gpu_total_avg"]
			]):
				batch_cpu_sum += bench["cpu_avg"]
				batch_disp_sum += bench["gpu_dispatch_avg"]
				batch_read_sum += bench["gpu_readback_avg"]
				batch_total_sum += bench["gpu_total_avg"]
				batch_count += 1

		if batch_count > 0:
			var count := float(batch_count)
			var batch_speedup: float = (
				(batch_cpu_sum / count) / (batch_total_sum / count)
				if batch_total_sum / count > 0.0 else NAN
			)
			print("Sequential %d/%d chunks: CPU avg=%8.3f ms/chunk  GPU end-to-end avg=%8.3f ms/chunk" % [
				batch_count,
				batch_size,
				batch_cpu_sum / count,
				batch_total_sum / count
			])
			if is_finite(batch_speedup) and batch_speedup > 0.0:
				print("  Speedup: %.2fx" % batch_speedup)
			else:
				print("  Speedup: invalid timing")

	var bad := 0
	for bench in bench_results:
		if bench.has("error"):
			bad += 1

	gpu_test.free_gpu()
	rendering_device.free()
	print("=== Benchmark Complete (%d errors) ===" % bad)
	get_tree().quit(1 if bad > 0 else 0)
