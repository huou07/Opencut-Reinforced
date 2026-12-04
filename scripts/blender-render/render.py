"""Renders a Blender scene file to PNG frames, for OR's companion catalogue.

Invoked as:
    blender --background --factory-startup --python render.py -- \
        <scene.py|scene.blend> <frames-dir> <frame-count> <fps> <width> <height>

Exit codes: 2 usage, 3 the scene file is not there, 4 Blender could not open it,
5 the render reported success but wrote no frames.

The scene is authored however its author writes Blender: bpy calls in a .py file, or a
.blend saved from the application. This adds a frame directory, a size and a length, and
nothing else — no geometry, no camera, no material is invented here. A scene that states
none of those renders whatever Blender renders for it.
"""
import os
import sys

import bpy  # provided by the interpreter Blender runs


def fail(code, message):
    print(message, file=sys.stderr)
    sys.exit(code)


def main(argv):
    if len(argv) < 6:
        fail(2, "usage: render.py <scene> <frames-dir> <frame-count> <fps> <width> <height>")
    scene_path, frames_dir = argv[0], argv[1]
    try:
        frame_count = int(argv[2])
        fps = int(argv[3])
        width = int(argv[4])
        height = int(argv[5])
    except ValueError:
        fail(2, "the frame count, rate and size must be whole numbers")
    if frame_count < 1 or fps < 1 or width < 1 or height < 1:
        fail(2, "the frame count, rate and size must each be at least one")

    if not os.path.isfile(scene_path):
        # The path the person typed, not Blender's own wording.
        fail(3, "the scene file is not there: " + scene_path)

    scene = bpy.context.scene
    if scene_path.endswith(".py"):
        # Run the author's own script; that is what turns it into a scene. `__file__`
        # is not set for `--python`, and a scene that imports a sibling module needs it.
        namespace = {"__name__": "__main__", "__file__": scene_path}
        with open(scene_path, "r", encoding="utf-8") as handle:
            source = handle.read()
        try:
            exec(compile(source, scene_path, "exec"), namespace)
        except SyntaxError as error:
            fail(4, f"the scene did not parse: {error}")
        except Exception as error:  # noqa: BLE001 - the scene's own failure is the message
            fail(4, f"the scene raised: {error!r}")
        scene = namespace.get("scene", bpy.context.scene)

    # The four things a companion job decides, applied to whatever scene came back.
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.render.resolution_percentage = 100
    scene.render.fps = fps
    scene.render.fps_base = 1.0
    scene.frame_start = 1
    scene.frame_end = frame_count
    # FFmpeg is NOT asked for a file: the catalogue stitches the frames, so the render
    # writes frames and nothing else. `frame-0001.png` is the name the stitch expects.
    scene.render.filepath = os.path.join(frames_dir, "frame-")
    scene.render.use_file_extension = True

    os.makedirs(frames_dir, exist_ok=True)
    bpy.ops.render.render(animation=True)

    written = [name for name in os.listdir(frames_dir) if name.endswith(".png")]
    if not written:
        fail(5, f"the render reported success but wrote no frames into {frames_dir}")
    print(f"rendered {len(written)} frame(s) into {frames_dir}")


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
