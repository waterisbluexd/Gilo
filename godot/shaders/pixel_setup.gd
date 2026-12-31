@tool
extends Node3D

const PALETTES := [
	["#56555a","#737177","#959291","#b9b6b0","#d8d5cf"], # 0 cool limestone
	["#5c5349","#7b6f61","#9e8e7b","#c2b29c","#dfd2be"], # 1 warm limestone
	["#6b5d38","#8d7946","#b39956","#d1b76a","#e8d284"], # 2 trail
	["#9e7f26","#bfa030","#d4b83e","#e3ca52","#f0dc72"], # 3 golden meadow
	["#2a5e1d","#3e7f24","#58a12e","#76c23b","#95dc4c"], # 4 moss / lime
	["#8f3a12","#b84f16","#d96918","#ee8524","#ffa338"], # 5 amber
	["#183d1c","#245824","#34762c","#489636","#62b644"], # 6 forest
	["#262426","#383538","#4d494d","#666166","#827c82"], # 7 cliff slate
	["#3a291b","#563d28","#755336","#946b46","#b3855b"], # 8 trunk
	["#b8b5ae","#cecbc4","#e3e0d9","#f2f0eb","#fcfbf8"], # 9 white plaster
	["#2c5a8c","#3a72ad","#4b8cc9","#67a5de","#8bc0f2"], # 10 blue trim
	["#5c3d28","#7a5236","#996846","#b88058","#d49a6e"], # 11 roof
	["#2a6f9e","#3a8cc0","#55a8d8","#7cc4ea","#b4e2f6"], # 12 water
]

@export var terrain_mat: ShaderMaterial
@export var prop_mats: Array[ShaderMaterial] = []
@export var seed: int = 42
@export var cx: int = 0
@export var cz: int = 0
@export var resolution: int = 64
@export var shadow_strength: float = 0.5
@export var max_shadow_len: float = 20.0
@export var shadow_tex_res: int = 128
@export var shadow_length_scale: float = 2.0

var rendering_device: RenderingDevice
var shadow_shader: RID
var shadow_pipeline: RID
var shadow_buffer: RID
var shadow_texture: RID
var shadow_set: RID
var settings_buffer: RID

var _shadow_dirty := true
var _last_seed: int = -1
var _last_cx: int = -1
var _last_cz: int = -1
var _last_res: int = -1

func _ready() -> void:
	rendering_device = RenderingServer.create_local_rendering_device()
	_init_shadow_shader()

func _init_shadow_shader() -> void:
	var shader_file := RDShaderFile.new()
	shader_file = load("res://shaders/compute/tree_shadow.glsl")
	if not shader_file:
		print("ERROR: Could not load terrain shadow shader")
		return

	var spirv := shader_file.get_spirv()
	if spirv.compile_error_compute != "":
		print("ERROR: Shadow shader compile error: ", spirv.compile_error_compute)
		return

	shadow_shader = rendering_device.shader_create_from_spirv(spirv)
	if not shadow_shader.is_valid():
		print("ERROR: Failed to create shadow shader")
		return

	shadow_pipeline = rendering_device.compute_pipeline_create(shadow_shader)
	if not shadow_pipeline.is_valid():
		print("ERROR: Failed to create shadow pipeline")
		return

	shadow_buffer = rendering_device.storage_buffer_create(256 * 6 * 4, PackedByteArray())
	if not shadow_buffer.is_valid():
		print("ERROR: Failed to create shadow buffer")
		return

	settings_buffer = rendering_device.uniform_buffer_create(64, PackedByteArray())
	if not settings_buffer.is_valid():
		print("ERROR: Failed to create settings buffer")
		return

	var tex_format := RDTextureFormat.new()
	tex_format.format = RenderingDevice.DATA_FORMAT_R32_SFLOAT
	tex_format.width = shadow_tex_res
	tex_format.height = shadow_tex_res
	tex_format.usage_bits = RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT

	shadow_texture = rendering_device.texture_create(tex_format, RDTextureView.new())
	if not shadow_texture.is_valid():
		print("ERROR: Failed to create shadow texture")
		return

	var tree_buf_uniform := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, shadow_buffer)
	var settings_uniform := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
	var shadow_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, shadow_texture)

	shadow_set = rendering_device.uniform_set_create(
		[tree_buf_uniform, settings_uniform, shadow_img], shadow_shader, 0
	)
	if not shadow_set.is_valid():
		print("ERROR: Failed to create shadow uniform set")
		return

	print("GPU shadow system initialized")

func _sync_shadow_map(seed: i32, cx: i32, cz: i32, gpu_test: Object) -> void:
	if not rendering_device or not shadow_pipeline:
		return

	var tree_bytes := gpu_test.get_tree_data(seed, cx, cz)
	if tree_bytes.size() == 0:
		return

	shadow_buffer = rendering_device.storage_buffer_create(tree_bytes.size(), tree_bytes)
	if not shadow_buffer.is_valid():
		print("ERROR: Failed to create shadow buffer")
		return

	var cx_f := float(cx)
	var cz_f := float(cz)
	var world_x := cx_f * 32.0
	var world_z := cz_f * 32.0

	var settings_bytes := PackedByteArray()

	settings_bytes.append_array(_f32f_pack(world_x))      # origin.x
	settings_bytes.append_array(_f32f_pack(world_z))      # origin.z
	settings_bytes.append_array(_f32f_pack(float(shadow_tex_res)))  # shadow_side
	settings_bytes.append_array(_f32f_pack(0.5))          # sun_elevation
	settings_bytes.append_array(_f32f_pack(0.0))          # sun_dir.x
	settings_bytes.append_array(_f32f_pack(1.0))          # sun_dir.y
	settings_bytes.append_array(_f32f_pack(0.0))          # sun_dir.z
	settings_bytes.append_array(_f32f_pack(shadow_strength))  # shadow_strength
	settings_bytes.append_array(_f32f_pack(max_shadow_len)) # max_shadow_len

	settings_buffer = rendering_device.uniform_buffer_create(settings_bytes.size(), settings_bytes)
	if not settings_buffer.is_valid():
		print("ERROR: Failed to create settings buffer")
		return

	var tree_buf_uniform := make_uniform(RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER, 0, shadow_buffer)
	var settings_uniform := make_uniform(RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER, 1, settings_buffer)
	var shadow_img := make_uniform(RenderingDevice.UNIFORM_TYPE_IMAGE, 2, shadow_texture)

	shadow_set = rendering_device.uniform_set_create(
		[tree_buf_uniform, settings_uniform, shadow_img], shadow_shader, 0
	)
	if not shadow_set.is_valid():
		print("ERROR: Failed to create shadow uniform set")
		return

	var groups_x := ceili(float(shadow_tex_res) / 8.0)
	var groups_y := ceili(float(shadow_tex_res) / 8.0)

	var list := rendering_device.compute_list_begin()
	rendering_device.compute_list_bind_compute_pipeline(list, shadow_pipeline)
	rendering_device.compute_list_bind_uniform_set(list, shadow_set, 0)
	rendering_device.compute_list_dispatch(list, groups_x, groups_y, 1)
	rendering_device.compute_list_end()
	rendering_device.submit()
	rendering_device.sync()

func _apply_shadow_to_terrain() -> void:
	var target_mat: ShaderMaterial = null
	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if chunk_manager:
		var chunk_mat := chunk_manager.get("terrain_material") as ShaderMaterial
		if chunk_mat:
			target_mat = chunk_mat
	if not target_mat:
		target_mat = terrain_mat
	if not target_mat:
		return

	target_mat.set_shader_parameter("shadow_map", shadow_texture)
	target_mat.set_shader_parameter("shadow_scale", 32.0)
	target_mat.set_shader_parameter("shadow_origin", Vector2(cx * 32.0, cz * 32.0))
	target_mat.set_shader_parameter("shadow_strength", shadow_strength)

func _sync_shadow() -> void:
	if not shadow_texture:
		return

	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if not chunk_manager:
		return

	var gpu_test := get_node_or_null("GpuTerrainTest")
	if not gpu_test:
		return

	if _shadow_dirty:
		_sync_shadow_map(seed, cx, cz, gpu_test)
		_shadow_dirty = false
		_apply_shadow_to_terrain()

func make_uniform(type: RenderingDevice.UniformType, binding: int, id: RID) -> RDUniform:
	var uniform := RDUniform.new()
	uniform.uniform_type = type
	uniform.binding = binding
	uniform.add_id(id)
	return uniform

func _f32f_pack(v: float) -> PackedByteArray:
	var b := v.to_le_bytes()
	var result := PackedByteArray()
	for b_val in b:
		result.push_back(b_val)
	return result