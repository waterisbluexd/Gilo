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
		var config := chunk_manager.get("config") as Resource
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

func _process(delta: float) -> void:
	if windmill_blades and not Engine.is_editor_hint():
		windmill_blades.rotate_object_local(Vector3.BACK, delta * 0.9)
	if not Engine.is_editor_hint():
		_update_water_plane()
	_sync_sunlight()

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
	var color: Color = sun_light.color
	var energy: float = sun_light.energy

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
