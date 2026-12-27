extends Node3D

@export var seed: int = 42
@export var chunk_x: int = 0
@export var chunk_z: int = 0
@export var run_all_tests: bool = true

var gpu_test: GpuTerrainTest
var rendering_device: RenderingDevice

const RESOLUTION := 128
const TOLERANCE := 0.001

var height_stats := new_stats()
var curvature_stats := new_stats()

# [name, seed, cx, cz, biome (0 meadow, 1 hills, 2 blended), ponds]
var TEST_CASES = [
	["FlatMeadow default (0,0)", 42, 0, 0, 0, true],
	["FlatMeadow negative (-1,-1)", 42, -1, -1, 0, true],
	["FlatMeadow far (500,500)", 42, 500, 500, 0, true],
	["FlatMeadow far neg (-500,-500)", 42, -500, -500, 0, true],
	["FlatMeadow adjacent (9,0)", 42, 9, 0, 0, true],
	["FlatMeadow adjacent (10,0)", 42, 10, 0, 0, true],
	["FlatMeadow adjacent (11,0)", 42, 11, 0, 0, true],
	["FlatMeadow adjacent (0,9)", 42, 0, 9, 0, true],
	["FlatMeadow adjacent (0,10)", 42, 0, 10, 0, true],
	["FlatMeadow adjacent (0,11)", 42, 0, 11, 0, true],
	["FlatMeadow seed 1 (0,0)", 1, 0, 0, 0, true],
	["FlatMeadow seed 12345 (0,0)", 12345, 0, 0, 0, true],
	["FlatMeadow seed 99999 (0,0)", 99999, 0, 0, 0, true],
	["FlatMeadow seed 1 far (100,100)", 1, 100, 100, 0, true],
	["FlatMeadow seed 99999 far (-500,500)", 99999, -500, 500, 0, true],
	["FlatMeadow no ponds (0,0)", 42, 0, 0, 0, false],
	["FlatMeadow no ponds far (500,500)", 42, 500, 500, 0, false],
	["RollingHills default (0,0)", 42, 0, 0, 1, true],
	["RollingHills negative (-1,-1)", 42, -1, -1, 1, true],
	["RollingHills far (500,500)", 42, 500, 500, 1, true],
	["RollingHills no ponds (0,0)", 42, 0, 0, 1, false],
	["RollingHills seed 1 (0,0)", 1, 0, 0, 1, true],
	["Blended default (0,0)", 42, 0, 0, 2, true],
	["Blended negative (-1,-1)", 42, -1, -1, 2, true],
	["Blended far (500,500)", 42, 500, 500, 2, true],
	["Blended no ponds (0,0)", 42, 0, 0, 2, false],
	["Blended seed 12345 (0,0)", 12345, 0, 0, 2, true],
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

	print("=== GPU Terrain Validation ===")
	var cases = TEST_CASES if run_all_tests else [["Single", seed, chunk_x, chunk_z, 0, true]]
	for tc in cases:
		var results = run_gpu_vs_cpu(tc[1], tc[2], tc[3], tc[4], tc[5]).split("\n")
		var height_text: String = results[0]
		var curvature_text: String = results[1] if results.size() > 1 else "ERROR: not run"
		var h := record(height_stats, height_text)
		var c := record(curvature_stats, curvature_text)
		print("Test: %s [H=%s C=%s]" % [tc[0], h, c])
		print("  Height: ", height_text)
		print("  Curvature: ", curvature_text)

	print_summary("Height", height_stats)
	print_summary("Curvature", curvature_stats)

	var bad: int = height_stats.failed + height_stats.error + curvature_stats.failed + curvature_stats.error
	gpu_test.free_gpu()
	rendering_device.free()
	get_tree().quit(1 if bad > 0 else 0)

func new_stats() -> Dictionary:
	return {"passed": 0, "failed": 0, "error": 0, "max": 0.0, "mean": 0.0, "rms": 0.0}

func record(stats: Dictionary, text: String) -> String:
	var values := {}
	for part in text.split(" "):
		var pair = part.split("=")
		if pair.size() == 2:
			values[pair[0]] = pair[1]

	var compared := text.begins_with("PASS:") or text.begins_with("FAIL:")
	if not compared or not values.has("max_err") or not values.has("mismatches"):
		stats.error += 1
		return "ERROR"

	var max_err := float(values["max_err"])
	stats.max = max(stats.max, max_err)
	stats.mean += float(values.get("mean_err", "0"))
	stats.rms += pow(float(values.get("rms_err", "0")), 2)

	var mismatches := int(values["mismatches"].split("/")[0])
	if text.begins_with("FAIL:") or max_err >= TOLERANCE or mismatches > 0:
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

func run_gpu_vs_cpu(seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool) -> String:
	var settings_bytes: PackedByteArray = gpu_test.pack_settings_custom(seed_val, cx, cz, biome_type, pond_enabled)
	if settings_bytes.size() != 480:
		return "ERROR: Settings buffer size mismatch: " + str(settings_bytes.size())

	var perm_bytes: PackedByteArray = gpu_test.get_permutation_table(seed_val)
	if perm_bytes.size() != 512 * 4:
		return "ERROR: Permutation buffer size mismatch: " + str(perm_bytes.size())

	var resources: Array[RID] = []
	var result := dispatch(resources, settings_bytes, perm_bytes, seed_val, cx, cz, biome_type, pond_enabled)
	for i in range(resources.size() - 1, -1, -1):
		if resources[i].is_valid():
			rendering_device.free_rid(resources[i])
	return result

func dispatch(resources: Array[RID], settings_bytes: PackedByteArray, perm_bytes: PackedByteArray,
		seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool) -> String:
	var shaders: Array[RID] = []
	var pipelines: Array[RID] = []
	for path in ["res://shaders/compute/terrain_height.glsl", "res://shaders/compute/terrain_curvature.glsl"]:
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
	var settings_buffer := rendering_device.uniform_buffer_create(settings_bytes.size(), settings_bytes)
	resources.append_array([perm_buffer, settings_buffer])

	var side := RESOLUTION + 1
	var format := RDTextureFormat.new()
	format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	format.width = side
	format.height = side
	format.usage_bits = (RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT)

	var textures: Array[RID] = []
	for i in 3:
		var texture := rendering_device.texture_create(format, RDTextureView.new())
		if not texture.is_valid():
			return "ERROR: Texture creation failed"
		resources.append(texture)
		textures.append(texture)

	var permutation := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, perm_buffer)
	var settings := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
	var height := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, textures[0])
	var curvature := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 3, textures[1])
	var shadow := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 4, textures[2])

	# Each shader gets a set containing only the bindings it declares.
	var height_set := rendering_device.uniform_set_create(
		[permutation, settings, height, curvature, shadow], shaders[0], 0)
	if not height_set.is_valid():
		return "ERROR: Height uniform set failed"
	resources.append(height_set)
	var curvature_set := rendering_device.uniform_set_create(
		[settings, height, curvature], shaders[1], 0)
	if not curvature_set.is_valid():
		return "ERROR: Curvature uniform set failed"
	resources.append(curvature_set)

	var groups := ceili(side / 8.0)
	var list := rendering_device.compute_list_begin()
	rendering_device.compute_list_bind_compute_pipeline(list, pipelines[0])
	rendering_device.compute_list_bind_uniform_set(list, height_set, 0)
	rendering_device.compute_list_dispatch(list, groups, groups, 1)
	rendering_device.compute_list_add_barrier(list)
	rendering_device.compute_list_bind_compute_pipeline(list, pipelines[1])
	rendering_device.compute_list_bind_uniform_set(list, curvature_set, 0)
	rendering_device.compute_list_dispatch(list, groups, groups, 1)
	rendering_device.compute_list_end()
	rendering_device.submit()
	rendering_device.sync()

	var height_bytes := rendering_device.texture_get_data(textures[0], 0)
	var curvature_bytes := rendering_device.texture_get_data(textures[1], 0)
	if height_bytes.size() != side * side * 4 or curvature_bytes.size() != side * side * 4:
		return "ERROR: Readback size mismatch"

	var height_result: String = gpu_test.compare_heights(seed_val, cx, cz, biome_type, pond_enabled, height_bytes)
	var curvature_result: String = gpu_test.compare_curvature(seed_val, cx, cz, biome_type, pond_enabled, curvature_bytes)
	return height_result + "\n" + curvature_result

func make_uniform(type: RenderingDevice.UniformType, binding: int, id: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.uniform_type = type
	uniform.binding = binding
	uniform.add_id(id)
	return uniform