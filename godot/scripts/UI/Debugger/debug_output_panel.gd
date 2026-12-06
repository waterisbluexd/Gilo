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

@onready var margin_container: MarginContainer = $MarginContainer
@onready var rich_text_label: RichTextLabel = $MarginContainer/RichTextLabel

const UPDATE_INTERVAL := 0.25
var update_timer := 0.0


func _ready() -> void:
	rich_text_label.bbcode_enabled = true
	rich_text_label.fit_content = true
	_update_stats()


func _process(delta: float) -> void:
	update_timer += delta
	if update_timer >= UPDATE_INTERVAL:
		update_timer = 0.0
		_update_stats()


func _update_stats() -> void:
	var fps := float(Engine.get_frames_per_second())
	var frame_time := 1000.0 / maxf(fps, 1.0)
	var primitives := Performance.get_monitor(Performance.RENDER_TOTAL_PRIMITIVES_IN_FRAME)
	var objects := Performance.get_monitor(Performance.OBJECT_COUNT)
	var nodes := Performance.get_monitor(Performance.OBJECT_NODE_COUNT)
	var resources := Performance.get_monitor(Performance.OBJECT_RESOURCE_COUNT)
	var static_memory := Performance.get_monitor(Performance.MEMORY_STATIC)
	var video_memory := Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED)

	var fps_col := _lower_is_worse(fps, fps_warn, fps_crit, col_ok)
	var ft_col := _higher_is_worse(frame_time, frame_ms_warn, frame_ms_crit, col_ok)

	var bb := ""
	bb += "[color=#%s][b]Performance[/b][/color]\n" % col_header.to_html(false)
	bb += "[table=4]"
	bb += _row_pair(
		"FPS", _color_text("%d" % int(fps), fps_col),
		"Frame time", _color_text("%.2f ms" % frame_time, ft_col)
	)
	bb += _row_pair(
		"Primitives", _color_text(_format_count(primitives), col_value),
		"", ""
	)
	bb += _row_pair(
		"Objects", _color_text(_format_count(objects), col_value),
		"Nodes", _color_text(_format_count(nodes), col_value)
	)
	bb += _row_pair(
		"Resources", _color_text(_format_count(resources), col_value),
		"", ""
	)
	bb += _row_pair(
		"Static mem", _color_text(_format_bytes(static_memory), col_value),
		"Video mem", _color_text(_format_bytes(video_memory), col_value)
	)
	bb += "[/table]"

	var chunk_managers := get_tree().get_nodes_in_group("gilo_chunk_managers")
	if not chunk_managers.is_empty():
		var terrain_stats: Dictionary = chunk_managers[0].get_streaming_stats()
		if not terrain_stats.is_empty():
			var chunk_size: float = terrain_stats.get("chunk_size", 0.0)
			var chunk_res: int = terrain_stats.get("chunk_resolution", 0)
			var loaded: int = terrain_stats.get("loaded_chunks", 0)
			var triangles: int = terrain_stats.get("loaded_triangles", 0)
			var queued: int = terrain_stats.get("queued_jobs", 0)
			var pending_uploads: int = terrain_stats.get("pending_uploads", 0)
			var attached_avg: float = terrain_stats.get("attached_chunks_per_frame_average", 0.0)
			var attached_max: float = terrain_stats.get("attached_chunks_per_frame_maximum", 0.0)
			var generating: int = terrain_stats.get("generating_chunks", 0)

			var gen_avg: float = terrain_stats.get("generation_average_ms", 0.0)
			var gen_max: float = terrain_stats.get("generation_maximum_ms", 0.0)
			var mesh_avg: float = terrain_stats.get("mesh_data_average_ms", 0.0)
			var mesh_max: float = terrain_stats.get("mesh_data_maximum_ms", 0.0)
			var up_avg: float = terrain_stats.get("mesh_upload_average_ms", 0.0)
			var up_max: float = terrain_stats.get("mesh_upload_maximum_ms", 0.0)
			var conversion_avg: float = terrain_stats.get("mesh_conversion_average_ms", 0.0)
			var conversion_max: float = terrain_stats.get("mesh_conversion_maximum_ms", 0.0)
			var array_mesh_avg: float = terrain_stats.get("array_mesh_average_ms", 0.0)
			var array_mesh_max: float = terrain_stats.get("array_mesh_maximum_ms", 0.0)
			var instance_avg: float = terrain_stats.get("instance_setup_average_ms", 0.0)
			var instance_max: float = terrain_stats.get("instance_setup_maximum_ms", 0.0)
			var tree_add_avg: float = terrain_stats.get("scene_tree_add_average_ms", 0.0)
			var tree_add_max: float = terrain_stats.get("scene_tree_add_maximum_ms", 0.0)
			var stream_avg: float = terrain_stats.get("update_stream_average_ms", 0.0)
			var stream_max: float = terrain_stats.get("update_stream_maximum_ms", 0.0)
			var fill_ms: float = terrain_stats.get("total_visible_fill_ms", 0.0)

			var q_col := _higher_is_worse(
				float(queued), float(queue_warn), float(queue_crit), col_value
			)
			var gen_col := _higher_is_worse(
				maxf(gen_avg, gen_max), gen_ms_warn, gen_ms_crit, col_value
			)
			var mesh_col := _higher_is_worse(
				maxf(mesh_avg, mesh_max), gen_ms_warn, gen_ms_crit, col_value
			)
			var up_col := _higher_is_worse(
				maxf(up_avg, up_max), upload_ms_warn, upload_ms_crit, col_value
			)

			bb += "\n[color=#%s][b]Terrain Streaming[/b][/color]\n" % col_header.to_html(false)
			bb += "[table=4]"
			bb += _row_pair(
				"Chunk size", _color_text("%.1f" % chunk_size, col_value),
				"Resolution", _color_text("%d" % chunk_res, col_value)
			)
			bb += _row_pair(
				"Loaded", _color_text("%d" % loaded, col_value),
				"Triangles", _color_text(_format_count(triangles), col_value)
			)
			bb += _row_pair(
				"Queued / pending", _color_text("%d / %d" % [queued, pending_uploads], q_col),
				"Attached avg/max",
				_color_text("%.2f / %.0f" % [attached_avg, attached_max], col_value)
			)
			bb += _row_pair(
				"Generating",
				_color_text("%d" % generating, col_warn if generating > 0 else col_value),
				"Visible fill", _color_text("%.2f ms" % fill_ms, col_value)
			)
			bb += _row_pair(
				"Gen avg/max", _color_text("%.2f / %.2f ms" % [gen_avg, gen_max], gen_col),
				"Mesh data avg/max", _color_text("%.2f / %.2f ms" % [mesh_avg, mesh_max], mesh_col)
			)
			bb += _row_pair(
				"Conversion avg/max",
				_color_text(
					"%.2f / %.2f ms" % [conversion_avg, conversion_max], mesh_col
				),
				"ArrayMesh avg/max",
				_color_text("%.2f / %.2f ms" % [array_mesh_avg, array_mesh_max], mesh_col)
			)
			bb += _row_pair(
				"Instance avg/max",
				_color_text("%.2f / %.2f ms" % [instance_avg, instance_max], mesh_col),
				"Tree add avg/max",
				_color_text("%.2f / %.2f ms" % [tree_add_avg, tree_add_max], mesh_col)
			)
			bb += _row_pair(
				"Attach total avg/max", _color_text("%.2f / %.2f ms" % [up_avg, up_max], up_col),
				"Update avg/max", _color_text("%.2f / %.2f ms" % [stream_avg, stream_max], mesh_col)
			)
			bb += "[/table]"

			var spike_note := _get_spike_note(gen_max, mesh_max, up_max)
			if spike_note != "":
				bb += "\n" + spike_note

	rich_text_label.text = bb


func _row_pair(label_a: String, val_a: String, label_b: String, val_b: String) -> String:
	var la := _color_text(label_a, col_label) if label_a != "" else ""
	var lb := _color_text(label_b, col_label) if label_b != "" else ""
	return (
		"[cell padding=4,1,8,1]%s[/cell]"
		+ "[cell padding=0,1,18,1][right]%s[/right][/cell]"
		+ "[cell padding=14,1,8,1]%s[/cell]"
		+ "[cell padding=0,1,4,1][right]%s[/right][/cell]"
	) % [la, val_a, lb, val_b]


func _color_text(text: String, color: Color) -> String:
	return "[color=#%s]%s[/color]" % [color.to_html(false), text]


func _lower_is_worse(val: float, warn_at: float, crit_at: float, normal_col: Color) -> Color:
	if val <= crit_at:
		return col_crit
	if val <= warn_at:
		return col_warn
	return normal_col


func _higher_is_worse(val: float, warn_at: float, crit_at: float, normal_col: Color) -> Color:
	if val >= crit_at:
		return col_crit
	if val >= warn_at:
		return col_warn
	return normal_col


func _get_spike_note(gen_max: float, mesh_max: float, up_max: float) -> String:
	var highest_label := ""
	var highest_ms := 0.0
	var threshold := 0.0

	if gen_max >= gen_ms_warn and gen_max >= highest_ms:
		highest_label = "Terrain generation"
		highest_ms = gen_max
		threshold = gen_ms_crit
	if mesh_max >= gen_ms_warn and mesh_max >= highest_ms:
		highest_label = "Mesh build"
		highest_ms = mesh_max
		threshold = gen_ms_crit
	if up_max >= upload_ms_warn and up_max >= highest_ms:
		highest_label = "Mesh upload"
		highest_ms = up_max
		threshold = upload_ms_crit

	if highest_label == "":
		return ""

	var c := col_crit if highest_ms >= threshold else col_warn
	return _color_text("Slowest max: %s (%.2f ms)" % [highest_label, highest_ms], c)


func _format_count(value: float) -> String:
	return "%.0f" % value


func _format_bytes(value: float) -> String:
	const KILOBYTE := 1024.0
	const MEGABYTE := KILOBYTE * 1024.0
	if value >= MEGABYTE:
		return "%.1f MB" % (value / MEGABYTE)
	return "%.0f KB" % (value / KILOBYTE)
