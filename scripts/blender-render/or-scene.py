"""The fixture scene the companion journey renders.

Two keyframes and a moving cube, because a renderer that ignored the frames would write
one image repeated — the journey compares the first and last frame for exactly that
reason.
"""
import bpy
import math

scene = bpy.context.scene
scene.render.engine = "BLENDER_WORKBENCH"
scene.display.shading.light = "STUDIO"
scene.display.shading.color_type = "MATERIAL"

# Everything the fixture needs, so a fresh Blender with no default cube still draws one.
bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.delete()
bpy.ops.mesh.primitive_cube_add(size=1.6, location=(0.0, 0.0, 0.0))
cube = bpy.context.active_object
material = bpy.data.materials.new("OR")
material.diffuse_color = (0.88, 0.36, 0.16, 1.0)
cube.data.materials.append(material)

bpy.ops.object.camera_add(location=(4.2, -4.2, 3.0), rotation=(math.radians(66), 0.0, math.radians(45)))
scene.camera = bpy.context.active_object

for frame, angle in ((1, 0.0), (45, math.pi * 1.6)):
    cube.rotation_euler = (0.0, 0.0, angle)
    cube.keyframe_insert(data_path="rotation_euler", frame=frame)
