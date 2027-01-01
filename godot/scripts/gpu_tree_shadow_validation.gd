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

@export var use_gpu: bool = false

@export var run_parity_test: bool = false

var preview_rect: TextureRect
var status_label: Label

var shadow_plane: MeshInstance3D
var shadow_plane_mesh: PlaneMesh
var shadow_shader_material: ShaderMaterial
var _shadow_shader_resource
var shadow_image_texture: ImageTexture
var _shadow_image: Image

var tree_billboard: MeshInstance3D
var sun_light: DirectionalLight3D

# GPU compute baker
var shadow_baker
var _baker_initialized: bool = false

@export var last_diagnostics: String = ""

var _initialized := false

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
var _last_shadows_enabled: bool
var _last_shadow_color: Color
var _last_shadow_opacity: float
var _last_bounds_debug: bool
var _last_status_text: String = ""
var _last_tree_variant: int

const SHADOW_PREVIEW_SIZE := 256
const SHADOW_PLANE_Y_OFFSET := 0.01
const ALPHA_SCISSOR_THRESHOLD := 0.5
const PACK_SCALE := 1000.0

var _tree_textures: Array = [
	"res://resources/textures/Plants_trees/Tree_type_1.png",
	"res://resources/textures/Plants_trees/Tree_type_3.png",
	"res://resources/textures/Plants_trees/Tree_type_2.png"
]

var _texture_cache: Dictionary = {}
var _texture_images: Dictionary = {}
var _gpu_textures_uploaded: bool = false

func _cache_tree_textures() -> bool:
	for tex_path in _tree_textures:
		if not _texture_cache.has(tex_path):
			_texture_cache[tex_path] = load(tex_path)
		var tex_resource = _texture_cache[tex_path]
		if not tex_resource:
			push_error("GPU shadow validation: Could not load tree texture: " + tex_path)
			return false

		var img: Image = tex_resource.get_image()
		if not img or img.is_empty():
			push_error("GPU shadow validation: Tree texture has no image data: " + tex_path)
			return false
		img = img.duplicate()
		img.decompress()
		img.convert(Image.FORMAT_RGBA8)
		_texture_images[tex_path] = img
	return true

func _ready() -> void:
	_init_shader()
	_build_scene()
	if _shadow_shader_resource:
		shadow_plane.set_surface_override_material(0, shadow_shader_material)
		_update_shadow_plane_bounds()
		if not _cache_tree_textures():
			use_gpu = false
		_load_tree_texture()
		_update_billboard_material()
		if use_gpu:
			var baker_script = load("res://scripts/tree_shadow_baker.gd")
			shadow_baker = baker_script.new()
			if shadow_baker.init_gpu():
				_baker_initialized = true
				var tex_array: Array = []
				for tex_path in _tree_textures:
					tex_array.append(_texture_cache[tex_path])
				if tex_array.size() == 3 and shadow_baker.upload_alpha_array(tex_array):
					_gpu_textures_uploaded = true
				else:
					push_error(
						"GPU shadow validation: Texture upload failed; "
						+ "falling back to CPU."
					)
					shadow_baker.shutdown()
					_baker_initialized = false
					print("GPU texture upload failed, falling back to CPU")
			else:
				shadow_baker = null
				_baker_initialized = false
				print("GPU not available, falling back to CPU")
		_regenerate_shadow()
		_shadow_update_rendering_uniforms()
		_remember_values()
		_remember_rendering_values()
		_dirty = false
		_ready_finalize()
		_initialized = true
	else:
		shadow_plane.visible = false
	_ready_finalize()
	_initialized = true

func _ready_finalize() -> void:
	_update_preview()

func _init_shader() -> void:
	_shadow_shader_resource = load("res://shaders/terrain/tree_shadow.gdshader")
	if not _shadow_shader_resource:
		print("ERROR: Could not load tree_shadow.gdshader")
		return
	shadow_shader_material = ShaderMaterial.new()
	shadow_shader_material.shader = _shadow_shader_resource

func _get_texture_index(variant: int) -> int:
	return 0 if variant < 0 else (_tree_textures.size() - 1 if variant > _tree_textures.size() - 1 else variant)

func _load_tree_texture() -> void:
	var idx: int = _get_texture_index(tree_variant)
	var tex_path: String = _tree_textures[idx]

	if not _texture_cache.has(tex_path):
		_texture_cache[tex_path] = load(tex_path)
	var tex_resource = _texture_cache[tex_path]
	if not tex_resource:
		print("ERROR: Could not load tree texture: ", tex_path)
		return

	var img: Image = tex_resource.get_image()
	if img.is_empty():
		print("ERROR: Tree texture has no data: ", tex_path)
		return
	img.decompress()
	img.convert(Image.FORMAT_RGBA8)
	_texture_images[tex_path] = img
	_update_billboard_material()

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

	tree_billboard = MeshInstance3D.new()
	tree_billboard.name = "TreeBillboard"
	_update_billboard_mesh()
	_update_billboard_material()
	add_child(tree_billboard)
	tree_billboard.global_position = tree_position + Vector3(0.0, tree_height * 0.5, 0.0)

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

func _get_texture_aspect() -> float:
	var idx: int = _get_texture_index(tree_variant)
	var tex_path: String = _tree_textures[idx]
	if _texture_cache.has(tex_path):
		var tex_resource = _texture_cache[tex_path]
		if tex_resource:
			var img: Image = tex_resource.get_image()
			if not img.is_empty():
				return float(img.get_width()) / float(img.get_height())
	return 1.0

func _compute_shadow_params() -> Dictionary:
	# Shared sun projection for CPU and GPU backends.
	# Returns: shadow_dir (away from sun), shadow_len, cw_world, sun_h, sun_v
	var sun_dir_raw := Vector3(sun_direction.x, sun_direction.y, sun_direction.z)
	var sun_len: float = sun_dir_raw.length()
	var sun_dir := sun_dir_raw
	if sun_len > 0.001:
		sun_dir = sun_dir_raw / sun_len
	var sun_xz := Vector2(sun_dir.x, sun_dir.z)
	var sun_h: float = sun_xz.length()
	var sun_v: float = abs(sun_dir.y)
	var shadow_len: float = tree_height * (sun_h / max(sun_v, 0.001)) * shadow_length_scale
	var max_len: float = max(canopy_width, tree_height) * 4.0
	shadow_len = clamp(shadow_len, 0.0, max_len)
	var shadow_dir := Vector2(1.0, 0.0)
	if sun_h > 0.001:
		shadow_dir = -sun_xz.normalized()
	var result := {
		"shadow_dir": shadow_dir,
		"shadow_len": shadow_len,
		"cw_world": canopy_width,
		"sun_h": sun_h,
		"sun_v": sun_v,
	}
	return result

func _update_billboard_mesh() -> void:
	if not tree_billboard:
		return
	var mesh := tree_billboard.mesh
	if not mesh:
		mesh = PlaneMesh.new()
		tree_billboard.mesh = mesh
	# Billboard mesh is centered at its origin. Set height = tree_height so that
	# when positioned at tree_position.y + tree_height * 0.5, the bottom sits at tree_position.y.
	mesh.size = Vector2(canopy_width, tree_height)

func _update_billboard_material() -> void:
	if not tree_billboard:
		return
	var idx: int = _get_texture_index(tree_variant)
	var tex_path: String = _tree_textures[idx]
	if _texture_cache.has(tex_path):
		var tex_resource = _texture_cache[tex_path]
		if tex_resource:
			var mat = tree_billboard.get_surface_override_material(0)
			if not mat:
				mat = ShaderMaterial.new()
				mat.shader = load("res://shaders/tree_billboard.gdshader")
				tree_billboard.set_surface_override_material(0, mat)
			mat.set_shader_parameter("albedo_tex", tex_resource)
			mat.set_shader_parameter("alpha_scissor_threshold", ALPHA_SCISSOR_THRESHOLD)
			mat.set_shader_parameter("color_overlay_enabled", false)

func _update_marker() -> void:
	_update_billboard_mesh()
	_update_billboard_material()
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
	var idx: int = _get_texture_index(tree_variant)
	var tex_path: String = _tree_textures[idx]
	var tex_w: int = 64
	var tex_h: int = 64
	if _texture_images.has(tex_path):
		var img: Image = _texture_images[tex_path]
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
	# Always use shadow_image_texture (created from GPU readback via ImageTexture.create_from_image),
	# which is compatible with the main renderer. shadow_baker.shadow_mask_tex_rid is from a local
	# RenderingDevice and cannot be used by the main ShaderMaterial.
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

func _compute_shadow_mask() -> Image:
	var side: int = max(1, min(512, shadow_resolution))
	var sp: float = world_spacing
	var ox: float = world_origin.x
	var oz: float = world_origin.y

	var idx: int = _get_texture_index(tree_variant)
	var tex_path: String = _tree_textures[idx]
	var tex_resource = _texture_cache[tex_path]
	var tree_img: Image = tex_resource.get_image()
	tree_img.decompress()
	tree_img.convert(Image.FORMAT_RGBA8)
	var tex_w: int = tree_img.get_width()
	var tex_h: int = tree_img.get_height()
	var cw_world: float = canopy_width

	var sun_dir_raw := Vector3(sun_direction.x, sun_direction.y, sun_direction.z)
	var sun_len: float = sun_dir_raw.length()
	var sun_dir := sun_dir_raw
	if sun_len > 0.001:
		sun_dir = sun_dir_raw / sun_len
	var sun_xz := Vector2(sun_dir.x, sun_dir.z)
	var sun_h: float = sun_xz.length()
	var sun_v: float = abs(sun_dir.y)

	var shadow_len: float = tree_height * (sun_h / max(sun_v, 0.001)) * shadow_length_scale
	var max_len: float = max(cw_world, tree_height) * 4.0
	shadow_len = clamp(shadow_len, 0.0, max_len)
	var shadow_dir := Vector2(1.0, 0.0)
	if sun_h > 0.001:
		shadow_dir = -sun_xz.normalized()
	var shadow_perp := Vector2(-shadow_dir.y, shadow_dir.x)

	var mask := Image.create(side, side, false, Image.FORMAT_RGBA8)

	for y in range(side):
		for x in range(side):
			# Pixel center convention
			var world_x: float = ox + (float(x) + 0.5) * sp
			var world_z: float = oz + (float(y) + 0.5) * sp

			var d_x: float = world_x - tree_position.x
			var d_z: float = world_z - tree_position.z

			# Project into shadow-aligned coordinates
			# shadow_dir points away from sun (from tree base to shadow tip)
			var along: float = d_x * shadow_dir.x + d_z * shadow_dir.y
			var perp: float = d_x * shadow_perp.x + d_z * shadow_perp.y

			# Check if pixel is within shadow extent
			if along < 0.0 or along > shadow_len:
				mask.set_pixel(x, y, Color(0, 0, 0, 0))
				continue
			if abs(perp) > cw_world * 0.5:
				mask.set_pixel(x, y, Color(0, 0, 0, 0))
				continue

			# Map to tree texture UV:
			# u = 0 at trunk base (shadow start), u = 1 at canopy top (shadow tip)
			# v = 0 at left edge, v = 1 at right edge
			var u: float = along / max(shadow_len, 0.0001)
			var v: float = (perp + cw_world * 0.5) / max(cw_world, 0.0001)

			u = clamp(u, 0.0, 1.0)
			v = clamp(v, 0.0, 1.0)

			# Sample tree texture alpha:
			# texture u (horizontal) <- shadow width (perp)
			# texture v (vertical, 0=top/canopy, 1=bottom/trunk) <- shadow length (along)
			var texel_x: int = int(v * (tex_w - 1))
			var texel_y: int = int((1.0 - u) * (tex_h - 1))  # invert: u=0(base)=trunk(bottom of texture)
			var alpha: float = tree_img.get_pixel(texel_x, texel_y).a

			var shadow_val: float = 0.0
			if alpha > ALPHA_SCISSOR_THRESHOLD:
				shadow_val = clamp(shadow_strength, 0.0, 1.0)

			mask.set_pixel(x, y, Color(shadow_val, shadow_val, shadow_val, 1.0))

	return mask

func _set_cpu_fallback_mask(status_text: String) -> void:
	var mask: Image = _compute_shadow_mask()
	_shadow_image = mask
	shadow_image_texture = ImageTexture.create_from_image(_shadow_image)
	_shadow_update_texture_uniform()
	var preview_image := _upscale_nearest(_shadow_image, SHADOW_PREVIEW_SIZE)
	var preview_tex := ImageTexture.create_from_image(preview_image)
	if preview_rect:
		preview_rect.texture = preview_tex
	_update_status_label(status_text)
	_diagnose_mask()

func _disable_gpu_and_fallback(status_text: String) -> void:
	use_gpu = false
	if shadow_baker:
		shadow_baker.shutdown()
		shadow_baker = null
	_baker_initialized = false
	_gpu_textures_uploaded = false
	_set_cpu_fallback_mask(status_text)

func _regenerate_shadow() -> void:
	if use_gpu and shadow_baker and shadow_baker.gpu_available:
		_regenerate_shadow_gpu()
	else:
		_set_cpu_fallback_mask("CPU shadow generated")

func _regenerate_shadow_gpu() -> void:
	if not shadow_baker or not shadow_baker.gpu_available:
		_disable_gpu_and_fallback("CPU fallback: GPU baker unavailable")
		return
	if not _gpu_textures_uploaded:
		_disable_gpu_and_fallback("CPU fallback: texture array upload missing")
		return

	var side: int = max(1, min(512, shadow_resolution))
	shadow_baker.update_resolution(side)
	var params := _compute_shadow_params()
	var shadow_dir: Vector2 = params["shadow_dir"]
	var shadow_len: float = params["shadow_len"]
	var cw_world: float = params["cw_world"]
	var tree_data := PackedFloat32Array()
	tree_data.push_back(tree_position.x)
	tree_data.push_back(tree_position.z)
	tree_data.push_back(shadow_dir.x)
	tree_data.push_back(shadow_dir.y)
	tree_data.push_back(shadow_len)
	tree_data.push_back(canopy_width)
	tree_data.push_back(float(tree_variant))
	tree_data.push_back(shadow_strength)
	shadow_baker.update_settings(world_origin, world_spacing, shadow_strength, shadow_length_scale, tree_data)

	if not shadow_baker.dispatch():
		push_error("GPU shadow validation: Dispatch prerequisites failed; falling back to CPU.")
		_disable_gpu_and_fallback("CPU fallback: GPU dispatch unavailable")
		return

	var mask_img: Image = shadow_baker.readback_mask(side)
	if not mask_img or mask_img.is_empty():
		push_error("GPU shadow validation: GPU readback failed; falling back to CPU.")
		_disable_gpu_and_fallback("CPU fallback: GPU readback failed")
		return

	_shadow_image = mask_img
	shadow_image_texture = ImageTexture.create_from_image(_shadow_image)
	_shadow_update_texture_uniform()
	var preview_image := _upscale_nearest(_shadow_image, SHADOW_PREVIEW_SIZE)
	var preview_tex := ImageTexture.create_from_image(preview_image)
	if preview_rect:
		preview_rect.texture = preview_tex
	_update_status_label("GPU shadow generated: " + str(side) + "x" + str(side))
	_diagnose_mask()

func _diagnose_mask() -> void:
	if not _shadow_image:
		return
	var side: int = _shadow_image.get_width()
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

func _run_parity_test() -> void:
	if not use_gpu or not shadow_baker or not shadow_baker.gpu_available:
		print("Parity test requires GPU mode")
		return
	var sun_dirs := [
		Vector3(0.5, 1.0, 0.3),
		Vector3(-0.5, 1.0, 0.3),
		Vector3(0.0, 1.0, 0.0),
		Vector3(0.0, 5.0, 0.0),
		Vector3(0.5, 0.2, 0.3),
	]
	var total_mismatches: int = 0
	var total_tested: int = 0
	for variant in range(3):
		tree_variant = variant
		_load_tree_texture()
		for sun_dir in sun_dirs:
			sun_direction = sun_dir
			_values_changed()
			_dirty = true
			var cpu_mask: Image = _compute_shadow_mask()
			shadow_baker.update_resolution(shadow_resolution)
			var params := _compute_shadow_params()
			var shadow_dir: Vector2 = params["shadow_dir"]
			var shadow_len: float = params["shadow_len"]
			var cw_world: float = params["cw_world"]
			var tree_data := PackedFloat32Array()
			tree_data.push_back(tree_position.x)
			tree_data.push_back(tree_position.z)
			tree_data.push_back(shadow_dir.x)
			tree_data.push_back(shadow_dir.y)
			tree_data.push_back(shadow_len)
			tree_data.push_back(canopy_width)
			tree_data.push_back(float(tree_variant))
			tree_data.push_back(shadow_strength)
			shadow_baker.update_settings(world_origin, world_spacing, shadow_strength, shadow_length_scale, tree_data)
			shadow_baker.dispatch()
			var gpu_mask: Image = shadow_baker.readback_mask(shadow_resolution)
			var side: int = max(1, min(512, shadow_resolution))
			var mismatches: int = 0
			for y in range(side):
				for x in range(side):
					var c_cpu: Color = cpu_mask.get_pixel(x, y)
					var c_gpu: Color = gpu_mask.get_pixel(x, y)
					if abs(c_cpu.r - c_gpu.r) > 1.0 / 255.0:
						mismatches += 1
			total_mismatches += mismatches
			total_tested += 1
			if mismatches > 0:
				print("Parity mismatch: variant=" + str(variant) + " sun=" + str(sun_dir) + " mismatches=" + str(mismatches))
	print("Parity test complete: tested=" + str(total_tested) + " mismatches=" + str(total_mismatches))

func _process(_delta: float) -> void:
	if not _initialized:
		return
	_update_preview()
	if run_parity_test and shadow_baker and shadow_baker.gpu_available:
		_run_parity_test()
		run_parity_test = false
		return
	if tree_billboard:
		if _last_tree_position != tree_position or _last_tree_height != tree_height or _last_canopy_width != canopy_width or _last_tree_variant != tree_variant:
			_update_marker()
	if sun_light:
		if _last_sun_direction != sun_direction:
			_update_sun_orientation()
	if _last_bounds_debug != shadow_bounds_debug:
		_last_bounds_debug = shadow_bounds_debug
		_update_status_label(_last_status_text)
	if _last_tree_variant != tree_variant:
		_last_tree_variant = tree_variant
		_load_tree_texture()
		_dirty = true
	if _values_changed():
		_dirty = true
	if _dirty:
		_update_shadow_plane_bounds()
		_regenerate_shadow()
		_shadow_update_rendering_uniforms()
		_dirty = false
		_remember_values()
	if _shadow_rendering_changed():
		_shadow_update_rendering_uniforms()
		_remember_rendering_values()

func _update_preview() -> void:
	if preview_rect:
		preview_rect.visible = preview_enabled and _shadow_image != null

func _notification(what: int) -> void:
	if what == Node.NOTIFICATION_EXIT_TREE:
		if shadow_baker:
			shadow_baker.shutdown()
			shadow_baker = null
		_baker_initialized = false
		_gpu_textures_uploaded = false
