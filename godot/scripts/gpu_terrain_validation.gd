extends Node3D

# GPU Terrain Height Validation Script
# Runs inside Godot to compare CPU vs GPU height generation.
#
# NOTE: godot-rust 0.5.5 does not expose RenderingDevice methods through
# Variant::call(). All GPU operations must be performed from GDScript.
#
# Compute shader workflow (Godot 4.7 RenderingDevice):
#   1. Load .glsl as RDShaderFile resource
#   2. Extract SPIR-V via get_spirv()
#   3. Create shader RID via create_shader_from_spirv()
#   4. Create compute pipeline via create_compute_pipeline(shader_rid, "main")
#   5. Create/storage buffers and textures via RenderingDevice
#   6. Build command list, dispatch, end, submit
#   7. Read back texture data for comparison
#
# GPU Implementation Limitations:
# - Only height generation has been validated against the CPU reference.
# - Curvature and shadow outputs are NOT yet validated.
# - Surface data (biome weights, appearance colors) is NOT yet validated.
# - Multiple presets of the same biome type are limited; only one biome
#   of each type is supported per chunk.
# - Chunk dimensions are fixed for validation (128×128 resolution,
#   32.0 chunk size).
# - GPU double-precision compatibility on Android needs investigation;
#   the shader uses GL_ARB_gpu_shader_fp64 which may not be available
#   on all mobile GPUs.
# - GPU performance has not yet been benchmarked against CPU generation.
#
# The CPU terrain generation pipeline remains unchanged and is the
# authoritative reference implementation.
#
# Usage:
#   1. Add this script to a Node3D in your scene
#   2. Run the scene
#   3. Check the console output for comparison results

@export var seed: int = 42
@export var chunk_x: int = 0
@export var chunk_z: int = 0
@export var run_all_tests: bool = true

var gpu_test: GpuTerrainTest
var rendering_device: RenderingDevice

# Shader binding points (must match terrain_height.glsl)
const BIND_PERMUTATION := 0
const BIND_SETTINGS := 1
const BIND_HEIGHT := 2
const BIND_CURVATURE := 3
const BIND_SHADOW := 4

# Godot 4.7 RenderingDevice enum values (hardcoded - not exposed as class members in GDScript)
# These values come from Godot's rendering_device.h enum definitions
const TEX_FORMAT_R32F := 35
const TEX_FLAG_CAN_COPY := 1
const TEX_FLAG_CAN_UPDATE := 2
const TEX_USAGE_STORAGE_BIT := 4
const BUFFER_USAGE_STORAGE_BIT := 8
const BUFFER_USAGE_UNIFORM_BIT := 4

# Test tracking
var tests_passed: int = 0
var tests_failed: int = 0
var tests_error: int = 0
var total_max_error: float = 0.0
var total_mean_error: float = 0.0
var total_rms_error: float = 0.0
var total_samples: int = 0
var metric_samples: int = 0

# Test cases (module-level so error path can reference count)
# Each entry: [name, seed, cx, cz, biome_type, pond_enabled]
#   biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended
var TEST_CASES = [
	# === FlatMeadow biome ===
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
	# === FlatMeadow, ponds disabled ===
	["FlatMeadow no ponds (0,0)", 42, 0, 0, 0, false],
	["FlatMeadow no ponds far (500,500)", 42, 500, 500, 0, false],
	# === RollingHills biome ===
	["RollingHills default (0,0)", 42, 0, 0, 1, true],
	["RollingHills negative (-1,-1)", 42, -1, -1, 1, true],
	["RollingHills far (500,500)", 42, 500, 500, 1, true],
	["RollingHills no ponds (0,0)", 42, 0, 0, 1, false],
	["RollingHills seed 1 (0,0)", 1, 0, 0, 1, true],
	# === Blended biomes (FlatMeadow + RollingHills) ===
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
		return
	
	# A local device can submit and synchronously read back its own work.
	rendering_device = RenderingServer.create_local_rendering_device()
	if rendering_device == null:
		print("ERROR: RenderingDevice not available")
		tests_error = TEST_CASES.size() if run_all_tests else 1
		total_samples = tests_error
		print_summary()
		get_tree().quit(1)
		return
	
	print("=== GPU Terrain Height Validation ===")
	print("Godot version: ", Engine.get_version_info()["string"])
	print("")
	
	if run_all_tests:
		execute_all_tests()
	else:
		run_single_test(seed, chunk_x, chunk_z)
	
	print_summary()
	gpu_test.free_gpu()
	rendering_device.free()
	get_tree().quit(1 if tests_failed > 0 or tests_error > 0 else 0)

func run_single_test(seed_val: int, cx: int, cz: int):
	var result = run_gpu_vs_cpu(seed_val, cx, cz, 0, true)
	var status = record_result(result)
	
	print("Test: seed=", seed_val, " chunk=(", cx, ", ", cz, ") [" + status + "]")
	print("  ", result)
	print("")

func record_result(result: String) -> String:
	var status := "ERROR"
	var max_err := -1.0
	var mean_err := 0.0
	var rms_err := 0.0
	var mismatch_count := -1
	var worst_x := -1
	var worst_z := -1
	var worst_cpu := 0.0
	var worst_gpu := 0.0
	for part in result.split(" "):
		if part.begins_with("max_err="):
			max_err = float(part.trim_prefix("max_err="))
		elif part.begins_with("mean_err="):
			mean_err = float(part.trim_prefix("mean_err="))
		elif part.begins_with("rms_err="):
			rms_err = float(part.trim_prefix("rms_err="))
		elif part.begins_with("mismatches="):
			mismatch_count = int(part.trim_prefix("mismatches=").split("/")[0])
		elif part.begins_with("worst_at=("):
			# Parse "worst_at=(X,Z)"
			var coords = part.trim_prefix("worst_at=(").trim_suffix(")")
			var xy = coords.split(",")
			if xy.size() >= 2:
				worst_x = int(xy[0])
				worst_z = int(xy[1])
		elif part.begins_with("cpu="):
			worst_cpu = float(part.trim_prefix("cpu="))
		elif part.begins_with("gpu="):
			worst_gpu = float(part.trim_prefix("gpu="))

	if max_err >= 0.0 and mismatch_count >= 0:
		metric_samples += 1
		total_max_error = max(total_max_error, max_err)
		total_mean_error += mean_err
		total_rms_error += rms_err * rms_err
		if max_err >= 0.001 or mismatch_count > 0 or result.begins_with("FAIL:"):
			status = "FAIL"
			tests_failed += 1
		else:
			status = "PASS"
			tests_passed += 1
	else:
		tests_error += 1
	total_samples += 1
	return status

func execute_all_tests():
	for tc in TEST_CASES:
		var name = tc[0]
		var seed_val = tc[1]
		var cx = tc[2]
		var cz = tc[3]
		var biome_type = tc[4]
		var pond_enabled = tc[5]
		var result = run_gpu_vs_cpu(seed_val, cx, cz, biome_type, pond_enabled)
		var status = record_result(result)
		
		print("Test: " + name + " [" + status + "]")
		print("  ", result)
		print("")

func run_gpu_vs_cpu(seed_val: int, cx: int, cz: int, biome_type: int, pond_enabled: bool) -> String:
	# Get CPU height data from Rust (PackedFloat32Array)
	var cpu_variant = gpu_test.get_cpu_heights_custom(seed_val, cx, cz, biome_type, pond_enabled)
	var cpu_heights: PackedFloat32Array = cpu_variant
	if cpu_heights.size() != 129 * 129:
		return "ERROR: CPU height count mismatch: " + str(cpu_heights.size())
	
	# Get settings bytes from Rust (PackedByteArray)
	var settings_variant = gpu_test.pack_settings_custom(seed_val, cx, cz, biome_type, pond_enabled)
	var settings_bytes: PackedByteArray = settings_variant
	if settings_bytes.size() != 480:
		return "ERROR: Settings buffer size mismatch: " + str(settings_bytes.size())
	
	# Get permutation table from Rust (PackedByteArray) — actual seeded table
	var perm_variant = gpu_test.get_permutation_table(seed_val)
	var perm_bytes: PackedByteArray = perm_variant
	if perm_bytes.size() != 512 * 4:
		return "ERROR: Permutation buffer size mismatch: " + str(perm_bytes.size())
	
	var resolution: int = 128
	var side: int = resolution + 1
	var expected_pixels: int = side * side
	var expected_bytes: int = expected_pixels * 4
	
	# ---- Load compute shader as RDShaderFile ----
	var shader_file = load("res://shaders/compute/terrain_height.glsl")
	if shader_file == null:
		return "ERROR: Could not load shader file res://shaders/compute/terrain_height.glsl"
	
	if not shader_file.base_error.is_empty():
		return "ERROR: Shader compilation failed: " + shader_file.base_error
	var spirv: RDShaderSPIRV = shader_file.get_spirv()
	if spirv.get_stage_bytecode(RenderingDevice.SHADER_STAGE_COMPUTE).is_empty():
		var compile_error = spirv.get_stage_compile_error(RenderingDevice.SHADER_STAGE_COMPUTE)
		return "ERROR: Compute shader SPIR-V is empty: " + compile_error
	
	# ---- Create shader from SPIR-V ----
	var resources: Array[RID] = []
	var shader_rid = rendering_device.shader_create_from_spirv(spirv)
	if not shader_rid.is_valid():
		return "ERROR: Shader creation failed (create_shader_from_spirv returned invalid RID)"
	resources.append(shader_rid)
	
	# ---- Create compute pipeline ----
	var pipeline = rendering_device.compute_pipeline_create(shader_rid)
	if not pipeline.is_valid() or not rendering_device.compute_pipeline_is_valid(pipeline):
		cleanup_resources(resources)
		return "ERROR: Compute pipeline creation failed"
	resources.append(pipeline)
	
	# ---- Create storage buffer for the 512 std430 uint permutation entries ----
	var perm_buffer = rendering_device.storage_buffer_create(perm_bytes.size(), perm_bytes)
	if not perm_buffer.is_valid():
		cleanup_resources(resources)
		return "ERROR: Permutation buffer creation failed"
	resources.append(perm_buffer)
	
	# ---- Create uniform buffer for settings ----
	var settings_buffer = rendering_device.uniform_buffer_create(
		settings_bytes.size(), settings_bytes
	)
	if not settings_buffer.is_valid():
		cleanup_resources(resources)
		return "ERROR: Settings buffer creation failed"
	resources.append(settings_buffer)
	
	# ---- Create R32F storage textures readable by the CPU ----
	var texture_format := RDTextureFormat.new()
	texture_format.texture_type = RenderingDevice.TEXTURE_TYPE_2D
	texture_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	texture_format.width = side
	texture_format.height = side
	texture_format.depth = 1
	texture_format.array_layers = 1
	texture_format.mipmaps = 1
	texture_format.usage_bits = (
		RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
		| RenderingDevice.TEXTURE_USAGE_CPU_READ_BIT
	)
	var texture_view := RDTextureView.new()
	var height_texture = rendering_device.texture_create(texture_format, texture_view)
	var curvature_texture = rendering_device.texture_create(texture_format, texture_view)
	var shadow_texture = rendering_device.texture_create(texture_format, texture_view)
	if (
		not height_texture.is_valid()
		or not curvature_texture.is_valid()
		or not shadow_texture.is_valid()
	):
		cleanup_resources([height_texture, curvature_texture, shadow_texture] + resources)
		return "ERROR: Texture creation failed"
	resources.append_array([height_texture, curvature_texture, shadow_texture])
	
	var permutation_uniform := RDUniform.new()
	permutation_uniform.uniform_type = RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER
	permutation_uniform.binding = 0
	permutation_uniform.add_id(perm_buffer)
	var settings_uniform := RDUniform.new()
	settings_uniform.uniform_type = RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER
	settings_uniform.binding = 1
	settings_uniform.add_id(settings_buffer)
	var height_uniform := make_image_uniform(BIND_HEIGHT, height_texture)
	var curvature_uniform := make_image_uniform(BIND_CURVATURE, curvature_texture)
	var shadow_uniform := make_image_uniform(BIND_SHADOW, shadow_texture)
	var uniform_set = rendering_device.uniform_set_create(
		[permutation_uniform, settings_uniform, height_uniform, curvature_uniform, shadow_uniform],
		shader_rid,
		0
	)
	if not uniform_set.is_valid():
		cleanup_resources(resources)
		return "ERROR: Compute uniform set creation failed"
	resources.append(uniform_set)
	
	# ---- Build compute command list ----
	var compute_list = rendering_device.compute_list_begin()
	if compute_list < 0:
		cleanup_resources(resources)
		return "ERROR: Compute list creation failed"
	
	rendering_device.compute_list_bind_compute_pipeline(compute_list, pipeline)
	rendering_device.compute_list_bind_uniform_set(compute_list, uniform_set, 0)
	
	var workgroups_x: int = (side + 7) / 8
	var workgroups_y: int = (side + 7) / 8
	rendering_device.compute_list_dispatch(compute_list, workgroups_x, workgroups_y, 1)
	rendering_device.compute_list_end()
	
	# ---- Submit and sync before texture readback ----
	rendering_device.submit()
	rendering_device.sync()
	
	# ---- Read back heights (validation only) ----
	var height_data = rendering_device.texture_get_data(height_texture, 0)
	var height_bytes: PackedByteArray = height_data
	
	# Validate readback size: side*side pixels × 4 bytes per float
	if height_bytes.size() != expected_bytes:
		cleanup_resources(resources)
		return "ERROR: Readback size mismatch: expected=" + str(expected_bytes) \
			+ " got=" + str(height_bytes.size())
	
	# Pass GPU bytes back to Rust for comparison (includes NaN/Inf checking)
	var result = gpu_test.compare_heights(seed_val, cx, cz, biome_type, pond_enabled, height_bytes)
	
	# ---- Free GPU resources ----
	cleanup_resources(resources)
	
	return result

func cleanup_resources(rids: Array):
	for index in range(rids.size() - 1, -1, -1):
		var rid = rids[index]
		if rid != null and rid.is_valid():
			rendering_device.free_rid(rid)

func make_image_uniform(binding: int, texture: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.uniform_type = RenderingDevice.UNIFORM_TYPE_IMAGE
	uniform.binding = binding
	uniform.add_id(texture)
	return uniform

func print_summary():
	print("=== Validation Complete ===")
	print("Tests passed: ", tests_passed)
	print("Tests failed: ", tests_failed)
	print("Tests error:  ", tests_error)
	print("Tests run:    ", total_samples)
	if metric_samples > 0:
		print("Max error:  ", total_max_error)
		print("Mean error: ", total_mean_error / metric_samples)
		print("RMS error:  ", sqrt(total_rms_error / metric_samples))
	else:
		print("GPU error metrics unavailable")
	print("========================")
