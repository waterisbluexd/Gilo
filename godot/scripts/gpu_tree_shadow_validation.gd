extends Node3D

# Isolated GPU tree-shadow validation (proof of concept only).
# Not connected to the main game. Does not modify pixel_setup.gd,
# pixel_terrain.gdshader, or any existing terrain/water/sunlight code.
#
# GPU readback is used here to verify output. This is a validation-only
# path and is not part of the production architecture.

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

var rendering_device: RenderingDevice
var shadow_shader: RID
var shadow_pipeline: RID
var shadow_texture: RID
var shadow_uniform_buffer: RID
var shadow_set: RID
var _shadow_image: Image

var preview_rect: TextureRect
var preview_visible := true

var _dirty := true
var _last_tree_position: Vector3
var _last_canopy_width: float
var _last_tree_height: float
var _last_sun_direction: Vector3
var _last_resolution: int
var _last_strength: float
var _last_scale: float
var _last_origin: Vector2
var _last_spacing: float

const PACK_SCALE = 1000.0

func _ready() -> void:
	rendering_device = RenderingServer.create_local_rendering_device()
	if not rendering_device:
		print("ERROR: RenderingDevice not available (headless / no display). GPU shadow validation cannot run.")
		return
	_init_shader()
	_build_scene()
	_regenerate_shadow()

func _init_shader() -> void:
	var shader_file := load("res://shaders/compute/tree_shadow_validation.glsl")
	if not shader_file:
		print("ERROR: Could not load tree_shadow_validation.glsl")
		return
	var spirv = shader_file.get_spirv()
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

	print("GPU tree-shadow validation shader initialized")

func _build_scene() -> void:
	# Ground plane
	var ground := MeshInstance3D.new()
	ground.name = "GroundPlane"
	var plane := PlaneMesh.new()
	plane.size = Vector2(64.0, 64.0)
	ground.mesh = plane
	var gm := StandardMaterial3D.new()
	gm.albedo_color = Color(0.2, 0.35, 0.2)
	ground.material_override = gm
	add_child(ground)

	# Sunlight reference
	var sun := DirectionalLight3D.new()
	sun.name = "SunLight"
	sun.look_at(tree_position + sun_direction, Vector3.UP)
	add_child(sun)

	# Tree marker (canopy representation)
	var tree_marker := MeshInstance3D.new()
	tree_marker.name = "TreeMarker"
	var sphere := SphereMesh.new()
	sphere.radius = canopy_width * 0.5
	tree_marker.mesh = sphere
	tree_marker.global_position = tree_position + Vector3(0.0, tree_height * 0.5, 0.0)
	var tm := StandardMaterial3D.new()
	tm.albedo_color = Color(0.1, 0.5, 0.1)
	tree_marker.material_override = tm
	add_child(tree_marker)

	# Camera
	var camera := Camera3D.new()
	camera.name = "ValidationCamera"
	camera.global_position = Vector3(12.0, 12.0, 12.0)
	camera.look_at(Vector3(0.0, 0.0, 0.0))
	add_child(camera)

	# 2D preview layer
	var layer := CanvasLayer.new()
	layer.name = "PreviewLayer"
	var rect := TextureRect.new()
	rect.name = "ShadowPreview"
	rect.stretch_mode = TextureRect.STRETCH_SCALE
	rect.min_size = Vector2(256, 256)
	rect.custom_minimum_size = Vector2(256, 256)
	layer.add_child(rect)
	add_child(layer)
	preview_rect = rect
	preview_rect.visible = preview_enabled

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

func _pack_float(value: float) -> PackedByteArray:
	var i := int(value * PACK_SCALE)
	var ba := PackedByteArray()
	ba.push_back(i & 0xFF)
	ba.push_back((i >> 8) & 0xFF)
	ba.push_back((i >> 16) & 0xFF)
	ba.push_back((i >> 24) & 0xFF)
	return ba

func _pack_settings() -> PackedByteArray:
	# Build settings as contiguous 4-byte scaled ints (std140: 4-byte aligned).
	var values := [
		world_origin.x, world_origin.y, world_spacing, float(shadow_resolution),
		sun_direction.x, sun_direction.y, sun_direction.z,
		tree_height, shadow_length_scale, shadow_strength,
		tree_position.x, tree_position.z, canopy_width,
		0.0, 0.0, 0.0
	]
	var ba := PackedByteArray()
	for v in values:
		var bytes := _pack_float(v)
		ba.push_back(bytes[0])
		ba.push_back(bytes[1])
		ba.push_back(bytes[2])
		ba.push_back(bytes[3])
	return ba

func _regenerate_shadow() -> void:
	if not rendering_device or not shadow_pipeline:
		return
	_cleanup_resources()

	var side: int = clamp(shadow_resolution, 1, 512)
	var tex_format := RDTextureFormat.new()
	tex_format.format = RenderingDevice.DATA_FORMAT_R8G8B8A8_UNORM
	tex_format.width = side
	tex_format.height = side
	tex_format.usage_bits = RenderingDevice.TEXTURE_USAGE_STORAGE_BIT | RenderingDevice.TEXTURE_USAGE_CAN_COPY_FROM_BIT

	shadow_texture = rendering_device.texture_create(tex_format, RDTextureView.new())
	if not shadow_texture.is_valid():
		print("ERROR: Failed to create shadow texture")
		return

	var ba := _pack_settings()
	shadow_uniform_buffer = rendering_device.uniform_buffer_create(ba.size(), ba)
	if not shadow_uniform_buffer.is_valid():
		print("ERROR: Failed to create uniform buffer")
		return

	var ub := RDUniform.new()
	ub.uniform_type = RenderingDevice.UNIFORM_TYPE_UNIFORM_BUFFER
	ub.binding = 1
	ub.add_id(shadow_uniform_buffer)

	var tu := RDUniform.new()
	tu.uniform_type = RenderingDevice.UNIFORM_TYPE_IMAGE
	tu.binding = 2
	tu.add_id(shadow_texture)

	shadow_set = rendering_device.uniform_set_create([ub, tu], shadow_shader, 0)
	if not shadow_set.is_valid():
		print("ERROR: Failed to create uniform set")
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

	# GPU readback (validation-only path, not for production).
	_shadow_image = Image.create_from_data(side, side, false, Image.FORMAT_RGBA8, rendering_device.texture_get_data(shadow_texture, 0))
	var tex := ImageTexture.create_from_image(_shadow_image)
	if preview_rect:
		preview_rect.texture = tex

	print("Shadow regenerated: res=", side, " tree=", tree_position, " sun=", sun_direction)

func _cleanup_resources() -> void:
	var rids := [shadow_uniform_buffer, shadow_texture, shadow_set]
	for rid in rids:
		if rid.is_valid():
			rendering_device.free_rid(rid)
	shadow_uniform_buffer = RID()
	shadow_texture = RID()
	shadow_set = RID()

func _process(delta: float) -> void:
	if not rendering_device:
		return
	if _dirty or _values_changed():
		_regenerate_shadow()
		_dirty = false
		_remember_values()
	_update_preview()

func _update_preview() -> void:
	if preview_rect:
		preview_rect.visible = preview_enabled and _shadow_image != null

func _notification(what: int) -> void:
	if what == Node.NOTIFICATION_EXIT_TREE:
		_cleanup_resources()
		if rendering_device:
			rendering_device.free()
			rendering_device = null
