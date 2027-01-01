@tool
extends Node3D

@export var blades: Node3D
@export var spin_axis: Vector3 = Vector3.FORWARD
@export var step_deg: float = 22.3         # angle per jump
@export var steps_per_second: float = 2.0  # how often it jumps (lower = choppier)

var _base_basis: Basis
var _time := 0.0
var _step := 0

func _ready() -> void:
	if blades == null:
		push_error("WindMill: assign the 'blades' node in the inspector.")
		set_process(false)
		return
	_base_basis = blades.basis

func _process(delta: float) -> void:
	_time += delta
	var interval := 1.0 / maxf(steps_per_second, 0.01)
	while _time >= interval:      # while, so a slow frame never loses steps
		_time -= interval
		_step += 1
	var angle := deg_to_rad(step_deg) * _step
	blades.basis = _base_basis * Basis(spin_axis.normalized(), fmod(angle, TAU))

func _exit_tree() -> void:
	if Engine.is_editor_hint() and is_instance_valid(blades):
		blades.basis = _base_basis    # don't save a rotated pose into the scene
