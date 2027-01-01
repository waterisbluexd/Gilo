extends Node

@export_category("Tree Shadows")
@export var tree_shadows_enabled: bool = true
@export_enum("CPU", "GPU") var tree_shadow_backend: int = 0
@export var active_backend: String = "CPU"
@export var tree_shadow_color: Color = Color(1.0, 1.0, 1.0)
@export_range(0.0, 1.0, 0.01) var tree_shadow_opacity: float = 1.0
@export_range(2.0, 8.0, 1.0) var tree_shadow_bands: float = 4.0
@export_range(0.0, 1.0, 0.01) var tree_shadow_darkness: float = 0.45
@export_range(0.0, 3.0, 0.01) var tree_shadow_strength: float = 1.0
@export var tree_shadow_sun_direction: Vector3 = Vector3(-0.45, 0.62, -0.55)

@export_category("Shadow Debug")
@export_enum("Normal", "CPU grayscale", "GPU grayscale") var tree_shadow_debug_mode: int = 0

const GPU_TREE_TEXTURES: Array[String] = [
	"res://resources/textures/Plants_trees/Tree_type_1.png",
	"res://resources/textures/Plants_trees/Tree_type_3.png",
	"res://resources/textures/Plants_trees/Tree_type_2.png",
]

var _baker
var _gpu_active: bool = false
var _gpu_init_attempted: bool = false
var _gpu_fallback_warned: bool = false
var _chunk_queue: Array = []
var _chunk_materials: Dictionary = {}
var _chunk_original_materials: Dictionary = {}
var _scan_timer: float = 0.0
var _bake_timer: float = 0.0
var _last_enabled: bool = true
var _last_backend: int = 0
var _last_sun_direction: Vector3 = Vector3(-0.45, 0.62, -0.55)

func _ready() -> void:
	_sync_shared_material()
	if tree_shadow_backend == 1:
		_init_gpu()

func _process(delta: float) -> void:
	if _last_sun_direction != tree_shadow_sun_direction:
		_last_sun_direction = tree_shadow_sun_direction
		var chunk_manager := get_node_or_null("../Meshes/GiloChunkManager")
		if chunk_manager:
			chunk_manager.set_tree_shadow_sun_direction(tree_shadow_sun_direction)
		_restore_all_chunk_materials()
		_chunk_queue.clear()
		if tree_shadow_backend == 1:
			_scan_timer = 0.0

	if _last_enabled != tree_shadows_enabled or _last_backend != tree_shadow_backend:
		_last_enabled = tree_shadows_enabled
		_last_backend = tree_shadow_backend
		if not tree_shadows_enabled or tree_shadow_backend == 0:
			_restore_all_chunk_materials()
		elif tree_shadow_backend == 1:
			_gpu_init_attempted = false
			_gpu_fallback_warned = false
			_init_gpu()

	_sync_shared_material()
	if not tree_shadows_enabled:
		return
	if tree_shadow_backend == 0:
		return
	if not _gpu_active or not _baker:
		return

	var chunk_manager := get_node_or_null("../Meshes/GiloChunkManager")
	if not chunk_manager:
		return

	_scan_timer -= delta
	if _scan_timer <= 0.0:
		_scan_timer = 0.5
		_scan_chunks(chunk_manager)

	_bake_timer -= delta
	if _bake_timer <= 0.0:
		_bake_timer = 0.1
		if not _chunk_queue.is_empty():
			_bake_chunk(chunk_manager, _chunk_queue.pop_front())

func _init_gpu() -> void:
	if not tree_shadows_enabled or tree_shadow_backend != 1:
		return
	if _gpu_init_attempted:
		return
	_gpu_init_attempted = true

	var baker_script = load("res://scripts/tree_shadow_baker.gd")
	if not baker_script:
		_fallback_to_cpu("Tree shadow baker script unavailable")
		return

	_baker = baker_script.new()
	if not _baker.init_gpu():
		_fallback_to_cpu("GPU initialization failed")
		return

	var textures: Array = []
	for texture_path in GPU_TREE_TEXTURES:
		var texture = load(texture_path)
		if not texture:
			_fallback_to_cpu("Could not load " + texture_path)
			return
		textures.append(texture)

	if textures.size() != 3 or not _baker.upload_alpha_array(textures):
		_fallback_to_cpu("Tree texture array upload failed")
		return

	_gpu_active = true
	_sync_shared_material()

func _fallback_to_cpu(reason: String) -> void:
	if _gpu_fallback_warned:
		return
	_gpu_fallback_warned = true
	_gpu_active = false
	tree_shadow_backend = 0
	push_warning("Gilo: GPU tree shadows unavailable (" + reason + "); using CPU shadows.")
	_restore_all_chunk_materials()
	_sync_shared_material()
	if _baker:
		_baker.shutdown()
		_baker = null

func _get_shared_material() -> ShaderMaterial:
	var chunk_manager := get_node_or_null("../Meshes/GiloChunkManager")
	if chunk_manager:
		var material = chunk_manager.get("terrain_material")
		if material is ShaderMaterial:
			return material
	var root := get_parent()
	if root:
		var material = root.get("terrain_mat")
		if material is ShaderMaterial:
			return material
	return null

func _sync_shared_material() -> void:
	var gpu_active: bool = (
		tree_shadows_enabled
		and tree_shadow_backend == 1
		and _gpu_active
	)
	var material := _get_shared_material()
	if not material:
		return
	material.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
	material.set_shader_parameter("gpu_tree_shadows_enabled", gpu_active)
	material.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
	material.set_shader_parameter("tree_shadow_color", tree_shadow_color)
	material.set_shader_parameter("tree_shadow_opacity", tree_shadow_opacity)
	material.set_shader_parameter("tree_shadow_bands", tree_shadow_bands)
	material.set_shader_parameter("tree_shadow_darkness", tree_shadow_darkness)
	material.set_shader_parameter("tree_shadow_strength", tree_shadow_strength)

	for chunk_material in _chunk_materials.values():
		if chunk_material:
			chunk_material.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
			chunk_material.set_shader_parameter("gpu_tree_shadows_enabled", gpu_active)
			chunk_material.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
			chunk_material.set_shader_parameter("tree_shadow_color", tree_shadow_color)
			chunk_material.set_shader_parameter("tree_shadow_opacity", tree_shadow_opacity)
			chunk_material.set_shader_parameter("tree_shadow_bands", tree_shadow_bands)
			chunk_material.set_shader_parameter("tree_shadow_darkness", tree_shadow_darkness)
			chunk_material.set_shader_parameter("tree_shadow_strength", tree_shadow_strength)

func _chunk_key(node: Node) -> String:
	var parts := String(node.name).split("_")
	if parts.size() >= 3:
		return str(int(parts[1])) + ":" + str(int(parts[2]))
	return ""

func _scan_chunks(chunk_manager: Node) -> void:
	var active_keys: Dictionary = {}
	for node in chunk_manager.get_children():
		if node is MeshInstance3D and String(node.name).begins_with("Chunk_"):
			var key := _chunk_key(node)
			if key.is_empty():
				continue
			active_keys[key] = true
			if not _chunk_materials.has(key):
				var already_queued := false
				for pending in _chunk_queue:
					if pending["key"] == key:
						already_queued = true
						break
				if not already_queued:
					var parts := key.split(":")
					_chunk_queue.append({
						"key": key,
						"node": node,
						"chunk_x": int(parts[0]),
						"chunk_z": int(parts[1]),
					})

	for key in _chunk_materials.keys():
		if not active_keys.has(key):
			_chunk_materials.erase(key)
			_chunk_original_materials.erase(key)

func _bake_chunk(chunk_manager: Node, pending: Dictionary) -> void:
	var key: String = pending["key"]
	var node = pending["node"]
	if not is_instance_valid(node) or _chunk_materials.has(key):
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

	var sun_dir: Vector3 = tree_shadow_sun_direction.normalized()
	var sun_xz := Vector2(sun_dir.x, sun_dir.z)
	var sun_h: float = sun_xz.length()
	var sun_v: float = abs(sun_dir.y)
	var shadow_dir := Vector2(1.0, 0.0)
	if sun_h > 0.001:
		shadow_dir = -sun_xz.normalized()

	var tree_data := PackedFloat32Array()
	var shadow_trees: PackedFloat32Array = chunk_manager.get_shadow_trees(chunk_x, chunk_z)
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
		tree_data.push_back(1.0)

	_baker.update_resolution(side)
	_baker.update_settings(shadow_origin, spacing, 1.0, 1.0, tree_data)
	if not _baker.dispatch():
		_fallback_to_cpu("Chunk dispatch prerequisite failed")
		return

	var mask_image: Image = _baker.readback_mask(side)
	if not mask_image or mask_image.is_empty():
		_fallback_to_cpu("Chunk shadow readback failed")
		return

	var base_material := _get_shared_material()
	if not base_material:
		return
	var chunk_material := base_material.duplicate(true) as ShaderMaterial
	var mask_texture := ImageTexture.create_from_image(mask_image)
	chunk_material.set_shader_parameter("tree_shadows_enabled", tree_shadows_enabled)
	chunk_material.set_shader_parameter("gpu_tree_shadows_enabled", true)
	chunk_material.set_shader_parameter("gpu_tree_shadow_mask", mask_texture)
	chunk_material.set_shader_parameter("gpu_tree_shadow_origin", shadow_origin)
	chunk_material.set_shader_parameter("gpu_tree_shadow_size", Vector2(chunk_size, chunk_size))
	chunk_material.set_shader_parameter("tree_shadow_debug_mode", tree_shadow_debug_mode)
	chunk_material.set_shader_parameter("tree_shadow_color", tree_shadow_color)
	chunk_material.set_shader_parameter("tree_shadow_opacity", tree_shadow_opacity)
	chunk_material.set_shader_parameter("tree_shadow_bands", tree_shadow_bands)
	chunk_material.set_shader_parameter("tree_shadow_darkness", tree_shadow_darkness)
	chunk_material.set_shader_parameter("tree_shadow_strength", tree_shadow_strength)

	if not _chunk_original_materials.has(key):
		_chunk_original_materials[key] = node.get_material_override()
	node.set_material_override(chunk_material)
	_chunk_materials[key] = chunk_material

func _restore_all_chunk_materials() -> void:
	var chunk_manager := get_node_or_null("../Meshes/GiloChunkManager")
	if chunk_manager:
		for key in _chunk_materials.keys():
			for node in chunk_manager.get_children():
				if node is MeshInstance3D and _chunk_key(node) == key:
					var original = _chunk_original_materials.get(key, null)
					if original:
						node.set_material_override(original)
					else:
						node.set_material_override(null)
	_chunk_materials.clear()
	_chunk_queue.clear()

func _notification(what: int) -> void:
	if what == Node.NOTIFICATION_EXIT_TREE:
		_restore_all_chunk_materials()
		if _baker:
			_baker.shutdown()
			_baker = null
