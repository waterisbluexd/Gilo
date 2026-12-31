extends Node3D

@export var tree_position: Vector3 = Vector3(0.0, 0.0, 0.0)
@export var canopy_width: float = 4.0
@export var tree_height: float = 6.0
@export var sun_direction: Vector3 = Vector3(0.5, 1.0, 0.3)
@export var shadow_resolution: int = 128
@export var shadow_strength: float = 0.9
@export var shadow_length_scale: float = 1.0
@export var preview_enabled: bool = true
@export var world_origin: Vector2 = Vector2(-16.0, -16.0)
@export var world_spacing: float = 0.25

@export var tree_shadows_enabled: bool = true
@export var tree_shadow_color: Color = Color(0.2, 0.25, 0.18)
@export_range(0.0, 1.0, 0.01) var tree_shadow_opacity: float = 0.45
@export var shadow_bounds_debug: bool = false

@export var tree_variant: int = 0

var rendering_device: RenderingDevice
var shadow_shader: RID
var shadow_pipeline: RID
var shadow_texture: RID
var shadow_uniform_buffer: RID
var shadow_set: RID
var tree_texture_rd: RID
var _shadow_image: Image

var preview_rect: TextureRect
var status_label: Label

var shadow_plane: MeshInstance3D
var shadow_plane_mesh: PlaneMesh
var shadow_shader_material: ShaderMaterial
var _shadow_shader_resource
var shadow_image_texture: ImageTexture

var tree_billboard: MeshInstance3D
var sun_light: DirectionalLight3D

@export var last_diagnostics: String = ""

var _gpu_ok := false
var _dirty := true
var _initialized := false
var _shadow_dirty := true

var _last_tree_position: Vector3
var _last_canopy_width: float
var _last_tree_height: float
var _last_sun_direction: Vector3
var _last_resolution: int
var _last_strength: float
var _last_scale: float
var _last_origin: Vector2
var _last_spacing: float
var _last_shadows_enabled: bool
var _last_shadow_color: Color
var _last_shadow_opacity: float
var _last_bounds_debug: bool
var _last_status_text: String = ""
var _last_tree_variant: int

const PACK_SCALE := 1000.0
const SHADOW_PREVIEW_SIZE := 256
const SHADOW_PLANE_Y_OFFSET := 0.01
const ALPHA_SCISSOR_THRESHOLD := 0.5

var _tree_textures: Array = [
	"res://resources/textures/Plants_trees/Tree_type_1.png",
	"res://resources/textures/Plants_trees/Tree_type_3.png",
	"res://resources/textures/Plants_trees/Tree_type_2.png"
]

func _ready() -> void:
	_build_scene()
	_init_gpu()
	if _gpu_ok:
		shadow_plane.set_surface_override_material(0, shadow_shader_material)
		_update_shadow_plane_bounds()
		_regenerate_shadow()
		_shadow_update_texture_uniform()
		_shadow_update_rendering_uniforms()
		_remember_values()
		_remember_rendering_values()
		_dirty = false
		_shadow_dirty = false
	else:
		shadow_plane.visible = false
	_ready_finalize()
	_initialized = true

func _ready_finalize() -> void:
	if not _gpu_ok:
		_update_preview()

func _init_gpu() -> void:
	rendering_device = RenderingServer.create_local_rendering_device()
	if not rendering_device:
		print("ERROR: RenderingDevice not available (headless / no display).")
		return
	var shader_file := load("res://shaders/compute/tree_shadow_real.glsl")
	if not shader_file:
		print("ERROR: Could not load tree_shadow_real.glsl")
		return
	var spirv = shader_file.get_spirv()
	if spirv.compile_error_compute != "":
		print("ERROR: Shadow shader compile error: ", spirv.compile_error_compute)
		return
	shadow_shader = rendering_device.shader_create_from_spirv(spirv)
	if not shadow_shader.is_valid():
		print("ERROR: Failed to create shadow shader RID")
		return
	shadow_pipeline = rendering_device.compute_pipeline_create(shadow_shader)
	if not shadow_pipeline.is_valid():
		print("ERROR: Failed to create shadow compute pipeline")
		return
	_shadow_shader_resource = load("res://shaders/terrain/tree_shadow.gdshader")
	if not _shadow_shader_resource:
		print("ERROR: Could not load tree_shadow.gdshader")
		return
	shadow_shader_material = ShaderMaterial.new()
	shadow_shader_material.shader = _shadow_shader_resource
	_load_tree_texture()
	_gpu_ok = true

func _load_tree_texture() -> void:
	if tree_texture_rd.is_valid():
		rendering_device.free_rid(tree_texture_rd)
		tree_texture_rd = RID()

	var tex_path: String = _tree_textures[0 if tree_variant < 0 else (_tree_textures.size() - 1 if tree_variant > _tree_textures.size() - 1 else tree_variant)]

	var img: Image = Image.new()
	img.load_from_file(tex_path)
	if img.is_empty():
		print("ERROR: Tree texture has no data: ", tex_path)
		return

	img.convert(Image.FORMAT_RGBA8)
	var tex_w: int = img.get_width()
	var tex_h: int = img.get_height()

	var tex_format := RDTextureFormat.new()
	tex_format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	tex_format.width = tex_w
	tex_format.height = tex_h
	tex_format.usage_bits = RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT | RenderingDevice.TEXTURE_USAGE_CAN_UPDATE_BIT

	tree_texture_rd = rendering_device.texture_create(tex_format, RDTextureView.new())
	if not tree_texture_rd.is_valid():
		print("ERROR: Failed to create tree texture RID")
		return

	rendering_device.texture_set_data(tree_texture_rd, img)

func _build_scene() -> void:
	var ground := MeshInstance3D.new()
	ground.name = "GroundPlane"
	var plane := PlaneMesh.new()
	plane.size = Vector2(64.0, 64.0)
	ground.mesh = plane
	var gm := StandardMaterial3D.new()
	gm.albedo_color = Color(0.18, 0.32, 0.18)
	ground.material_override = gm
	add_child(ground)

	var env := Environment.new()
	env.background_mode = Environment.BG_COLOR
	env.background_color = Color(0.10, 0.12, 0.16)
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)

	var camera := Camera3D.new()
	camera.name = "ValidationCamera"
	add_child(camera)
	camera.projection = Camera3D.PROJECTION_ORTHOGONAL
	camera.size = 32.0
	camera.global_position = Vector3(8.0, 12.0, 8.0)
	camera.look_at(Vector3.ZERO, Vector3.UP)
	camera.set_current(true)

	sun_light = DirectionalLight3D.new()
	sun_light.name = "SunLight"
	add_child(sun_light)
	sun_light.shadow_enabled = false
	_update_sun_orientation()

	tree_billboard = MeshInstance3D.new()
	tree_billboard.name = "TreeBillboard"
	var billboard_mesh := PlaneMesh.new()
	billboard_mesh.size = Vector2(canopy_width, canopy_width)
	tree_billboard.mesh = billboard_mesh
	var billboard_mat := ShaderMaterial.new()
	billboard_mat.shader = load("res://shaders/tree_billboard.gdshader")
	billboard_mat.set_shader_parameter("albedo_tex", load(_tree_textures[0 if tree_variant < 0 else (_tree_textures.size() - 1 if tree_variant > _tree_textures.size() - 1 else tree_variant)]))
	billboard_mat.set_shader_parameter("alpha_scissor_threshold", ALPHA_SCISSOR_THRESHOLD)
	billboard_mat.set_shader_parameter("color_overlay_enabled", false)
	tree_billboard.material_override = billboard_mat
	add_child(tree_billboard)
	_update_marker()

	shadow_plane = MeshInstance3D.new()
	shadow_plane.name = "ShadowPlane"
	shadow_plane_mesh = PlaneMesh.new()
	shadow_plane_mesh.size = Vector2(32.0, 32.0)
	shadow_plane.mesh = shadow_plane_mesh
	add_child(shadow_plane)
	shadow_plane.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF

	var layer := CanvasLayer.new()
	layer.name = "PreviewLayer"
	add_child(layer)

	var rect := TextureRect.new()
	rect.name = "ShadowPreview"
	rect.stretch_mode = TextureRect.STRETCH_SCALE
	rect.custom_minimum_size = Vector2(SHADOW_PREVIEW_SIZE, SHADOW_PREVIEW_SIZE)
	rect.size = Vector2(SHADOW_PREVIEW_SIZE, SHADOW_PREVIEW_SIZE)
	rect.anchor_left = 0.0
	rect.anchor_top = 0.0
	rect.anchor_right = 0.0
	rect.anchor_bottom = 0.0
	rect.offset_left = 16.0
	rect.offset_top = 16.0
	rect.offset_right = 16.0 + SHADOW_PREVIEW_SIZE
	rect.offset_bottom = 16.0 + SHADOW_PREVIEW_SIZE
	layer.add_child(rect)
	preview_rect = rect
	preview_rect.visible = preview_enabled

	var label := Label.new()
	label.name = "StatusLabel"
	label.custom_minimum_size = Vector2(300, 24)
	label.anchor_left = 0.0
	label.anchor_top = 0.0
	label.anchor_right = 0.0
	label.anchor_bottom = 0.0
	label.offset_left = 16.0
	label.offset_top = 16.0 + SHADOW_PREVIEW_SIZE + 8.0
	label.offset_right = 16.0 + 300.0
	label.offset_bottom = 16.0 + SHADOW_PREVIEW_SIZE + 8.0 + 24.0
	layer.add_child(label)
	status_label = label
	_update_status_label("Initializing...")

func _update_status_label(text: String) -> void:
	_last_status_text = text
	if status_label:
		if shadow_bounds_debug:
			var side: int = max(1, min(512, shadow_resolution))
			var mask_size := float(side) * world_spacing
			status_label.text = text + " | bounds: (" + str(world_origin.x) + ", " + str(world_origin.y) + ") size=" + str(mask_size)
		else:
			status_label.text = text

func _update_sun_orientation() -> void:
	if not sun_light:
		return
	if sun_direction.length() < 0.001:
		return
	var sun_dir := sun_direction.normalized()
	var target := sun_light.global_position - sun_dir
	var up := Vector3.UP
	if abs(sun_dir.y) > 0.999:
		up = Vector3.FORWARD
	sun_light.look_at(target, up)

func _update_marker() -> void:
	if not tree_billboard:
		return
	var tex_path: String = _tree_textures[0 if tree_variant < 0 else (_tree_textures.size() - 1 if tree_variant > _tree_textures.size() - 1 else tree_variant)]
	var img: Image = Image.new()
	img.load_from_file(tex_path)
	if not img.is_empty():
		var aspect := float(img.get_width()) / float(img.get_height())
		var bb_mesh := tree_billboard.mesh
		if bb_mesh:
			bb_mesh.size = Vector2(canopy_width, canopy_width / aspect)
	tree_billboard.global_position = tree_position + Vector3(0.0, tree_height * 0.5, 0.0)

func _values_changed() -> bool:
	if _last_tree_position != tree_position: return true
	if _last_canopy_width != canopy_width: return true
	if _last_tree_height != tree_height: return true
	if _last_sun_direction != sun_direction: return true
	if _last_resolution != shadow_resolution: return true
	if _last_strength != shadow_strength: return true
	if _last_scale != shadow_length_scale: return true
	if _last_origin != world_origin: return true
	if _last_spacing != world_spacing: return true
	return false

func _shadow_rendering_changed() -> bool:
	if _last_shadows_enabled != tree_shadows_enabled: return true
	if _last_shadow_color != tree_shadow_color: return true
	if _last_shadow_opacity != tree_shadow_opacity: return true
	return false

func _remember_values() -> void:
	_last_tree_position = tree_position
	_last_canopy_width = canopy_width
	_last_tree_height = tree_height
	_last_sun_direction = sun_direction
	_last_resolution = shadow_resolution
	_last_strength = shadow_strength
	_last_scale = shadow_length_scale
	_last_origin = world_origin
	_last_spacing = world_spacing

func _remember_rendering_values() -> void:
	_last_shadows_enabled = tree_shadows_enabled
	_last_shadow_color = tree_shadow_color
	_last_shadow_opacity = tree_shadow_opacity

func _pack_float(value: float) -> PackedByteArray:
	var i := int(value * PACK_SCALE)
	var ba := PackedByteArray()
	ba.push_back(i & 0xFF)
	ba.push_back((i >> 8) & 0xFF)
	ba.push_back((i >> 16) & 0xFF)
	ba.push_back((i >> 24) & 0xFF)
	return ba

func _pack_settings() -> PackedByteArray:
	var side: int = max(1, min(512, shadow_resolution))
	var strength: float = max(0.0, min(1.0, shadow_strength))
	var tex_path: String = _tree_textures[0 if tree_variant < 0 else (_tree_textures.size() - 1 if tree_variant > _tree_textures.size() - 1 else tree_variant)]
	var tex_resource = load(tex_path)
	var tex_w: int = 64
	var tex_h: int = 64
	var img: Image = Image.new()
	img.load_from_file(tex_path)
	if not img.is_empty():
		tex_w = img.get_width()
		tex_h = img.get_height()

	var values := [
		world_origin.x, world_origin.y, world_spacing, float(side),
		sun_direction.x, sun_direction.y, sun_direction.z,
		tree_height, shadow_length_scale, strength,
		tree_position.x, tree_position.z, canopy_width,
		float(tex_w), float(tex_h), 0.0, 0.0
	]
	var ba := PackedByteArray()
	for v in values:
		var bytes := _pack_float(v)
		ba.push_back(bytes[0])
		ba.push_back(bytes[1])
		ba.push_back(bytes[2])
		ba.push_back(bytes[3])
	return ba

func _upscale_nearest(img: Image, target: int) -> Image:
	var out := img.duplicate()
	out.resize(target, target, Image.INTERPOLATE_NEAREST)
	return out

func _update_shadow_plane_bounds() -> void:
	if not shadow_plane or not shadow_plane_mesh:
		return
	var side: int = max(1, min(512, shadow_resolution))
	if world_spacing <= 0:
		world_spacing = 0.25
	var mask_world_size := float(side) * world_spacing
	if mask_world_size <= 0:
		return
	shadow_plane_mesh.size = Vector2(mask_world_size, mask_world_size)
	var mask_center := world_origin + Vector2(mask_world_size * 0.5, mask_world_size * 0.5)
	shadow_plane.global_position = Vector3(mask_center.x, SHADOW_PLANE_Y_OFFSET, mask_center.y)

func _shadow_update_texture_uniform() -> void:
	if not shadow_shader_material or not shadow_image_texture:
		return
	shadow_shader_material.set_shader_parameter("shadow_mask", shadow_image_texture)

func _shadow_update_rendering_uniforms() -> void:
	if not shadow_shader_material:
		return
	var sun_valid := sun_direction.length() > 0.001
	var sun_here := tree_shadows_enabled and sun_valid and sun_direction.y > 0.001
	shadow_shader_material.set_shader_parameter("shadow_enabled", sun_here)
	shadow_shader_material.set_shader_parameter("shadow_color", tree_shadow_color)
	shadow_shader_material.set_shader_parameter("shadow_opacity", tree_shadow_opacity)
	shadow_shader_material.set_shader_parameter("mask_origin", world_origin)
	shadow_shader_material.set_shader_parameter("mask_size", float(max(1, min(512, shadow_resolution))) * world_spacing)

func _regenerate_shadow() -> void:
	if not _gpu_ok:
		_update_status_label("GPU unavailable")
		return
	if not rendering_device or not shadow_pipeline:
		_update_status_label("GPU not ready")
		return

	_cleanup_dynamic_resources()

	var side: int = max(1, min(512, shadow_resolution))

	var tex_format := RDTextureFormat.new()
	tex_format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	tex_format.width = side
	tex_format.height = side
	tex_format.usage_bits = RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT

	shadow_texture = rendering_device.texture_create(tex_format, RDTextureView.new())
	if not shadow_texture.is_valid():
		print("ERROR: Failed to create shadow texture")
		_update_status_label("Texture creation failed")
		return

	_load_tree_texture()

	var ba := _pack_settings()
	shadow_uniform_buffer = rendering_device.uniform_buffer_create(ba.size(), ba)
	if not shadow_uniform_buffer.is_valid():
		print("ERROR: Failed to create uniform buffer")
		_update_status_label("Uniform buffer creation failed")
		return

	var ub := RDUniform.new()
	ub.uniform_type = RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER
	ub.binding = 1
	ub.add_id(shadow_uniform_buffer)

	var tu := RDUniform.new()
	tu.uniform_type = RenderingDevice.UNIFORM_TYPE_IMAGE
	tu.binding = 2
	tu.add_id(shadow_texture)

	var ttu := RDUniform.new()
	ttu.uniform_type = RenderingDevice.UNIFORM_TYPE_TEXTURE
	ttu.binding = 3
	ttu.add_id(tree_texture_rd)

	shadow_set = rendering_device.uniform_set_create([ub, tu, ttu], shadow_shader, 0)
	if not shadow_set.is_valid():
		print("ERROR: Failed to create uniform set")
		_update_status_label("Uniform set creation failed")
		return

	var groups_x := ceili(float(side) / 8.0)
	var groups_y := ceili(float(side) / 8.0)

	var list := rendering_device.compute_list_begin()
	rendering_device.compute_list_bind_compute_pipeline(list, shadow_pipeline)
	rendering_device.compute_list_bind_uniform_set(list, shadow_set, 0)
	rendering_device.compute_list_dispatch(list, groups_x, groups_y, 1)
	rendering_device.compute_list_end()

	rendering_device.submit()
	rendering_device.sync()

	_shadow_image = Image.create_from_data(side, side, false, Image.FORMAT_RGBA8, rendering_device.texture_get_data(shadow_texture, 0))
	_diagnose_mask(side)

	shadow_image_texture = ImageTexture.create_from_image(_shadow_image)
	_shadow_update_texture_uniform()

	var preview_image := _upscale_nearest(_shadow_image, SHADOW_PREVIEW_SIZE)
	var preview_tex := ImageTexture.create_from_image(preview_image)
	if preview_rect:
		preview_rect.texture = preview_tex

	_update_status_label("Shadow generated: " + str(side) + "x" + str(side))

func _diagnose_mask(side: int) -> void:
	var non_zero := 0
	var max_intensity: float = 0.0
	var min_x := side
	var max_x := -1
	var min_y := side
	var max_y := -1
	var sum_x: float = 0.0
	var sum_y: float = 0.0

	for y in range(side):
		for x in range(side):
			var v := _shadow_image.get_pixel(x, y).r
			if v > 0.01:
				non_zero += 1
				max_intensity = max(max_intensity, v)
				sum_x += float(x)
				sum_y += float(y)
				min_x = min(min_x, x)
				max_x = max(max_x, x)
				min_y = min(min_y, y)
				max_y = max(max_y, y)

	if non_zero == 0:
		last_diagnostics = "non_zero=0/" + str(side * side) + " max=0.0 dir_ok=false"
		_update_status_label("Shadow: empty (strength=0)")
		return

	var cx: float = sum_x / float(non_zero)
	var cy: float = sum_y / float(non_zero)
	var bbox_w: float = float(max_x - min_x + 1)
	var bbox_h: float = float(max_y - min_y + 1)

	var sp: float = world_spacing
	var ox: float = world_origin.x
	var oz: float = world_origin.y
	var sun_dir_raw := Vector3(sun_direction.x, sun_direction.y, sun_direction.z)
	var sun_len: float = sun_dir_raw.length()
	var sun_dir := sun_dir_raw
	if sun_len > 0.001:
		sun_dir = sun_dir_raw / sun_len
	var sun_xz := Vector2(sun_dir.x, sun_dir.z)
	var sun_h: float = sun_xz.length()
	var sun_v: float = abs(sun_dir.y)
	var tree_h: float = tree_height
	var shadow_len: float = tree_h * (sun_h / max(sun_v, 0.001)) * shadow_length_scale
	var cw_world: float = canopy_width
	var max_len: float = max(cw_world, tree_h) * 4.0
	shadow_len = clamp(shadow_len, 0.0, max_len)
	var shadow_dir := Vector2(1.0, 0.0)
	if sun_h > 0.001:
		shadow_dir = -sun_xz.normalized()
	var expected_center_x: float = (tree_position.x - ox + shadow_dir.x * (shadow_len * 0.5)) / sp
	var expected_center_y: float = (tree_position.z - oz + shadow_dir.y * (shadow_len * 0.5)) / sp

	var dx: float = cx - expected_center_x
	var dy: float = cy - expected_center_y
	var disp_err: float = sqrt(dx * dx + dy * dy)

	var direction_ok: bool = true
	if sun_h > 0.001 and non_zero > 4:
		var exp_dir := -sun_xz.normalized()
		var obs_dir := Vector2(cx - (tree_position.x - ox) / sp, cy - (tree_position.z - oz) / sp)
		if obs_dir.length() > 1.0:
			obs_dir = obs_dir.normalized()
			var dot: float = exp_dir.dot(obs_dir)
			direction_ok = dot > 0.5

	var s := ""
	s += "non_zero=" + str(non_zero) + "/" + str(side * side)
	s += " max=" + str(max_intensity)
	s += " centroid=(" + str(cx) + "," + str(cy) + ")"
	s += " bbox=" + str(bbox_w) + "x" + str(bbox_h)
	s += " exp=(" + str(expected_center_x) + "," + str(expected_center_y) + ")"
	s += " err=" + str(disp_err) + " dir_ok=" + str(direction_ok)
	last_diagnostics = s
	_update_status_label("Shadow: " + str(non_zero) + " px, max=" + str(max_intensity) + " dir_ok=" + str(direction_ok))

func _cleanup_dynamic_resources() -> void:
	if not rendering_device:
		return
	if shadow_set.is_valid():
		rendering_device.free_rid(shadow_set)
		shadow_set = RID()
	if shadow_texture.is_valid():
		rendering_device.free_rid(shadow_texture)
		shadow_texture = RID()
	if shadow_uniform_buffer.is_valid():
		rendering_device.free_rid(shadow_uniform_buffer)
		shadow_uniform_buffer = RID()
	if tree_texture_rd.is_valid():
		rendering_device.free_rid(tree_texture_rd)
		tree_texture_rd = RID()

func _cleanup_all_resources() -> void:
	_cleanup_dynamic_resources()
	if not rendering_device:
		return
	if shadow_pipeline.is_valid():
		rendering_device.free_rid(shadow_pipeline)
		shadow_pipeline = RID()
	if shadow_shader.is_valid():
		rendering_device.free_rid(shadow_shader)
		shadow_shader = RID()

func _process(_delta: float) -> void:
	if not _initialized:
		return
	_update_preview()
	if tree_billboard:
		if _last_tree_position != tree_position or _last_tree_height != tree_height or _last_canopy_width != canopy_width:
			_update_marker()
	if sun_light:
		if _last_sun_direction != sun_direction:
			_update_sun_orientation()
	if _last_bounds_debug != shadow_bounds_debug:
		_last_bounds_debug = shadow_bounds_debug
		_update_status_label(_last_status_text)
	if _last_tree_variant != tree_variant:
		_last_tree_variant = tree_variant
		_dirty = true
		_shadow_dirty = true
	var needs_regen := _gpu_ok and (_dirty or _values_changed())
	if needs_regen:
		_update_shadow_plane_bounds()
		_regenerate_shadow()
		_dirty = false
		_remember_values()
	if _shadow_dirty or _shadow_rendering_changed():
		_shadow_update_rendering_uniforms()
		_shadow_dirty = false
		_remember_rendering_values()

func _update_preview() -> void:
	if preview_rect:
		preview_rect.visible = preview_enabled and _shadow_image != null

func _notification(what: int) -> void:
	if what == Node.NOTIFICATION_EXIT_TREE:
		_cleanup_all_resources()
		if rendering_device:
			rendering_device.free()
			rendering_device = null
