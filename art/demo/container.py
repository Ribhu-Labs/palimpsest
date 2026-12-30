"""Makes the piece `container`, an equipment locker: a chest with a lid that opens at the front.

blender --background --factory-startup --python art/demo/container.py [-- <directory for pictures>]

It writes container.glb into the folder in which it is run.

Blender's axes: metres, Z up, the front is -Y. The origin is the middle of the base, on the ground.
"""
import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

# The linear numbers of docs/pieces.md, "Colours", and the roughness. Metallic is 0 on all of them.
MATERIALS = {
    "light grey": ((0.5841, 0.6038, 0.6240), 0.7),
    "graphite": ((0.0273, 0.0296, 0.0331), 0.7),
    "bare metal": ((0.2542, 0.2664, 0.2831), 0.4),
    "safety orange": ((0.8879, 0.1441, 0.0110), 0.7),
    "deep blue": ((0.0060, 0.0423, 0.1470), 0.7),
}
NAMES = list(MATERIALS)

whole = bmesh.new()


def add(part, colour, hidden=None):
    """Adds a closed part with its normals outward, without the faces that point to `hidden`."""
    bmesh.ops.recalc_face_normals(part, faces=part.faces)
    if hidden is not None:
        away = [f for f in part.faces if f.normal.dot(Vector(hidden)) > 0.99]
        bmesh.ops.delete(part, geom=away, context="FACES")
    for face in part.faces:
        face.material_index = NAMES.index(colour)
        face.smooth = False
    mesh = bpy.data.meshes.new("part")
    part.to_mesh(mesh)
    part.free()
    whole.from_mesh(mesh)
    bpy.data.meshes.remove(mesh)


def box(colour, x, y, z, bevel=0.0, hidden=None):
    """A box from the first to the second number of each axis."""
    part = bmesh.new()
    bmesh.ops.create_cube(part, size=1)
    size = Matrix.Diagonal((x[1] - x[0], y[1] - y[0], z[1] - z[0], 1))
    middle = Matrix.Translation((sum(x) / 2, sum(y) / 2, sum(z) / 2))
    bmesh.ops.transform(part, matrix=middle @ size, verts=part.verts)
    if bevel:
        bmesh.ops.bevel(part, geom=part.edges[:], offset=bevel, segments=1, affect="EDGES")
    add(part, colour, hidden)


def cylinder(colour, middle, axis, radius, length, sides, hidden=None):
    part = bmesh.new()
    bmesh.ops.create_cone(part, cap_ends=True, segments=sides, radius1=radius, radius2=radius, depth=length)
    turn = Vector((0, 0, 1)).rotation_difference(Vector(axis)).to_matrix().to_4x4()
    bmesh.ops.transform(part, matrix=Matrix.Translation(middle) @ turn, verts=part.verts)
    add(part, colour, hidden)


def fastener(middle, outward):
    """A hexagonal head without the face that lies on the panel."""
    cylinder("bare metal", middle, outward, 0.017, 0.012, 6, hidden=[-n for n in outward])


def rail(side):
    """A handrail on the left (-1) or right (1) end, a tube that goes out, along and back in."""
    inner, outer, reach, height, radius, sides = 0.56, 0.655, 0.23, 0.37, 0.017, 6
    path = [(inner, -reach), (outer, -reach + 0.03), (outer, reach - 0.03), (inner, reach)]
    part = bmesh.new()
    rings = []
    for i, (x, y) in enumerate(path):
        before, after = path[max(i - 1, 0)], path[min(i + 1, 3)]
        along = Vector((after[0] - before[0], after[1] - before[1], 0)).normalized()
        across = Vector((along.y, -along.x, 0))
        ring = []
        for k in range(sides):
            angle = math.tau * k / sides
            offset = across * math.cos(angle) + Vector((0, 0, 1)) * math.sin(angle)
            at = Vector((x, y, height)) + offset * radius
            ring.append(part.verts.new((at.x * side, at.y, at.z)))
        rings.append(ring)
    for one, two in zip(rings, rings[1:]):
        for k in range(sides):
            part.faces.new((one[k], one[(k + 1) % sides], two[(k + 1) % sides], two[k]))
    part.faces.new(rings[0])
    part.faces.new(rings[-1])
    add(part, "bare metal")


# The shape is older than the table "Shared measures" of docs/pieces.md and differs from it (#342).
def build():
    # The dark core shows in the grooves between the panels.
    box("graphite", (-0.555, 0.555), (-0.345, 0.345), (0.07, 0.84))
    # Two skids. They go into the ground, which is not flat. They end short of -0.1, which only the older
    # check of #202 refused: the check on main allows it (SLACK, godot/tests/session_pieces.gd).
    for x in (-0.40, 0.40):
        box("graphite", (x - 0.09, x + 0.09), (-0.36, 0.36), (-0.099, 0.09), 0.02)
    # The body: two lower shells side by side, the band, and the collar that the lid closes on.
    for x in ((-0.58, -0.011), (0.011, 0.58)):
        box("light grey", x, (-0.37, 0.37), (0.08, 0.485), 0.014)
    box("deep blue", (-0.574, 0.574), (-0.364, 0.364), (0.503, 0.575), 0.006)
    box("light grey", (-0.58, 0.58), (-0.37, 0.37), (0.593, 0.665), 0.012)
    # The lid goes over the body at the front and the ends, with two stiffeners on top.
    box("light grey", (-0.60, 0.60), (-0.405, 0.375), (0.69, 0.875), 0.028)
    for x in ((-0.535, -0.02), (0.02, 0.535)):
        box("light grey", x, (-0.32, 0.30), (0.86, 0.90), 0.012, hidden=(0, 0, -1))
    # The hinge, along the back edge.
    for x in (-0.36, 0.0, 0.36):
        cylinder("bare metal", (x, 0.383, 0.678), (1, 0, 0), 0.024, 0.20, 8)
    # The latch: a plate on the lid and a handle that a glove fits behind.
    box("graphite", (-0.20, 0.20), (-0.418, -0.40), (0.715, 0.85), 0.006)
    for x in (-0.15, 0.15):
        box("safety orange", (x - 0.02, x + 0.02), (-0.475, -0.41), (0.755, 0.81))
    box("safety orange", (-0.175, 0.175), (-0.505, -0.465), (0.745, 0.82), 0.01)
    for side in (-1, 1):
        rail(side)
    for x in (-0.52, -0.07, 0.07, 0.52):
        for z in (0.14, 0.425):
            fastener((x, -0.374, z), (0, -1, 0))
    for x in (-0.5535, 0.5535):
        for y in (-0.34, 0.31):
            fastener((x, y, 0.879), (0, 0, 1))


def make_object():
    mesh = bpy.data.meshes.new("container")
    bmesh.ops.triangulate(whole, faces=whole.faces)
    whole.to_mesh(mesh)
    for name, (colour, roughness) in MATERIALS.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        shader = material.node_tree.nodes["Principled BSDF"]
        shader.inputs["Base Color"].default_value = (*colour, 1)
        shader.inputs["Metallic"].default_value = 0
        shader.inputs["Roughness"].default_value = roughness
        shader.inputs["IOR"].default_value = 1.5
        shader.inputs["Specular IOR Level"].default_value = 0.5
        mesh.materials.append(material)
    made = bpy.data.objects.new("container", mesh)
    bpy.context.scene.collection.objects.link(made)
    return made


def export(made, out):
    bpy.ops.object.select_all(action="DESELECT")
    made.select_set(True)
    bpy.context.view_layer.objects.active = made
    bpy.ops.export_scene.gltf(
        filepath=out, export_format="GLB", use_selection=True, export_apply=True, export_yup=True,
        export_animations=False, export_skins=False, export_morph=False, export_texcoords=False,
        export_cameras=False, export_lights=False, export_extras=False,
        export_draco_mesh_compression_enable=False)


def pictures(directory):
    """Looks at the exported file, not at the model that it came from."""
    scene = bpy.context.scene
    ground = bpy.data.materials.new("ground")
    ground.use_nodes = True
    ground.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.25, 0.25, 0.25, 1)
    bpy.ops.mesh.primitive_plane_add(size=60)
    bpy.context.object.data.materials.append(ground)
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3
    sun.rotation_euler = (math.radians(45), 0, math.radians(-35))
    scene.collection.objects.link(sun)
    world = bpy.data.worlds.new("sky")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs["Color"].default_value = (0.35, 0.4, 0.5, 1)
    scene.world = world
    scene.view_settings.view_transform = "Standard"
    scene.render.resolution_x, scene.render.resolution_y = 1280, 720
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(camera)
    scene.camera = camera
    views = {
        "front-5m": ((0, -5, 1.7), 50),
        "front-corner": ((1.7, -2.1, 1.5), 45),
        "above": ((0.5, -1.1, 1.9), 45),
        "back": ((-1.5, 2.2, 1.5), 45),
    }
    for name, (place, lens) in views.items():
        camera.location = place
        camera.data.lens = lens
        camera.rotation_euler = (Vector((0, 0, 0.42)) - camera.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(directory, name + ".png")
        bpy.ops.render.render(write_still=True)


out = os.path.abspath("container.glb")
rest = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)
build()
locker = make_object()
export(locker, out)
if rest:
    bpy.data.objects.remove(locker)
    bpy.ops.import_scene.gltf(filepath=out)
    pictures(rest[0])
