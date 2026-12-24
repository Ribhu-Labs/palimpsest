---
name: verify
description: How to write the frames of a scripted client session as PNG files, to see what the player sees. Use it when implementing or reviewing a change that shows in the Godot client.
---

# Frames of a client session

Godot writes frames only with a display, so this runs it under a virtual one, in a
container that it starts and removes. It is one block for one call in bash, from the root
of the repository. It needs `docker` and the installs of `scripts/ci-install.sh`. The last
line that it prints is a new directory outside the repository, with the frames.

```sh
(
set -euo pipefail
# Builds the library and imports the project.
./scripts/godot-session.sh res://tests/session_smoke.gd
id="$(docker run -d ubuntu:24.04 sleep infinity)"
trap 'docker rm -f "$id" >/dev/null' EXIT
docker exec "$id" sh -c 'apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends xvfb xauth libgl1 libgl1-mesa-dri libegl1 mesa-vulkan-drivers libvulkan1 libx11-6 libxcursor1 libxinerama1 libxrandr2 libxi6 libxkbcommon0 libxkbcommon-x11-0 libxext6 libxrender1 libfontconfig1 libasound2t64'
docker exec "$id" mkdir /work /frames
tar -c godot packs settings target/aarch64-unknown-linux-gnu/debug/libpalimpsest_godot.so | docker exec -i "$id" tar -x --no-same-owner -C /work
docker cp ~/.cache/palimpsest/godot/godot "$id":/usr/local/bin/godot
# The frames of a session script, until it quits.
docker exec -w /work "$id" xvfb-run -a -s "-screen 0 1280x720x24" godot --path godot --rendering-method gl_compatibility --rendering-driver opengl3 --write-movie /frames/smoke.png --fixed-fps 30 --script res://tests/session_smoke.gd
# The first 5 frames of the main scene.
docker exec -w /work "$id" xvfb-run -a -s "-screen 0 1280x720x24" godot --path godot --rendering-method gl_compatibility --rendering-driver opengl3 --write-movie /frames/main.png --fixed-fps 30 --quit-after 5
out="$(mktemp -d)"
docker cp "$id":/frames "$out"
echo "$out/frames"
)
```

## What was seen

On 2026-12-23, on an aarch64 host, with no GPU in the container (Mesa's llvmpipe):

- the session wrote `smoke00000000.png` and printed `SESSION-OK`. It quits after one frame;
- the main scene wrote `main00000000.png` to `main00000004.png`. Each is 1152 by 648 pixels
  and showed the game time and the body of the player as two lines of white text on grey;
- each also wrote a `.wav` file;
- no container was left, also when the copying was made to fail, when the session did not
  load, and when SIGTERM went to the whole process group while the container ran.

What failed: `godot --headless --write-movie` crashed with signal 11 and wrote no PNG file,
with the main scene and with the session.

On 2026-12-24 the block was also run with `res://tests/session_world.gd` in both places that
name `session_smoke.gd`, and `/frames/world.png`, with `res://tests/session_play.gd` and
`/frames/play.png`, and with `res://tests/session_save.gd` and `/frames/save.png`. It wrote the
frames of each. With a session that quits with a non-zero code, the block stopped at its first
command and wrote no frames.
