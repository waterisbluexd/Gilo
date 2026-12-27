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
	advanced_toggle.text = "- Tree/Pond" if expanded else "+ Tree/Pond"
	call_deferred("_resize_panel")


func _update_stats() -> void:
	var terrain_stats: Dictionary = {}
	var managers := get_tree().get_nodes_in_group("gilo_chunk_managers")
	if not managers.is_empty():
		terrain_stats = managers[0].get_streaming_stats()

	var main := "[color=#%s][b]Tree & Pond[/b][/color]\n" % col_header.to_html(false)
	main += _pair_row(
		"Candidates / accepted",
		"%d / %d" % [
			int(terrain_stats.get("tree_candidates_average", 0)),
			int(terrain_stats.get("tree_accepted_average", 0))
		], col_value,
		"Total trees", "%d" % int(terrain_stats.get("trees_attached", 0)), col_value
	)
	main += _pair_row(
		"Underwater rejected", "%d" % int(terrain_stats.get("tree_underwater_rejected_average", 0)), col_value,
		"Pond jobs", "%d" % int(terrain_stats.get("pond_samples", 0)), col_value
	)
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
	var text := "[color=#%s][b]Tree placement (avg / max ms)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Tree placement", "generation_tree_placement")

	text += "\n[color=#%s][b]Tree cache[/b][/color]\n" % col_header.to_html(false)
	var hits := int(stats.get("tree_cache_hits", 0))
	var misses := int(stats.get("tree_cache_misses", 0))
	var entries := int(stats.get("tree_cache_entries", 0))
	var total := hits + misses
	var hit_rate := 0.0
	if total > 0:
		hit_rate = (hits as float / total as float) * 100.0
	text += _pair_row(
		"Cache hits", "%d" % hits, col_value,
		"Cache misses", "%d" % misses, col_value
	)
	text += _pair_row(
		"Hit rate", "%.1f%%" % hit_rate, col_value,
		"Cached entries", "%d" % entries, col_value
	)

	text += "\n[color=#%s][b]Tree rejection counters (avg per chunk)[/b][/color]\n" % col_header.to_html(false)
	text += _pair_row(
		"Candidates", "%.1f" % float(stats.get("tree_candidates_average", 0.0)), col_value,
		"Accepted", "%.1f" % float(stats.get("tree_accepted_average", 0.0)), col_value
	)
	text += _pair_row(
		"Rejected (density bound)", "%.1f" % float(stats.get("tree_rejected_density_bound_average", 0.0)), col_value,
		"Rejected (patch bound)", "%.1f" % float(stats.get("tree_rejected_patch_bound_average", 0.0)), col_value
	)
	text += _pair_row(
		"Rejected (full density)", "%.1f" % float(stats.get("tree_rejected_full_density_average", 0.0)), col_value,
		"Rejected (probability)", "%.1f" % float(stats.get("tree_rejected_probability_average", 0.0)), col_value
	)
	text += _pair_row(
		"Rejected (underwater)", "%.1f" % float(stats.get("tree_rejected_underwater_average", 0.0)), col_value,
		"Rejected (slope)", "%.1f" % float(stats.get("tree_rejected_slope_average", 0.0)), col_value
	)

	text += "\n[color=#%s][b]Noise eval counts (avg per chunk)[/b][/color]\n" % col_header.to_html(false)
	text += _pair_row(
		"Patch noise evals", "%.1f" % float(stats.get("tree_patch_noise_evals_average", 0.0)), col_value,
		"Clearing noise evals", "%.1f" % float(stats.get("tree_clearing_noise_evals_average", 0.0)), col_value
	)

	text += "\n[color=#%s][b]Tree stages (avg ms)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Forest density noise", "tree_forest_density")
	text += _timing_row(stats, "Biome fields + weights", "tree_biome_field")
	text += _timing_row(stats, "Placement probability + roll", "tree_placement_prob")
	text += _timing_row(stats, "Terrain height + slope", "tree_terrain_height")
	text += _timing_row(stats, "Variant + scale selection", "tree_variant_scale")
	text += "\n[color=#%s][b]Tree placement loop (avg / max ms)[/b][/color]\n" % col_header.to_html(false)
	text += _timing_row(stats, "Patch noise", "tree_patch_noise")
	text += _timing_row(stats, "Loop total", "tree_loop_total")
	text += _timing_row(stats, "Hashing / early reject", "tree_hashing_early_reject")
	text += _timing_row(stats, "Unaccounted", "tree_unaccounted")
	text += _pair_row(
		"Candidates / accepted trees",
		"%d / %d" % [
			int(stats.get("tree_candidates_average", 0)),
			int(stats.get("tree_accepted_average", 0))
		], col_value,
		"Total trees", "%d" % int(stats.get("trees_attached", 0)), col_value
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


func _color(text: String, color: Color) -> String:
	return "[color=#%s]%s[/color]" % [color.to_html(false), text]
