extends RefCounted
class_name TreeShadowBaker

var rendering_device: RenderingDevice
var gpu_available: bool = false

var compute_shader: RID
var compute_pipeline: RID

var tree_alpha_rd: RID
var tree_sampler_rd: RID
var mask_output_rd: RID
var shadow_mask_tex_rid: RID

var _tree_buffer_rd: RID
var _uniform_set_rd: RID

var _tree_buffer_capacity: int = 0
var _variant_count: int = 0

var _current_resolution: int = 128
var _current_origin: Vector2 = Vector2.ZERO
var _current_spacing: float = 0.25
var _current_strength: float = 0.9
var _current_scale: float = 1.0

var _current_tree_data: PackedFloat32Array = PackedFloat32Array()

var _is_shutdown: bool = false


func init_gpu() -> bool:
	if gpu_available:
		return true

	_is_shutdown = false

	rendering_device = RenderingServer.create_local_rendering_device()

	if not rendering_device:
		push_warning("TreeShadowBaker: Local RenderingDevice unavailable.")
		return false

	var shader_file: RDShaderFile = load(
		"res://shaders/compute/tree_shadow_real.glsl"
	)

	if not shader_file:
		push_error("TreeShadowBaker: Failed to load compute shader.")
		shutdown()
		return false

	var spirv: RDShaderSPIRV = shader_file.get_spirv()

	if not spirv:
		push_error("TreeShadowBaker: Missing shader SPIR-V.")
		shutdown()
		return false

	compute_shader = rendering_device.shader_create_from_spirv(spirv)

	if not compute_shader.is_valid():
		push_error("TreeShadowBaker: Shader creation failed.")
		shutdown()
		return false

	compute_pipeline = rendering_device.compute_pipeline_create(
		compute_shader
	)

	if not compute_pipeline.is_valid():
		push_error("TreeShadowBaker: Pipeline creation failed.")
		shutdown()
		return false

	gpu_available = true

	return true


func upload_alpha_array(tree_images: Array) -> bool:
	if not gpu_available or not rendering_device:
		return false

	if tree_images.is_empty():
		return false

	var images: Array[Image] = []

	var common_w: int = -1
	var common_h: int = -1

	for texture in tree_images:
		if not texture is Texture2D:
			push_error("TreeShadowBaker: Expected Texture2D.")
			return false

		var img: Image = texture.get_image()

		if not img or img.is_empty():
			return false

		if img.is_compressed():
			if img.decompress() != OK:
				return false

		img.clear_mipmaps()
		img.convert(Image.FORMAT_RGBA8)

		var w: int = img.get_width()
		var h: int = img.get_height()

		if common_w == -1:
			common_w = w
			common_h = h
		elif common_w != w or common_h != h:
			push_error("TreeShadowBaker: Tree texture sizes must match.")
			return false

		images.append(img)

	_free_uniform_set()

	if tree_alpha_rd.is_valid():
		rendering_device.free_rid(tree_alpha_rd)
		tree_alpha_rd = RID()

	if tree_sampler_rd.is_valid():
		rendering_device.free_rid(tree_sampler_rd)
		tree_sampler_rd = RID()

	var format := RDTextureFormat.new()

	format.texture_type = RenderingDevice.TEXTURE_TYPE_2D_ARRAY
	format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	format.width = common_w
	format.height = common_h
	format.depth = 1
	format.array_layers = images.size()
	format.mipmaps = 1

	format.usage_bits = RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT

	var layer_data: Array[PackedByteArray] = []

	for img in images:
		layer_data.append(img.get_data())

	tree_alpha_rd = rendering_device.texture_create(
		format,
		RDTextureView.new(),
		layer_data
	)

	if not tree_alpha_rd.is_valid():
		push_error("TreeShadowBaker: Texture array creation failed.")
		return false

	var sampler_state := RDSamplerState.new()

	sampler_state.mag_filter = RenderingDevice.SAMPLER_FILTER_NEAREST
	sampler_state.min_filter = RenderingDevice.SAMPLER_FILTER_NEAREST
	sampler_state.mip_filter = RenderingDevice.SAMPLER_FILTER_NEAREST

	sampler_state.repeat_u = RenderingDevice.SAMPLER_REPEAT_MODE_CLAMP_TO_EDGE
	sampler_state.repeat_v = RenderingDevice.SAMPLER_REPEAT_MODE_CLAMP_TO_EDGE

	tree_sampler_rd = rendering_device.sampler_create(
		sampler_state
	)

	if not tree_sampler_rd.is_valid():
		rendering_device.free_rid(tree_alpha_rd)
		tree_alpha_rd = RID()
		return false

	_variant_count = images.size()

	return true


func update_resolution(side: int) -> void:
	if not gpu_available or not rendering_device:
		return

	if side <= 0:
		return

	if mask_output_rd.is_valid() and side == _current_resolution:
		return

	_free_uniform_set()

	shadow_mask_tex_rid = RID()

	if mask_output_rd.is_valid():
		rendering_device.free_rid(mask_output_rd)
		mask_output_rd = RID()

	var format := RDTextureFormat.new()

	format.texture_type = RenderingDevice.TEXTURE_TYPE_2D
	format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	format.width = side
	format.height = side
	format.depth = 1
	format.array_layers = 1
	format.mipmaps = 1

	format.usage_bits = (
		RenderingDevice.TEXTURE_USAGE_STORAGE_BIT
		| RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT
		| RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
	)

	mask_output_rd = rendering_device.texture_create(
		format,
		RDTextureView.new()
	)

	if not mask_output_rd.is_valid():
		push_error("TreeShadowBaker: Output texture creation failed.")
		return

	shadow_mask_tex_rid = mask_output_rd
	_current_resolution = side


func update_settings(
	origin: Vector2,
	spacing: float,
	strength: float,
	scale: float,
	tree_data: PackedFloat32Array
) -> void:
	_current_origin = origin
	_current_spacing = spacing
	_current_strength = strength
	_current_scale = scale

	_current_tree_data = tree_data


func _ensure_tree_buffer(required_bytes: int) -> bool:
	if required_bytes <= 0:
		required_bytes = 32

	if (
		_tree_buffer_rd.is_valid()
		and _tree_buffer_capacity >= required_bytes
	):
		return true

	_free_uniform_set()

	if _tree_buffer_rd.is_valid():
		rendering_device.free_rid(_tree_buffer_rd)
		_tree_buffer_rd = RID()

	_tree_buffer_capacity = required_bytes

	_tree_buffer_rd = rendering_device.storage_buffer_create(
		_tree_buffer_capacity
	)

	if not _tree_buffer_rd.is_valid():
		_tree_buffer_capacity = 0
		return false

	return true


func _ensure_uniform_set() -> bool:
	if _uniform_set_rd.is_valid():
		return true

	var uniforms: Array[RDUniform] = []

	var buffer_uniform := RDUniform.new()

	buffer_uniform.uniform_type = (
		RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER
	)

	buffer_uniform.binding = 0
	buffer_uniform.add_id(_tree_buffer_rd)

	uniforms.append(buffer_uniform)

	var texture_uniform := RDUniform.new()

	texture_uniform.uniform_type = (
		RenderingDevice.UNIFORM_TYPE_SAMPLER_WITH_TEXTURE
	)

	texture_uniform.binding = 1
	texture_uniform.add_id(tree_sampler_rd)
	texture_uniform.add_id(tree_alpha_rd)

	uniforms.append(texture_uniform)

	var output_uniform := RDUniform.new()

	output_uniform.uniform_type = (
		RenderingDevice.UNIFORM_TYPE_IMAGE
	)

	output_uniform.binding = 2
	output_uniform.add_id(mask_output_rd)

	uniforms.append(output_uniform)

	_uniform_set_rd = rendering_device.uniform_set_create(
		uniforms,
		compute_shader,
		0
	)

	return _uniform_set_rd.is_valid()


func dispatch() -> void:
	if not gpu_available or not rendering_device:
		return

	if not compute_pipeline.is_valid():
		return

	if not mask_output_rd.is_valid():
		return

	if not tree_alpha_rd.is_valid():
		return

	if not tree_sampler_rd.is_valid():
		return

	if _current_tree_data.size() % 8 != 0:
		push_error("TreeShadowBaker: Invalid tree data stride.")
		return

	if _current_spacing <= 0.0:
		push_error("TreeShadowBaker: Invalid world spacing.")
		return

	var side: int = _current_resolution

	var tree_count: int = _current_tree_data.size() / 8

	var tree_bytes: PackedByteArray = (
		_current_tree_data.to_byte_array()
	)

	if not _ensure_tree_buffer(tree_bytes.size()):
		return

	if not tree_bytes.is_empty():
		var update_error := rendering_device.buffer_update(
			_tree_buffer_rd,
			0,
			tree_bytes.size(),
			tree_bytes
		)

		if update_error != OK:
			push_error("TreeShadowBaker: Buffer update failed.")
			return

	if not _ensure_uniform_set():
		push_error("TreeShadowBaker: Uniform set creation failed.")
		return

	var push_bytes := PackedByteArray()

	push_bytes.resize(16)

	push_bytes.encode_float(0, _current_origin.x)
	push_bytes.encode_float(4, _current_origin.y)
	push_bytes.encode_float(8, _current_spacing)
	push_bytes.encode_u32(12, tree_count)

	var groups_x: int = ceili(float(side) / 8.0)
	var groups_y: int = ceili(float(side) / 8.0)

	var compute_list := rendering_device.compute_list_begin()

	rendering_device.compute_list_bind_compute_pipeline(
		compute_list,
		compute_pipeline
	)

	rendering_device.compute_list_bind_uniform_set(
		compute_list,
		_uniform_set_rd,
		0
	)

	rendering_device.compute_list_set_push_constant(
		compute_list,
		push_bytes,
		push_bytes.size()
	)

	rendering_device.compute_list_dispatch(
		compute_list,
		groups_x,
		groups_y,
		1
	)

	rendering_device.compute_list_end()

	rendering_device.submit()
	rendering_device.sync()


func readback_mask(side: int) -> Image:
	if not gpu_available or not rendering_device:
		return Image.create(
			side,
			side,
			false,
			Image.FORMAT_RGBA8
		)

	if not mask_output_rd.is_valid():
		return Image.create(
			side,
			side,
			false,
			Image.FORMAT_RGBA8
		)

	if side != _current_resolution:
		push_error("TreeShadowBaker: Readback resolution mismatch.")

		return Image.create(
			side,
			side,
			false,
			Image.FORMAT_RGBA8
		)

	var raw: PackedByteArray = rendering_device.texture_get_data(
		mask_output_rd,
		0
	)

	return Image.create_from_data(
		side,
		side,
		false,
		Image.FORMAT_RGBA8,
		raw
	)


func _free_uniform_set() -> void:
	if not rendering_device:
		return

	if _uniform_set_rd.is_valid():
		rendering_device.free_rid(_uniform_set_rd)
		_uniform_set_rd = RID()


func shutdown() -> void:
	if _is_shutdown:
		return

	_is_shutdown = true
	gpu_available = false

	if not rendering_device:
		return

	_free_uniform_set()

	shadow_mask_tex_rid = RID()

	if _tree_buffer_rd.is_valid():
		rendering_device.free_rid(_tree_buffer_rd)
		_tree_buffer_rd = RID()

	if mask_output_rd.is_valid():
		rendering_device.free_rid(mask_output_rd)
		mask_output_rd = RID()

	if tree_alpha_rd.is_valid():
		rendering_device.free_rid(tree_alpha_rd)
		tree_alpha_rd = RID()

	if tree_sampler_rd.is_valid():
		rendering_device.free_rid(tree_sampler_rd)
		tree_sampler_rd = RID()

	if compute_pipeline.is_valid():
		rendering_device.free_rid(compute_pipeline)
		compute_pipeline = RID()

	if compute_shader.is_valid():
		rendering_device.free_rid(compute_shader)
		compute_shader = RID()

	_tree_buffer_capacity = 0
	_variant_count = 0

	rendering_device.free()
	rendering_device = null
