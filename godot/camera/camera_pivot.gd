extends Node3D

@export var target := Vector3.ZERO
@export_range(0.0, 90.0) var default_yaw_deg := 45.0
@export var smoothing := 0.0
@export var key_pan_speed := 0.9
@export_range(0.01, 1.0) var orbit_speed := 0.01
@export var height_above_terrain := 60.0
@export var terrain_manager_path: NodePath = NodePath("../../Meshes/GiloChunkManager")

var yaw := 0.0
var _t_yaw := 0.0
var _t_target := Vector3.ZERO
var _home := Vector3.ZERO
var _touches := {}

@onready var camera: Camera3D = get_node("Camera3D")
@onready var terrain_manager = get_node_or_null(terrain_manager_path)

func _ready() -> void:
	_home = target
	_t_yaw = deg_to_rad(default_yaw_deg)
	_t_target = target
	_apply_terrain_height()
	if smoothing <= 0.0:
		yaw = _t_yaw
		target = _t_target
	global_transform = Transform3D(Basis.from_euler(Vector3(0, yaw, 0.0)), target)

func _apply_terrain_height() -> void:
	if terrain_manager:
		var mn: float = terrain_manager.get_terrain_min_height()
		var mx: float = terrain_manager.get_terrain_max_height()
		_t_target.y = (mn + mx) * 0.5 + height_above_terrain
		_home.y = _t_target.y

func _pan_pixels(delta_px: Vector2) -> void:
	var h := get_viewport().get_visible_rect().size.y
	var z: float = 1.0
	var bs: float = 10.0
	if camera:
		z = camera.zoom
		bs = camera.base_size
	var upp := (bs / z) / maxf(h, 1.0)
	var b := Basis.from_euler(Vector3(0, _t_yaw, 0.0))
	_t_target += (-b.x * delta_px.x - b.z * delta_px.y) * upp

func _orbit_yaw(delta_px: float) -> void:
	_t_yaw += delta_px * orbit_speed

func reset_view() -> void:
	_t_yaw = deg_to_rad(default_yaw_deg)
	_t_target = _home
	if smoothing <= 0.0:
		yaw = _t_yaw
		target = _t_target

func _process(delta: float) -> void:
	if Input.is_key_pressed(KEY_Q): _t_yaw -= delta * 1.5
	if Input.is_key_pressed(KEY_E): _t_yaw += delta * 1.5
	var v := Vector2(Input.get_axis(&"ui_left", &"ui_right"), Input.get_axis(&"ui_up", &"ui_down"))
	if Input.is_key_pressed(KEY_A): v.x -= 1.0
	if Input.is_key_pressed(KEY_D): v.x += 1.0
	if Input.is_key_pressed(KEY_W): v.y -= 1.0
	if Input.is_key_pressed(KEY_S): v.y += 1.0
	if v != Vector2.ZERO:
		_pan_pixels(-v.normalized() * key_pan_speed * get_viewport().get_visible_rect().size.y * delta)
	_apply_terrain_height()
	_apply(1.0 if smoothing <= 0.0 else 1.0 - exp(-smoothing * delta))

func _apply(k: float) -> void:
	yaw = lerp_angle(yaw, _t_yaw, k)
	target = target.lerp(_t_target, k)
	global_transform = Transform3D(Basis.from_euler(Vector3(0, yaw, 0.0)), target)

func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseMotion:
		var m := event as InputEventMouseMotion
		var pan := (m.button_mask & MOUSE_BUTTON_MASK_RIGHT) != 0 or (m.button_mask & MOUSE_BUTTON_MASK_MIDDLE) != 0 \
			or ((m.button_mask & MOUSE_BUTTON_MASK_LEFT) != 0 and m.shift_pressed)
		if pan:
			_pan_pixels(m.relative)
		elif (m.button_mask & MOUSE_BUTTON_MASK_LEFT) != 0:
			_orbit_yaw(-m.relative.x)
			if camera:
				camera._orbit_pixels(m.relative.y)
	elif event is InputEventMouseButton and event.pressed:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_WHEEL_UP:
			if camera:
				camera._zoom_by(pow(camera.wheel_zoom_step, mb.factor if mb.factor > 0.0 else 1.0))
		elif mb.button_index == MOUSE_BUTTON_WHEEL_DOWN:
			if camera:
				camera._zoom_by(1.0 / pow(camera.wheel_zoom_step, mb.factor if mb.factor > 0.0 else 1.0))
	elif event is InputEventMagnifyGesture:
		if camera:
			camera._zoom_by((event as InputEventMagnifyGesture).factor)
	elif event is InputEventPanGesture:
		_pan_pixels(-(event as InputEventPanGesture).delta * 8.0)
	elif event is InputEventScreenTouch:
		var st := event as InputEventScreenTouch
		if st.pressed: _touches[st.index] = st.position
		else: _touches.erase(st.index)
	elif event is InputEventScreenDrag:
		var sd := event as InputEventScreenDrag
		if not _touches.has(sd.index): return
		var prev: Vector2 = _touches[sd.index]
		if _touches.size() == 1:
			_orbit_yaw(-sd.relative.x)
			if camera:
				camera._orbit_pixels(sd.relative.y)
		elif _touches.size() == 2:
			var other: Vector2
			for k in _touches.keys():
				if k != sd.index: other = _touches[k]
			var d0 := prev.distance_to(other)
			var d1 := sd.position.distance_to(other)
			if d0 > 0.0:
				if camera:
					camera._zoom_by(d1 / d0)
			_pan_pixels(sd.relative * 0.5)
		_touches[sd.index] = sd.position
	elif event is InputEventKey and event.pressed and not event.echo:
		if event.keycode == KEY_R or event.keycode == KEY_HOME:
			reset_view()
			if camera:
				camera.reset_view()
