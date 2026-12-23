---
name: verify
description: How to write the frames of a scripted client session as PNG files, to see what the player sees. Use it when implementing or reviewing a change that shows in the Godot client.
---

# Frames of a client session

Godot writes frames only with a display, so these commands run it under a virtual one, in
a container. They start at the root of the repository and need `docker` and the installs
of `scripts/ci-install.sh`. The frames go to a new directory outside the repository.

Build the library and import the project. The last line is `SESSION-OK`:

```sh
./scripts/godot-session.sh res://tests/session_smoke.gd
```

Start a container and copy into it what the client needs:

```sh
docker run -d --name client-frames ubuntu:24.04 sleep infinity
docker exec client-frames sh -c 'apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends xvfb xauth libgl1 libgl1-mesa-dri libegl1 mesa-vulkan-drivers libvulkan1 libx11-6 libxcursor1 libxinerama1 libxrandr2 libxi6 libxkbcommon0 libxkbcommon-x11-0 libxext6 libxrender1 libfontconfig1 libasound2t64'
docker exec client-frames mkdir /work /frames
tar -c godot packs settings target/aarch64-unknown-linux-gnu/debug/libpalimpsest_godot.so | docker exec -i client-frames tar -x --no-same-owner -C /work
docker cp ~/.cache/palimpsest/godot/godot client-frames:/usr/local/bin/godot
```

Write the frames of a session script, until it quits:

```sh
docker exec -w /work client-frames xvfb-run -a -s "-screen 0 1280x720x24" godot --path godot --rendering-method gl_compatibility --rendering-driver opengl3 --write-movie /frames/smoke.png --fixed-fps 30 --script res://tests/session_smoke.gd
```

Or the first 5 frames of the main scene:

```sh
docker exec -w /work client-frames xvfb-run -a -s "-screen 0 1280x720x24" godot --path godot --rendering-method gl_compatibility --rendering-driver opengl3 --write-movie /frames/main.png --fixed-fps 30 --quit-after 5
```

Copy them out and remove the container:

```sh
out="$(mktemp -d)" && docker cp client-frames:/frames "$out" && echo "$out/frames"
docker rm -f client-frames
```

## What was seen

On 2026-12-23, on an aarch64 host with no GPU in the container (Mesa's llvmpipe):

- the session wrote `smoke00000000.png` and printed `SESSION-OK`. It quits after one frame;
- the main scene wrote `main00000000.png` to `main00000004.png`. Each is 1152 by 648 pixels
  and shows the game time and the body of the player as two lines of white text on grey;
- each also wrote a `.wav` file.

What failed: `godot --headless --write-movie` crashed with signal 11 and wrote no PNG file.
