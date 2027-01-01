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
	["#5c3d28","#7a5236","#996848","#b88058","#d49a6e"], # 11 roof
	["#2a6f9e","#3a8cc0","#55a8d8","#7cc4ea","#b4e2f6"], # 12 water
]

@export var terrain_mat: ShaderMaterial
@export var prop_mats: Array[ShaderMaterial] = []
@export var tree_shadows_enabled: bool = true
@export_enum("CPU", "GPU") var tree_shadow_backend: int = 1
@export var gpu_tree_shadows_enabled: bool = true
@export var tree_shadow_color: Color = Color(0.2, 0.25, 0.18)
@export_range(0.0, 1.0, 0.01) var tree_shadow_opacity: float = 0.45
@export_enum("Normal", "CPU grayscale", "GPU grayscale") var tree_shadow_debug_mode: int = 0
@export var tree_shadow_sun_direction: Vector3 = Vector3(1.435, 1.185, -0.02)
@export var sun_light: DirectionalLight3D
@export var windmill_blades: Node3D
@export var pixel_seed := 217605
@export var water_plane_size := 4096.0

const WATER_SHADER := preload("res://shaders/water.gdshader")

var water_plane: MeshInstance3D
var water_material: ShaderMaterial
var water_settings: Resource
var water_camera: Camera3D
var _water_level_synced := false
var _last_water_level := 0.0

var _last_sun_dir: Vector3
var _last_sun_color: Color
var _last_sun_energy: float
var _last_biome_palette: PackedVector3Array
var _last_biome_influence: PackedFloat32Array

var _tree_shadow_baker
var _gpu_tree_shadows_active: bool = false
var _gpu_textures_uploaded: bool = false
var _gpu_fallback_warned: bool = false
var _chunk_shadow_queue: Array = []
var _chunk_shadow_keys: Dictionary = {}
var _chunk_shadow_materials: Dictionary = {}
var _chunk_shadow_timer: float = 0.0
var _chunk_shadow_scan_timer: float = 0.0

var _chunk_shadow_original_materials: Dictionary = {}
var _gpu_init_attempted: bool = false
var _last_tree_shadow_backend: int = -1
var _last_tree_shadows_enabled: bool = true
var _last_tree_shadow_color: Color
var _last_tree_shadow_opacity: float = -1.0
var _last_tree_shadow_debug_mode: int = -1

const GPU_TREE_TEXTURES: Array[String] = [
	"res://resources/textures/Plants_trees/Tree_type_1.png",
	"res://resources/textures/Plants_trees/Tree_type_3.png",
	"res://resources/textures/Plants_trees/Tree_type_2.png",
]

func _ready() -> void:
	_init()
	_init_production_gpu_tree_shadows()
	var img := Image.create(5, PALETTES.size(), false, Image.FORMAT_RGB8)
	for y in PALETTES.size():
		for x in 5:
			img.set_pixel(x, y, Color(PALETTES[y][x]))
	var tex := ImageTexture.create_from_image(img)
	var off := Vector3(
		fmod(pixel_seed * 0.137, 97.0),
		fmod(pixel_seed * 0.291, 89.0),
		fmod(pixel_seed * 0.373, 83.0)
	)
	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if chunk_manager:
		var chunk_terrain_mat := chunk_manager.get("terrain_material") as ShaderMaterial
		if chunk_terrain_mat:
			chunk_terrain_mat.set_shader_parameter("seed_off", off)
		var config: Variant = chunk_manager.get("config")
		if config:
			water_settings = config.get("water_settings") as Resource
	if terrain_mat:
		terrain_mat.set_shader_parameter("seed_off", off)
	for m in prop_mats:
		if m:
			m.set_shader_parameter("palette_tex", tex)
			m.set_shader_parameter("seed_off", off)
	_setup_water_plane()
	_sync_sunlight()
	_sync_biome_palette()

func _process(delta: float) -> void:
	_update_production_tree_shadows(delta)
	if windmill_blades and not Engine.is_editor_hint():
		windmill_blades.rotate_object_local(Vector3.BACK, delta * 0.9)
	if not Engine.is_editor_hint():
		_update_water_plane()
	_sync_sunlight()
	_sync_biome_palette()

func _setup_water_plane() -> void:
	if not target_viewport:
		return
	water_camera = target_viewport.get_camera_3d()
	if not water_camera:
		return
	var plane_mesh := PlaneMesh.new()
	plane_mesh.size = Vector2.ONE * water_plane_size
	water_plane = MeshInstance3D.new()
	water_plane.name = "GeneratedWaterPlane"
	water_plane.mesh = plane_mesh
	water_plane.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	water_material = ShaderMaterial.new()
	water_material.shader = WATER_SHADER
	water_material.render_priority = 2
	water_plane.material_override = water_material
	target_viewport.add_child(water_plane)
	_sync_water_settings()
	_update_water_plane()

func _sync_water_settings() -> void:
	if not water_material or not water_plane:
		return
	var enabled := true
	if water_settings:
		enabled = bool(water_settings.get("enabled"))
	if water_plane.visible != enabled:
		water_plane.visible = enabled
	var water_level := _water_value("water_level", 0.3)
	if not _water_level_synced or not is_equal_approx(water_level, _last_water_level):
		water_material.set_shader_parameter("water_level", water_level)
		_last_water_level = water_level
		_water_level_synced = true

func _water_value(property: StringName, fallback: float) -> float:
	if not water_settings:
		return fallback
	return float(water_settings.get(property))

func _sync_sunlight() -> void:
	if not sun_light:
		return
	var dir: Vector3 = sun_light.global_transform.basis.z.normalized()
	var color: Color = sun_light.light_color
	var energy: float = sun_light.light_energy

	# Find the actual terrain material (prefer chunk manager's)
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

	# Cached change detection - only update when values change
	if dir != _last_sun_dir:
		target_mat.set_shader_parameter("sun_dir", dir)
		_last_sun_dir = dir
	if color != _last_sun_color:
		target_mat.set_shader_parameter("sun_color", color)
		_last_sun_color = color
	if energy != _last_sun_energy:
		target_mat.set_shader_parameter("sun_energy", energy)
		_last_sun_energy = energy

func _sync_biome_palette() -> void:
	if not terrain_mat:
		return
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

	# Build biome palette array from chunk config biomes in order
	var config: Variant = get_chunk_config(chunk_manager)
	if not config:
		return

	var palettes := PackedVector3Array()
	var influences := PackedFloat32Array()

	# Default palette colors (matches Rust GrassPalette::default)
	var default_palette := [
		Color(0.427, 0.459, 0.192, 1),  # deep
		Color(0.502, 0.561, 0.200, 1),  # shade
		Color(0.565, 0.596, 0.137, 1),  # olive
		Color(0.647, 0.639, 0.110, 1),  # base_tone
		Color(0.745, 0.698, 0.188, 1),  # light
		Color(0.827, 0.773, 0.267, 1),  # sun
		Color(0.914, 0.890, 0.690, 1),  # flower
	]

	for i in range(4):
		if i < config.biomes.size():
			var biome_resource: Variant = config.biomes[i]
			var biome_settings: Variant = get_biome_settings(biome_resource)
			if biome_settings:
				var influence: float = float(biome_settings.get("color_influence"))
				var deep_color: Variant = biome_settings.get("deep_color")
				var shade_color: Variant = biome_settings.get("shade_color")
				var olive_color: Variant = biome_settings.get("olive_color")
				var base_tone_color: Variant = biome_settings.get("base_tone_color")
				var light_color: Variant = biome_settings.get("light_color")
				var sun_color: Variant = biome_settings.get("sun_color")
				var flower_color: Variant = biome_settings.get("flower_color")
				palettes.push_back(Vector3(deep_color.r, deep_color.g, deep_color.b))
				palettes.push_back(Vector3(shade_color.r, shade_color.g, shade_color.b))
				palettes.push_back(Vector3(olive_color.r, olive_color.g, olive_color.b))
				palettes.push_back(Vector3(base_tone_color.r, base_tone_color.g, base_tone_color.b))
				palettes.push_back(Vector3(light_color.r, light_color.g, light_color.b))
				palettes.push_back(Vector3(sun_color.r, sun_color.g, sun_color.b))
				palettes.push_back(Vector3(flower_color.r, flower_color.g, flower_color.b))
				influences.push_back(influence)
			else:
				for c in default_palette:
					palettes.push_back(Vector3(c.r, c.g, c.b))
				influences.push_back(0.0)
		else:
			for c in default_palette:
				palettes.push_back(Vector3(c.r, c.g, c.b))
				influences.push_back(0.0)

	# Cached change detection
	if palettes != _last_biome_palette:
		target_mat.set_shader_parameter("biome_palette", palettes)
		_last_biome_palette = palettes
	if influences != _last_biome_influence:
		target_mat.set_shader_parameter("biome_influence", influences)
		_last_biome_influence = influences

func get_chunk_config(manager: Node) -> Variant:
	if not manager:
		return null
	var config: Variant = manager.get("config")
	return config

func get_biome_settings(biome_resource: Variant) -> Variant:
	if not biome_resource:
		return null
	var biome_settings: Variant = biome_resource.get("biome_settings")
	if biome_settings:
		return biome_settings
	return null

func _update_water_plane() -> void:
	if not water_plane or not water_camera:
		return
	_sync_water_settings()
	var snapped_x: float = roundf(water_camera.global_position.x / 8.0) * 8.0
	var snapped_z: float = roundf(water_camera.global_position.z / 8.0) * 8.0
	water_plane.global_rotation = Vector3.ZERO
	water_plane.global_position = Vector3(
		snapped_x,
		_water_value("water_level", 0.3),
		snapped_z
	)

func _init() -> void:
	RenderingServer.set_debug_generate_wireframes(true)

@export var target_viewport: SubViewport

func _input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo and event.keycode == KEY_P:
		var vp: Viewport = target_viewport if target_viewport else get_viewport()
		vp.debug_draw = (vp.debug_draw + 1) % 5
		print("Debug draw mode: ", vp.debug_draw)

func _init_production_gpu_tree_shadows() -> void:
	if not tree_shadows_enabled or tree_shadow_backend == 0:
		_sync_production_tree_shadow_parameters()
		return

	if _gpu_init_attempted:
		return
	_gpu_init_attempted = true

	var baker_script = load("res://scripts/tree_shadow_baker.gd")
	if not baker_script:
		_warn_gpu_tree_shadow_fallback("Tree shadow baker script unavailable")
		return

	_tree_shadow_baker = baker_script.new()
	if not _tree_shadow_baker.init_gpu():
		_warn_gpu_tree_shadow_fallback("GPU initialization failed")
		return

	var tex_array: Array = []
	for tex_path in GPU_TREE_TEXTURES:
		var tex_resource = load(tex_path)
		if not tex_resource:
			_warn_gpu_tree_shadow_fallback("Could not load tree texture: " + tex_path)
			return
		tex_array.append(tex_resource)

	if not _tree_shadow_baker.upload_alpha_array(tex_array):
		_warn_gpu_tree_shadow_fallback("Tree texture array upload failed")
		return

	_gpu_textures_uploaded = true
	_gpu_tree_shadows_active = true
	_sync_production_tree_shadow_parameters()

func _warn_gpu_tree_shadow_fallback(reason: String) -> void:
	if _gpu_fallback_warned:
		return
	_gpu_fallback_warned = true
	_gpu_tree_shadows_active = false
	_gpu_textures_uploaded = false
	tree_shadow_backend = 0
	push_warning("Gilo: GPU tree shadows unavailable (" + reason + "); using CPU shadows.")
	if _tree_shadow_baker:
		_tree_shadow_baker.shutdown()
		_tree_shadow_baker = null
	_restore_all_chunk_shadow_materials()
	_sync_production_tree_shadow_parameters()

func _sync_production_tree_shadow_parameters() -> void:
	var gpu_active: bool = (
		tree_shadows_enabled
		and tree_shadow_backend == 1
		and gpu_tree_shadows_enabled
		and _gpu_tree_shadows_active
	)

	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	var target_mat: ShaderMaterial = null
	if chunk_manager:
		target_mat = chunk_manager.get("terrain_material") as ShaderMaterial
	if not target_mat:
		target_mat = terrain_mat

	if target_mat:
		target_mat.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
		target_mat.set_shader_parameter("gpu_tree_shadows_enabled", gpu_active)
		target_mat.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
		target_mat.set_shader_parameter("gpu_tree_shadow_color", tree_shadow_color)
		target_mat.set_shader_parameter("gpu_tree_shadow_opacity", tree_shadow_opacity)

	for mat in _chunk_shadow_materials.values():
		if mat:
			mat.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
			mat.set_shader_parameter("gpu_tree_shadows_enabled", gpu_active)
			mat.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
			mat.set_shader_parameter("gpu_tree_shadow_color", tree_shadow_color)
			mat.set_shader_parameter("gpu_tree_shadow_opacity", tree_shadow_opacity)

func _restore_all_chunk_shadow_materials() -> void:
	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if chunk_manager:
		for key in _chunk_shadow_materials.keys():
			for node in chunk_manager.get_children():
				if node is MeshInstance3D:
					var node_key := _chunk_node_key(node)
					if node_key == key:
						var original = _chunk_shadow_original_materials.get(key, null)
						if original:
							node.set_material_override(original)
						else:
							node.set_material_override(null)
	_chunk_shadow_materials.clear()
	_chunk_shadow_queue.clear()

func _chunk_node_key(node: Node) -> String:
	var parts := String(node.name).split("_")
	if parts.size() >= 3:
		return str(int(parts[1])) + ":" + str(int(parts[2]))
	return ""

func _update_production_tree_shadows(delta: float) -> void:
	if (
		_last_tree_shadow_backend != tree_shadow_backend
		or _last_tree_shadows_enabled != tree_shadows_enabled
	):
		_last_tree_shadow_backend = tree_shadow_backend
		_last_tree_shadows_enabled = tree_shadows_enabled
		if not tree_shadows_enabled or tree_shadow_backend == 0:
			_restore_all_chunk_shadow_materials()
		elif tree_shadow_backend == 1 and not _gpu_init_attempted:
			_gpu_init_attempted = false
			_gpu_fallback_warned = false
			_gpu_tree_shadows_active = false
			_init_production_gpu_tree_shadows()

	_sync_production_tree_shadow_parameters()
	if (
		not tree_shadows_enabled
		or tree_shadow_backend == 0
		or not _gpu_tree_shadows_active
	):
		return

	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if not chunk_manager:
		return

	_chunk_shadow_scan_timer -= delta
	if _chunk_shadow_scan_timer <= 0.0:
		_chunk_shadow_scan_timer = 0.5
		var active_keys: Dictionary = {}
		for node in chunk_manager.get_children():
			if node is MeshInstance3D and String(node.name).begins_with("Chunk_"):
				var parts := String(node.name).split("_")
				if parts.size() >= 3:
					var chunk_x := int(parts[1])
					var chunk_z := int(parts[2])
					var key := str(chunk_x) + ":" + str(chunk_z)
					active_keys[key] = true
					if not _chunk_shadow_materials.has(key):
						var already_queued := false
						for pending in _chunk_shadow_queue:
							if pending["key"] == key:
								already_queued = true
								break
						if not already_queued:
							_chunk_shadow_queue.append({
								"key": key,
								"node": node,
								"chunk_x": chunk_x,
								"chunk_z": chunk_z,
							})

		for key in _chunk_shadow_materials.keys():
			if not active_keys.has(key):
				_chunk_shadow_materials.erase(key)
				_chunk_shadow_original_materials.erase(key)

	_chunk_shadow_timer -= delta
	if _chunk_shadow_timer <= 0.0:
		_chunk_shadow_timer = 0.1
		if not _chunk_shadow_queue.is_empty():
			var pending = _chunk_shadow_queue.pop_front()
			_bake_production_chunk_shadow(chunk_manager, pending)

func _bake_production_chunk_shadow(chunk_manager: Node, pending: Dictionary) -> void:
	var key: String = pending["key"]
	var node = pending["node"]
	if not is_instance_valid(node):
		return
	if _chunk_shadow_materials.has(key):
		return

	var chunk_x: int = pending["chunk_x"]
	var chunk_z: int = pending["chunk_z"]
	var chunk_size: float = float(chunk_manager.get("chunk_size"))
	var chunk_resolution: int = int(chunk_manager.get("chunk_resolution"))
	var side: int = clampi(chunk_resolution, 1, 512)
	var spacing: float = chunk_size / float(side)
	var shadow_origin := Vector2(
		float(chunk_x) * chunk_size - chunk_size * 0.5,
		float(chunk_z) * chunk_size - chunk_size * 0.5,
	)

	var shadow_trees: PackedFloat32Array = chunk_manager.get_shadow_trees(chunk_x, chunk_z)
	var tree_data := PackedFloat32Array()

	var sun_dir: Vector3 = tree_shadow_sun_direction.normalized()
	var sun_xz: Vector2 = Vector2(sun_dir.x, sun_dir.z)
	var sun_h: float = sun_xz.length()
	var sun_v: float = abs(sun_dir.y)
	var shadow_dir: Vector2 = Vector2(1.0, 0.0)
	if sun_h > 0.001:
		shadow_dir = -sun_xz.normalized()

	for i in range(0, shadow_trees.size(), 5):
		if i + 4 >= shadow_trees.size():
			break
		var tx: float = shadow_trees[i]
		var tz: float = shadow_trees[i + 1]
		var scale: float = shadow_trees[i + 2]
		var canopy_width: float = shadow_trees[i + 3]
		var variant: int = clampi(int(shadow_trees[i + 4]), 0, 2)
		var tree_height: float = scale * 6.0
		var shadow_len: float = tree_height * (sun_h / max(sun_v, 0.001))
		var max_len: float = max(canopy_width, tree_height) * 4.0
		shadow_len = clamp(shadow_len, 0.0, max_len)

		tree_data.push_back(tx)
		tree_data.push_back(tz)
		tree_data.push_back(shadow_dir.x)
		tree_data.push_back(shadow_dir.y)
		tree_data.push_back(shadow_len)
		tree_data.push_back(canopy_width)
		tree_data.push_back(float(variant))
		tree_data.push_back(0.9)

	_tree_shadow_baker.update_resolution(side)
	_tree_shadow_baker.update_settings(shadow_origin, spacing, 0.9, 1.0, tree_data)

	if not _tree_shadow_baker.dispatch():
		_warn_gpu_tree_shadow_fallback("Chunk dispatch prerequisite failed")
		return

	var mask_image: Image = _tree_shadow_baker.readback_mask(side)
	if not mask_image or mask_image.is_empty():
		_warn_gpu_tree_shadow_fallback("Chunk shadow readback failed")
		return

	var mask_texture := ImageTexture.create_from_image(mask_image)
	var base_mat: ShaderMaterial = chunk_manager.get("terrain_material") as ShaderMaterial
	if not base_mat:
		base_mat = terrain_mat
	if not base_mat:
		return

	var mat := base_mat.duplicate(true) as ShaderMaterial
	mat.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
	mat.set_shader_parameter("gpu_tree_shadows_enabled", true)
	mat.set_shader_parameter("gpu_tree_shadow_mask", mask_texture)
	mat.set_shader_parameter("gpu_tree_shadow_origin", shadow_origin)
	mat.set_shader_parameter("gpu_tree_shadow_size", Vector2(side * spacing, side * spacing))
	mat.set_shader_parameter("gpu_tree_shadow_color", tree_shadow_color)
	mat.set_shader_parameter("gpu_tree_shadow_opacity", tree_shadow_opacity)
	mat.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
	var original = node.get_material_override()
	_chunk_shadow_original_materials[key] = original
	node.set_material_override(mat)
	_chunk_shadow_materials[key] = mat

func _notification(what: int) -> void:
	if what == Node.NOTIFICATION_EXIT_TREE:
		if _tree_shadow_baker:
			_tree_shadow_baker.shutdown()
			_tree_shadow_baker = null
