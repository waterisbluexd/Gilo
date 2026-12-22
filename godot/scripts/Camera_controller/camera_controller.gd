extends Camera3D

@export var base_size := 10.0
@export var distance := 80.0
@export_range(0.0, 90.0) var default_pitch_deg := 30.0
@export var min_pitch_deg := 10.0
@export var max_pitch_deg := 81.0
@export var min_size := 80.0
@export var max_size := 300.0
@export var smoothing := 0.0
@export var wheel_zoom_step := 1.12
@export var invert_orbit := false
@export var snap_to_pixels := true
@export_range(0.01, 1.0) var orbit_speed := 0.01

var pitch := 0.0
var zoom := 1.0
var _t_pitch := 0.0
var _t_zoom := 1.0

@onready var pivot = get_parent()

func _ready() -> void:
	projection = Camera3D.PROJECTION_ORTHOGONAL
	near = 0.1
	far = maxf(far, distance * 4.0)
	_t_pitch = deg_to_rad(default_pitch_deg)
	_t_zoom = 1.0
	if smoothing <= 0.0:
		pitch = _t_pitch
		zoom = _t_zoom
	self.set_near(-100000000)

func _zoom_by(f: float) -> void:
	_t_zoom = _t_zoom * f
	if max_size > 0.0:
		_t_zoom = maxf(_t_zoom, base_size / max_size)
	if min_size > 0.0:
		_t_zoom = minf(_t_zoom, base_size / min_size)

func _orbit_pixels(delta_px: float) -> void:
	var s := -orbit_speed if not invert_orbit else orbit_speed
	_t_pitch = clampf(_t_pitch + delta_px * orbit_speed, deg_to_rad(min_pitch_deg), deg_to_rad(max_pitch_deg))

func reset_view() -> void:
	_t_pitch = deg_to_rad(default_pitch_deg)
	_t_zoom = 1.0
	if smoothing <= 0.0:
		pitch = _t_pitch
		zoom = _t_zoom

func _world_per_pixel() -> float:
	var h := get_viewport().get_visible_rect().size.y
	return (base_size / zoom) / maxf(h, 1.0)

func _process(delta: float) -> void:
	_apply(1.0 if smoothing <= 0.0 else 1.0 - exp(-smoothing * delta))

func _apply(k: float) -> void:
	pitch = lerpf(pitch, _t_pitch, k)
	zoom = lerpf(zoom, _t_zoom, k)
	size = base_size / zoom
	if min_size > 0.0:
		size = maxf(size, min_size)
	if max_size > 0.0:
		size = minf(size, max_size)
	var target: Vector3 = pivot.global_position
	var yaw: float = pivot.yaw
	var b := Basis.from_euler(Vector3(-pitch, yaw, 0.0))
	var pos := target + b.z * distance
	if snap_to_pixels:
		var upp := _world_per_pixel()
		var local := b.inverse() * pos
		local.x = roundf(local.x / upp) * upp
		local.y = roundf(local.y / upp) * upp
		pos = b * local
	global_transform = Transform3D(b, pos)
