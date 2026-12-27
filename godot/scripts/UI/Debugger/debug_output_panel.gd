extends Panel

@export_group("Thresholds")
@export var fps_warn := 60.0
@export var fps_crit := 30.0
@export var frame_ms_warn := 16.67
@export var frame_ms_crit := 33.33
@export var gen_ms_warn := 25.0
@export var gen_ms_crit := 60.0
@export var upload_ms_warn := 4.0
@export var upload_ms_crit := 10.0
@export var queue_warn := 8
@export var queue_crit := 24

@export_group("Colors")
@export var col_ok := Color("#7be077")
@export var col_warn := Color("#f0be4d")
@export var col_crit := Color("#ff5c5c")
@export var col_label := Color("#a5ad98")
@export var col_value := Color("#e4ebd8")
@export var col_header := Color("#f2f6ea")

@onready var main_stats: RichTextLabel = $MarginContainer/Content/MainStats
@onready var advanced_stats: RichTextLabel = $MarginContainer/Content/AdvancedStats
@onready var advanced_toggle: Button = $MarginContainer/Content/AdvancedToggle

const UPDATE_INTERVAL := 0.25
var update_timer := 0.0


func _ready() -> void:
	main_stats.bbcode_enabled = true
	main_stats.fit_content = true
	advanced_stats.bbcode_enabled = true
	advanced_stats.fit_content = true
	advanced_stats.visible = false
	advanced_toggle.toggled.connect(_on_advanced_toggled)
	_update_stats()


func _process(delta: float) -> void:
	update_timer += delta
	if update_timer >= UPDATE_INTERVAL:
		update_timer = 0.0
		_update_stats()


func _on_advanced_toggled(expanded: bool) -> void:
	advanced_stats.visible = expanded
	advanced_toggle.text = "- Advanced" if expanded else "+ Advanced"
	call_deferred("_resize_panel")


func _update_stats() -> void:
	var fps := float(Engine.get_frames_per_second())
	var frame_time := 1000.0 / maxf(fps, 1.0)
	var terrain_stats: Dictionary = {}
	var managers := get_tree().get_nodes_in_group("gilo_chunk_managers")
	if not managers.is_empty():
		terrain_stats = managers[0].get_streaming_stats()

	var main := "[color=#%s][b]Performance[/b][/color]\n" % col_header.to_html(false)
	main += _pair_row(
		"FPS", "%d" % int(fps), _lower_is_worse(fps, fps_warn, fps_crit),
		"Frame time", "%.2f ms" % frame_time,
		_higher_is_worse(frame_time, frame_ms_warn, frame_ms_crit)
	)
	main += "\n[color=#%s][b]Terrain[/b][/color]\n" % col_header.to_html(false)
	main += _pair_row(
		"Chunk size / resolution", "%.1f / %d" % [
			float(terrain_stats.get("chunk_size", 0.0)),
			int(terrain_stats.get("chunk_resolution", 0))
		], col_value,
		"Loaded", "%d" % int(terrain_stats.get("loaded_chunks", 0)), col_value
	)
	main += _pair_row(
		"Trees (gen / attached / visible / rendered)",
		"%d / %d / %d / %d" % [
			int(terrain_stats.get("trees_generated", 0)),
			int(terrain_stats.get("trees_attached", 0)),
			int(terrain_stats.get("trees_visible", 0)),
			int(terrain_stats.get("trees_rendered", 0))
		], col_value,
		"Loaded triangles", "%.0f" % float(terrain_stats.get("loaded_triangles", 0.0)), col_value
	)
	main += _pair_row(
		"Camera zoom", "%.1f units" % float(terrain_stats.get("camera_zoom", 0.0)), col_value,
		"Current LOD", "Level %d (%d)" % [
			int(terrain_stats.get("lod_level", 0)),
			int(terrain_stats.get("lod_resolution", 0))
		], col_value,
	)

	var queued := int(terrain_stats.get("queued_jobs", 0))
	var generating := int(terrain_stats.get("generating_chunks", 0))
	var generation_avg := float(terrain_stats.get("generation_average_ms", 0.0))
	var attachment_avg := float(terrain_stats.get("mesh_upload_average_ms", 0.0))
	main += _pair_row(
		"Queued / generating", "%d / %d" % [queued, generating],
		_higher_is_worse(float(queued), float(queue_warn), float(queue_crit)),
		"Generation avg", "%.2f ms" % generation_avg,
		_higher_is_worse(generation_avg, gen_ms_warn, gen_ms_crit)
	)
	main += _pair_row(
		"Mesh attachment avg", "%.2f ms" % attachment_avg,
		_higher_is_worse(attachment_avg, upload_ms_warn, upload_ms_crit),
		"", "", col_value
	)

	var warning := _bottleneck(fps, frame_time, terrain_stats)
	if warning != "":
		main += "\n" + warning
	main_stats.text = main
	advanced_stats.text = _advanced_text(terrain_stats)
	call_deferred("_resize_panel")


func _resize_panel() -> void:
	var panel_height := (
		main_stats.get_content_height()
		+ advanced_toggle.get_combined_minimum_size().y
		+ 20.0
	)
	if advanced_stats.visible:
		panel_height += advanced_stats.get_content_height() + 2.0
	custom_minimum_size.y = panel_height
	size.y = panel_height


func _advanced_text(stats: Dictionary) -> String:
	var text := "[color=#%s][b]Rendering & memory[/b][/color]\n" % col_header.to_html(false)
	text += _pair_row(
		"Primitives", _count(Performance.get_monitor(Performance.RENDER_TOTAL_PRIMITIVES_IN_FRAME)),
		col_value, "Triangles", _count(float(stats.get("loaded_triangles", 0))), col_value
	)
	text += _pair_row(
		"Static memory", _bytes(Performance.get_monitor(Performance.MEMORY_STATIC)),
		col_value, "Video memory",
		_bytes(Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED)),
		col_value
	)
	text += _pair_row(
		"Trees (generated / attached)",
		"%d / %d" % [
			int(stats.get("trees_generated", 0)),
			int(stats.get("trees_attached", 0))
		], col_value,
		"Pending uploads", _count(float(stats.get("pending_uploads", 0))), col_value
	)
	text += "\n[color=#%s][b]Mesh build (avg / max)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Mesh data", "mesh_data")
	text += _timing_row(stats, "Conversion", "mesh_conversion")
	text += _timing_row(stats, "ArrayMesh", "array_mesh")
	text += _timing_row(stats, "Instance setup", "instance_setup")
	text += (
		"\n[color=#%s][b]Attachment & streaming (avg / max)[/b][/color]\n"
		% col_header.to_html(false)
	)
	text += _timing_row(stats, "Scene-tree attachment", "scene_tree_add")
	text += _timing_row(stats, "Total attachment", "mesh_upload")
	text += _timing_row(stats, "Update stream", "update_stream")
	text += _timing_row(stats, "Generation", "generation")
	text += "\n[color=#%s][b]CPU generation stages (avg / max ms)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Height generation", "generation_height")
	text += _timing_row(stats, "Normals", "generation_normals")
	text += _timing_row(stats, "Curvature", "generation_curvature")
	text += _timing_row(stats, "Terrain shadows", "generation_shadow")
	text += _timing_row(stats, "Tree placement", "generation_tree_placement")
	text += _timing_row(stats, "Tree shadows", "generation_tree_shadow")
	text += _timing_row(stats, "Surface / appearance", "generation_surface")
	text += _timing_row(stats, "Pond generation", "generation_pond")

	var gen_total := float(stats.get("generation_maximum_ms", 0.0))
	var measured_sum := (
		float(stats.get("generation_height_maximum_ms", 0.0))
		+ float(stats.get("generation_normals_maximum_ms", 0.0))
		+ float(stats.get("generation_curvature_maximum_ms", 0.0))
		+ float(stats.get("generation_shadow_maximum_ms", 0.0))
		+ float(stats.get("generation_tree_placement_maximum_ms", 0.0))
		+ float(stats.get("generation_tree_shadow_maximum_ms", 0.0))
		+ float(stats.get("generation_surface_maximum_ms", 0.0))
		+ float(stats.get("generation_pond_maximum_ms", 0.0))
	)
	var unaccounted := maxf(gen_total - measured_sum, 0.0)
	text += _pair_row(
		"Generation total", "%.2f ms" % gen_total, col_value,
		"Unaccounted", "%.2f ms" % unaccounted, col_value
	)
	text += "\n[color=#%s][b]Tree stages (avg ms)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Forest density noise", "tree_forest_density")
	text += _timing_row(stats, "Biome fields + weights", "tree_biome_field")
	text += _timing_row(stats, "Placement probability + roll", "tree_placement_prob")
	text += _timing_row(stats, "Terrain height + slope", "tree_terrain_height")
	text += _timing_row(stats, "Variant + scale selection", "tree_variant_scale")
	text += _pair_row(
		"Candidates / accepted trees",
		"%d / %d" % [
			int(stats.get("tree_candidates_average", 0)),
			int(stats.get("tree_accepted_average", 0))
		], col_value,
		"Total trees", "%d" % int(stats.get("trees_attached", 0)), col_value
	)
	text += _pair_row(
		"Jobs completed / discarded",
		"%d / %d" % [
			int(stats.get("generation_samples", 0)),
			int(stats.get("discarded_jobs", 0))
		], col_value,
		"Queued now", "%d" % int(stats.get("queue_samples", 0)), col_value
	)
	text += _pair_row(
		"Underwater rejections",
		"%d" % int(stats.get("tree_underwater_rejected_average", 0)),
		col_value,
		"Height evals avoided",
		"%d" % (int(stats.get("tree_underwater_rejected_average", 0)) * 4),
		col_value
	)
	text += _pair_row(
		"Generation max / avg",
		"%.2f / %.2f ms" % [
			float(stats.get("generation_maximum_ms", 0.0)),
			float(stats.get("generation_average_ms", 0.0))
		], col_value,
		"Mesh upload max / avg",
		"%.2f / %.2f ms" % [
			float(stats.get("mesh_upload_maximum_ms", 0.0)),
			float(stats.get("mesh_upload_average_ms", 0.0))
		], col_value
	)
	return text


func _timing_row(stats: Dictionary, label: String, prefix: String) -> String:
	var average := float(stats.get(prefix + "_average_ms", 0.0))
	var maximum := float(stats.get(prefix + "_maximum_ms", 0.0))
	return _pair_row(label, "%.2f / %.2f ms" % [average, maximum], col_value, "", "", col_value)


func _pair_row(
	label_a: String, value_a: String, color_a: Color,
	label_b: String, value_b: String, color_b: Color
) -> String:
	var cells := (
		"[table=4][cell padding=1,0,8,0]%s[/cell]"
		+ "[cell padding=1,0,12,0][right]%s[/right][/cell]"
	)
	cells += (
		"[cell padding=1,0,8,0]%s[/cell]"
		+ "[cell padding=1,0,2,0][right]%s[/right][/cell][/table]\n"
	)
	return cells % [
		_color(label_a, col_label), _color(value_a, color_a),
		_color(label_b, col_label) if label_b != "" else "",
		_color(value_b, color_b)
	]


func _bottleneck(fps: float, frame_time: float, stats: Dictionary) -> String:
	var candidates := [
		["Frame time", frame_time, frame_ms_warn, frame_ms_crit, true],
		["FPS", fps, fps_warn, fps_crit, false],
		["Generation", float(stats.get("generation_maximum_ms", 0.0)),
			gen_ms_warn, gen_ms_crit, true],
		["Mesh build", float(stats.get("mesh_data_maximum_ms", 0.0)),
			gen_ms_warn, gen_ms_crit, true],
		["Mesh attachment", float(stats.get("mesh_upload_maximum_ms", 0.0)),
			upload_ms_warn, upload_ms_crit, true]
	]
	var slowest: Array = []
	var severity := 0.0
	for candidate in candidates:
		var value: float = candidate[1]
		var threshold: float = candidate[2]
		var critical: float = candidate[3]
		var higher_is_worse: bool = candidate[4]
		var crossed: bool = value >= threshold if higher_is_worse else value <= threshold
		var score: float = value / critical if higher_is_worse else critical / maxf(value, 1.0)
		if crossed and score > severity:
			severity = score
			slowest = candidate
	if slowest.is_empty():
		return ""
	var color := col_crit if severity >= 1.0 else col_warn
	var value_text := "%.2f ms" % slowest[1] if slowest[0] != "FPS" else "%d FPS" % int(slowest[1])
	return _color("! %s bottleneck: %s" % [slowest[0], value_text], color)


func _color(text: String, color: Color) -> String:
	return "[color=#%s]%s[/color]" % [color.to_html(false), text]


func _lower_is_worse(value: float, warn_at: float, crit_at: float) -> Color:
	if value <= crit_at:
		return col_crit
	if value <= warn_at:
		return col_warn
	return col_ok


func _higher_is_worse(value: float, warn_at: float, crit_at: float) -> Color:
	if value >= crit_at:
		return col_crit
	if value >= warn_at:
		return col_warn
	return col_ok


func _count(value: float) -> String:
	return "%.0f" % value


func _bytes(value: float) -> String:
	const MB := 1024.0 * 1024.0
	return "%.1f MB" % (value / MB) if value >= MB else "%.0f KB" % (value / 1024.0)
