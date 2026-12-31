extends RefCounted
class_name TreeShadowBaker

# GPU compute-based tree shadow baker.
# Uses RenderingServer.get_rendering_device() to share the main RenderingDevice.

var rendering_device: RenderingDevice = RenderingServer.get_rendering_device()
var gpu_available: bool = rendering_device != null

# Shader / pipeline
var compute_shader: RID
var compute_pipeline: RID

# Textures
var tree_alpha_rd: RID          # Texture2D (RGBA8), all variants stacked
var tree_sampler_rd: RID
var mask_output_rd: RID         # R8G8B8A8_UNORM storage + sampling + copy
var shadow_mask_tex_rid: RID    # exposed Texture2DRD

# Variant metadata: array of {width, height, y_offset} for each variant
var _variant_meta: Array = []

# Settings / push constant
var _current_resolution: int = 128
var _current_origin: Vector2 = Vector2.ZERO
var _current_spacing: float = 0.25
var _current_strength: float = 0.9
var _current_scale: float = 1.0
var _current_tree_data: PackedFloat32Array = PackedFloat32Array()

var _is_shutdown: bool = false

func init_gpu() -> bool:
	if not RenderingServer:
		gpu_available = false
		return false
	rendering_device = RenderingServer.get_rendering_device()
	if not rendering_device:
		gpu_available = false
		return false
	gpu_available = true
	var shader_file = load("res://shaders/compute/tree_shadow_real.glsl")
	if not shader_file:
		gpu_available = false
		return false
	compute_shader = rendering_device.shader_create_from_spirv(shader_file.get_spirv())
	if not compute_shader.is_valid():
		gpu_available = false
		return false
	compute_pipeline = rendering_device.compute_pipeline_create(compute_shader)
	if not compute_pipeline.is_valid():
		gpu_available = false
		return false
	return true

func upload_alpha_array(tree_images: Array) -> bool:
	if not gpu_available or not rendering_device:
		return false
	var alpha_rds: Array = []
	var common_w: int = -1
	var common_h: int = -1
	for tex_path in tree_images:
		var img: Image = tex_path.get_image()
		if img.is_empty():
			return false
		img.decompress()
		img.clear_mipmaps()
		img.convert(Image.FORMAT_RGBA8)
		var w: int = img.get_width()
		var h: int = img.get_height()
		if common_w == -1:
			common_w = w
			common_h = h
		elif common_w != w or common_h != h:
			return false
		# Create texture from the RGBA image (shader will sample .a channel)
		var itex: ImageTexture = ImageTexture.create_from_image(img)
		var rid: RID = itex.get_rid()
		alpha_rds.append(rid)
	if common_w == -1:
		return false
	tree_alpha_rd = alpha_rds[0] if alpha_rds.size() > 0 else RID()
	if not tree_alpha_rd.is_valid():
		gpu_available = false
		return false
	var sampler_state := RDSamplerState.new()
	sampler_state.mag_filter = RenderingDevice.SAMPLER_FILTER_NEAREST
	sampler_state.min_filter = RenderingDevice.SAMPLER_FILTER_NEAREST
	sampler_state.mip_filter = RenderingDevice.SAMPLER_FILTER_NEAREST
	sampler_state.repeat_u = RenderingDevice.SAMPLER_REPEAT_MODE_CLAMP_TO_EDGE
	sampler_state.repeat_v = RenderingDevice.SAMPLER_REPEAT_MODE_CLAMP_TO_EDGE
	tree_sampler_rd = rendering_device.sampler_create(sampler_state)
	return true

func update_resolution(side: int) -> void:
	if not gpu_available or not rendering_device:
		return
	if mask_output_rd.is_valid():
		rendering_device.free_rid(mask_output_rd)
	var tex_format := RDTextureFormat.new()
	tex_format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	tex_format.width = side
	tex_format.height = side
	tex_format.usage_bits = RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_SAMPLING_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT
	mask_output_rd = rendering_device.texture_create(tex_format, RDTextureView.new())
	shadow_mask_tex_rid = mask_output_rd
	_current_resolution = side

func update_settings(origin: Vector2, spacing: float, strength: float, scale: float, tree_data: PackedFloat32Array) -> void:
	if not gpu_available or not rendering_device:
		return
	_current_origin = origin
	_current_spacing = spacing
	_current_strength = strength
	_current_scale = scale
	_current_tree_data = tree_data

func dispatch() -> void:
	if not gpu_available or not rendering_device:
		return
	if not compute_pipeline.is_valid() or not mask_output_rd.is_valid() or not tree_alpha_rd.is_valid():
		return
	var side: int = _current_resolution
	if side <= 0:
		return
	var push_constant: PackedFloat32Array = PackedFloat32Array()
	push_constant.push_back(_current_origin.x)
	push_constant.push_back(_current_origin.y)
	push_constant.push_back(_current_spacing)
	push_constant.push_back(float(_current_tree_data.size() / 8))
	var push_bytes: PackedByteArray = push_constant.to_byte_array()
	# Create storage buffer for tree data
	var tree_data_bytes: PackedByteArray = _current_tree_data.to_byte_array()
	var tree_data_rd: RID = rendering_device.storage_buffer_create(tree_data_bytes.size(), tree_data_bytes)
	var uniforms: Array = []
	var ub := RDUniform.new()
	ub.uniform_type = RenderingDevice.UNIFORM_TYPE_STORAGE_BUFFER
	ub.binding = 0
	ub.add_id(tree_data_rd)
	uniforms.append(ub)
	# Pass the single alpha texture as a sampler2D uniform (binding 1)
	var tu := RDUniform.new()
	tu.uniform_type = RenderingDevice.UNIFORM_TYPE_SAMPLER_WITH_TEXTURE
	tu.binding = 1
	tu.add_id(tree_sampler_rd)
	tu.add_id(tree_alpha_rd)
	uniforms.append(tu)
	var iu := RDUniform.new()
	iu.uniform_type = RenderingDevice.UNIFORM_TYPE_IMAGE
	iu.binding = 2
	iu.add_id(mask_output_rd)
	uniforms.append(iu)
	var set_rid: RID = rendering_device.uniform_set_create(uniforms, compute_shader, 0)
	var groups_x: int = ceil(float(side) / 8.0)
	var groups_y: int = ceil(float(side) / 8.0)
	var list := rendering_device.compute_list_begin()
	rendering_device.compute_list_bind_compute_pipeline(list, compute_pipeline)
	rendering_device.compute_list_bind_uniform_set(list, set_rid, 0)
	rendering_device.compute_list_push_constant(list, push_bytes)
	rendering_device.compute_list_dispatch(list, groups_x, groups_y, 1)
	rendering_device.compute_list_end()
	rendering_device.submit()
	rendering_device.sync()
	rendering_device.free_rid(set_rid)
	rendering_device.free_rid(tree_data_rd)

func readback_mask(side: int) -> Image:
	if not gpu_available or not rendering_device or not mask_output_rd.is_valid():
		return Image.create(side, side, false, Image.FORMAT_RGBA8)
	var raw: PackedByteArray = rendering_device.texture_get_data(mask_output_rd, 0)
	var img: Image = Image.create_from_data(side, side, false, Image.FORMAT_RGBA8, raw)
	return img

func shutdown() -> void:
	if not rendering_device:
		return
	if shadow_mask_tex_rid.is_valid():
		shadow_mask_tex_rid = RID()
	if mask_output_rd.is_valid():
		rendering_device.free_rid(mask_output_rd)
		mask_output_rd = RID()
	if tree_alpha_rd.is_valid():
		rendering_device.free_rid(tree_alpha_rd)
		tree_alpha_rd = RID()
	if tree_sampler_rd.is_valid():
		rendering_device.free_rid(tree_sampler_rd)
		tree_sampler_rd = RID()
	if compute_shader.is_valid():
		rendering_device.free_rid(compute_shader)
		compute_shader = RID()
	if compute_pipeline.is_valid():
		rendering_device.free_rid(compute_pipeline)
		compute_pipeline = RID()
