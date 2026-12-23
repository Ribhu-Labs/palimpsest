## Passes only in a run that holds the lock of the worktree and has a home directory of its
## own. The runner must pass it (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	var failed := false
	var lock := ProjectSettings.globalize_path("res://.godot/session.lock")
	if OS.execute("flock", ["-n", lock, "true"]) != 1:
		print("the run does not hold ", lock)
		failed = true
	# The installed Godot is in the home of the user.
	var home := OS.get_environment("HOME")
	if OS.get_executable_path().begins_with(home):
		print("HOME is that of the user: ", home)
		failed = true
	for variable: String in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"]:
		if not OS.get_environment(variable).begins_with(home + "/"):
			print(variable, " is not in HOME: ", OS.get_environment(variable))
			failed = true
	if not OS.get_user_data_dir().begins_with(home + "/"):
		print("the user's data is not in HOME: ", OS.get_user_data_dir())
		failed = true
	if failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)
