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
@export var default_grass_palette: GrassPalette
@export var prop_mats: Array[ShaderMaterial] = []
@export var sun_light: DirectionalLight3D
@export var windmill_blades: Node3D
@export var pixel_seed := 217605
@export var water_plane_size := 4096.0

const WATER_SHADER := preload("res://shaders/water/water.gdshader")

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

func _ready() -> void:
	_init()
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
	_sync_default_grass_palette()
	_sync_biome_palette()

func _process(delta: float) -> void:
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

func _get_default_palette_colors(target_mat: ShaderMaterial) -> Array[Vector3]:
	var colors: Array[Vector3] = []
	if default_grass_palette != null:
		colors.append(Vector3(default_grass_palette.deep.r, default_grass_palette.deep.g, default_grass_palette.deep.b))
		colors.append(Vector3(default_grass_palette.shade.r, default_grass_palette.shade.g, default_grass_palette.shade.b))
		colors.append(Vector3(default_grass_palette.olive.r, default_grass_palette.olive.g, default_grass_palette.olive.b))
		colors.append(Vector3(default_grass_palette.base_tone.r, default_grass_palette.base_tone.g, default_grass_palette.base_tone.b))
		colors.append(Vector3(default_grass_palette.light.r, default_grass_palette.light.g, default_grass_palette.light.b))
		colors.append(Vector3(default_grass_palette.sun.r, default_grass_palette.sun.g, default_grass_palette.sun.b))
		colors.append(Vector3(default_grass_palette.flower.r, default_grass_palette.flower.g, default_grass_palette.flower.b))
		return colors
	if target_mat != null:
		var pal: Variant = target_mat.get_shader_parameter("default_grass_palette")
		if pal is PackedVector3Array and pal.size() == 7:
			for i in range(7):
				colors.append(pal[i])
	return colors

func _append_default_palette(palettes: PackedVector3Array, influences: PackedFloat32Array, colors: Array[Vector3]) -> void:
	for i in range(7):
		if i < colors.size():
			palettes.append(colors[i])
		else:
			palettes.append(Vector3.ZERO)
	influences.append(0.0)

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
	var default_colors := _get_default_palette_colors(target_mat)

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
				_append_default_palette(palettes, influences, default_colors)
		else:
			_append_default_palette(palettes, influences, default_colors)

	# Cached change detection
	if palettes != _last_biome_palette:
		target_mat.set_shader_parameter("biome_palette", palettes)
		_last_biome_palette = palettes
	if influences != _last_biome_influence:
		target_mat.set_shader_parameter("biome_influence", influences)
		_last_biome_influence = influences

func _get_active_terrain_material() -> ShaderMaterial:
	var chunk_manager := get_node_or_null("Meshes/GiloChunkManager")
	if chunk_manager:
		var chunk_mat := chunk_manager.get("terrain_material") as ShaderMaterial
		if chunk_mat:
			return chunk_mat
	return terrain_mat

func _sync_default_grass_palette() -> void:
	if default_grass_palette == null:
		push_error("pixel_setup: default_grass_palette is not assigned; terrain default palette is unavailable")
		return
	var target_mat := _get_active_terrain_material()
	if target_mat == null:
		return
	var palette := PackedVector3Array()
	palette.append(Vector3(default_grass_palette.deep.r, default_grass_palette.deep.g, default_grass_palette.deep.b))
	palette.append(Vector3(default_grass_palette.shade.r, default_grass_palette.shade.g, default_grass_palette.shade.b))
	palette.append(Vector3(default_grass_palette.olive.r, default_grass_palette.olive.g, default_grass_palette.olive.b))
	palette.append(Vector3(default_grass_palette.base_tone.r, default_grass_palette.base_tone.g, default_grass_palette.base_tone.b))
	palette.append(Vector3(default_grass_palette.light.r, default_grass_palette.light.g, default_grass_palette.light.b))
	palette.append(Vector3(default_grass_palette.sun.r, default_grass_palette.sun.g, default_grass_palette.sun.b))
	palette.append(Vector3(default_grass_palette.flower.r, default_grass_palette.flower.g, default_grass_palette.flower.b))
	target_mat.set_shader_parameter("default_grass_palette", palette)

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
