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
@export var windmill_blades: Node3D
@export var pixel_seed := 217605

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
	if terrain_mat:
		terrain_mat.set_shader_parameter("seed_off", off)
	for m in prop_mats:
		if m:
			m.set_shader_parameter("palette_tex", tex)
			m.set_shader_parameter("seed_off", off)

func _process(delta: float) -> void:
	if Engine.is_editor_hint():
		return
	if windmill_blades:  # sails face local +Z, spin about it
		windmill_blades.rotate_object_local(Vector3.BACK, delta * 0.9)

func _init() -> void:
	RenderingServer.set_debug_generate_wireframes(true)

@export var target_viewport: SubViewport

func _input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo and event.keycode == KEY_P:
		var vp: Viewport = target_viewport if target_viewport else get_viewport()
		vp.debug_draw = (vp.debug_draw + 1) % 5
		print("Debug draw mode: ", vp.debug_draw)
