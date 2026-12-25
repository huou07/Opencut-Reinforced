#!/usr/bin/env python3
"""Author the base scene for the Crystal Expedition cinematic brief.

The generated `scene.or3d` holds the environment, rover, crystal, lighting and
all object/environment animation keyframes. Assets from Poly Haven are imported
and shots are directed afterwards through the `or 3d` CLI workflow.
"""
from __future__ import annotations

import json
import math
import random
from pathlib import Path

OUT = Path(__file__).resolve().parent
SCENE = OUT / "scene.or3d"

DURATION_MS = 30_000
FPS = 30
WIDTH = 1920
HEIGHT = 1080
CRYSTAL_Y = 0.38

# Rover cubic Bezier path in world XZ. P2/P3 are collinear with the origin so
# the rover finishes facing the crystal exactly.
P0 = (-9.4, 10.2)
P1 = (-7.2, 6.0)
P2 = (-2.94, 1.80)
P3 = (-0.98, 0.60)
MOVE_START = 0.4
MOVE_END = 12.8
WHEEL_RADIUS = 0.26


def r(value, places=4):
    return round(float(value), places)


def rv(values, places=4):
    return [r(value, places) for value in values]


def clamp(value, low, high):
    return max(low, min(high, value))


def smoothstep(value):
    value = clamp(value, 0.0, 1.0)
    return value * value * (3.0 - 2.0 * value)


def add3(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub3(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross3(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def dot3(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def norm3(a):
    length = math.sqrt(dot3(a, a)) or 1.0
    return (a[0] / length, a[1] / length, a[2] / length)


def lerp(a, b, t):
    return a + (b - a) * t


def lerp3(a, b, t):
    return (lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t))


def material(color, metallic=0.0, roughness=0.5, **extra):
    result = {"base_color": rv(color), "metallic": r(metallic), "roughness": r(roughness)}
    result.update(extra)
    return result


def obj(
    obj_id,
    kind="box",
    *,
    geometry=None,
    material_=None,
    position=None,
    rotation=None,
    scale=None,
    children=None,
    role=None,
    model=None,
    source=None,
    visible=True,
):
    value = {"id": obj_id, "kind": kind}
    if model is not None:
        value["model"] = model
    transform = {}
    if position is not None:
        transform["position"] = rv(position)
    if rotation is not None:
        transform["rotation"] = rv(rotation, 3)
    if scale is not None:
        transform["scale"] = rv(scale)
    if transform:
        value["transform"] = transform
    if geometry is not None:
        value["geometry"] = geometry
    if material_ is not None:
        value["material"] = material_
    if children:
        value["children"] = children
    if role is not None:
        value["role"] = role
    if source is not None:
        value["source"] = source
    if not visible:
        value["visible"] = False
    return value


def keyframe(at_ms, *, position=None, rotation=None, scale=None, easing="linear"):
    value = {"at_ms": int(round(at_ms)), "easing": easing}
    if position is not None:
        value["position"] = rv(position)
    if rotation is not None:
        value["rotation"] = rv(rotation, 3)
    if scale is not None:
        value["scale"] = rv(scale)
    return value


def animate(object_value, times, *, position=None, rotation=None, scale=None):
    keys = []
    for t in times:
        keys.append(
            keyframe(
                t * 1000.0,
                position=position(t) if position else None,
                rotation=rotation(t) if rotation else None,
                scale=scale(t) if scale else None,
            )
        )
    object_value["animation"] = {"keyframes": keys}


class MeshBuilder:
    def __init__(self):
        self.vertices = []
        self.normals = []
        self.indices = []

    def add_quad(self, p0, p1, p2, p3, normal):
        points = [p0, p1, p2, p3]
        face = cross3(sub3(p1, p0), sub3(p2, p0))
        if dot3(face, normal) < 0:
            points = [p0, p3, p2, p1]
        base = len(self.vertices)
        for point in points:
            self.vertices.append([r(point[0]), r(point[1]), r(point[2])])
            self.normals.append([r(normal[0], 5), r(normal[1], 5), r(normal[2], 5)])
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3])

    def add_tri(self, p0, p1, p2, normal):
        points = [p0, p1, p2]
        face = cross3(sub3(p1, p0), sub3(p2, p0))
        if dot3(face, normal) < 0:
            points = [p0, p2, p1]
        base = len(self.vertices)
        for point in points:
            self.vertices.append([r(point[0]), r(point[1]), r(point[2])])
            self.normals.append([r(normal[0], 5), r(normal[1], 5), r(normal[2], 5)])
        self.indices.extend([base, base + 1, base + 2])

    def add_cone(self, base_center, radius, height, sides=8, yaw=0.0):
        bx, by, bz = base_center
        apex = (bx, by + height, bz)
        points = [
            (
                bx + math.cos(2 * math.pi * i / sides + yaw) * radius,
                by,
                bz + math.sin(2 * math.pi * i / sides + yaw) * radius,
            )
            for i in range(sides)
        ]
        for i in range(sides):
            p0 = points[i]
            p1 = points[(i + 1) % sides]
            normal = norm3(cross3(sub3(p1, p0), sub3(apex, p0)))
            if dot3(normal, (p0[0] - bx, 0.0, p0[2] - bz)) < 0:
                normal = (-normal[0], -normal[1], -normal[2])
            self.add_tri(p0, p1, apex, normal)

    def geometry(self):
        return {
            "type": "mesh",
            "vertices": self.vertices,
            "normals": self.normals,
            "indices": self.indices,
        }


def add_irregular_rock(
    builder,
    center_x,
    center_z,
    radius,
    height,
    *,
    sides=7,
    seed=0,
    top_scale=0.62,
    y0=0.0,
    bands=4,
):
    rng = random.Random(seed)
    rings = []
    for band in range(bands + 1):
        t = band / bands
        y = y0 + height * (t ** 0.86)
        factor = [1.0, 0.98, 0.88, 0.72, top_scale][min(band, 4)]
        ring = []
        for side in range(sides):
            angle = 2 * math.pi * side / sides + rng.uniform(-0.12, 0.12)
            jitter = 1.0 + rng.uniform(-0.10, 0.10)
            ring.append(
                (
                    center_x + math.cos(angle) * radius * factor * jitter,
                    y,
                    center_z + math.sin(angle) * radius * factor * jitter,
                )
            )
        rings.append(ring)
    for band in range(bands):
        lower = rings[band]
        upper = rings[band + 1]
        for side in range(sides):
            p0 = lower[side]
            p1 = lower[(side + 1) % sides]
            p2 = upper[(side + 1) % sides]
            p3 = upper[side]
            mid = ((p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5, (p0[2] + p1[2]) * 0.5)
            outward = norm3((mid[0] - center_x, 0.35, mid[2] - center_z))
            builder.add_quad(p0, p1, p2, p3, outward)
    top_ring = rings[-1]
    top_center = (center_x, y0 + height, center_z)
    for side in range(sides):
        builder.add_tri(
            top_center,
            top_ring[side],
            top_ring[(side + 1) % sides],
            (0.0, 1.0, 0.0),
        )


def add_mesa(lower_builder, upper_builder, center_x, center_z, radius, height, *, sides=9, seed=0):
    rng = random.Random(seed)
    levels = [
        (0.0, 1.0, lower_builder),
        (0.22, 0.96, lower_builder),
        (0.52, 0.91, lower_builder),
        (0.58, 0.86, upper_builder),
        (0.86, 0.80, upper_builder),
        (1.0, 0.76, upper_builder),
    ]
    rings = []
    for t, factor, _builder in levels:
        ring = []
        for side in range(sides):
            angle = 2 * math.pi * side / sides + rng.uniform(-0.09, 0.09)
            jitter = 1.0 + rng.uniform(-0.07, 0.07)
            ring.append(
                (
                    center_x + math.cos(angle) * radius * factor * jitter,
                    height * t,
                    center_z + math.sin(angle) * radius * factor * jitter,
                )
            )
        rings.append(ring)
    for band in range(len(rings) - 1):
        builder = levels[band + 1][2]
        lower = rings[band]
        upper = rings[band + 1]
        for side in range(sides):
            p0 = lower[side]
            p1 = lower[(side + 1) % sides]
            p2 = upper[(side + 1) % sides]
            p3 = upper[side]
            mid = ((p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5, (p0[2] + p1[2]) * 0.5)
            outward = norm3((mid[0] - center_x, 0.22, mid[2] - center_z))
            builder.add_quad(p0, p1, p2, p3, outward)
    top_center = (center_x, height, center_z)
    for side in range(sides):
        upper_builder.add_tri(
            top_center,
            rings[-1][side],
            rings[-1][(side + 1) % sides],
            (0.0, 1.0, 0.0),
        )


def add_bipyramid(
    builder,
    *,
    radius,
    bottom_tip_y,
    lower_ring_y,
    upper_ring_y,
    top_tip_y,
    sides=6,
    twist_degrees=0.0,
    center=(0.0, 0.0, 0.0),
):
    cx, cy, cz = center
    lower = []
    upper = []
    twist = math.radians(twist_degrees)
    for side in range(sides):
        angle = 2 * math.pi * side / sides
        lower.append(
            (
                cx + math.cos(angle) * radius,
                cy + lower_ring_y,
                cz + math.sin(angle) * radius,
            )
        )
        upper.append(
            (
                cx + math.cos(angle + twist) * radius * 0.92,
                cy + upper_ring_y,
                cz + math.sin(angle + twist) * radius * 0.92,
            )
        )
    bottom_tip = (cx, cy + bottom_tip_y, cz)
    top_tip = (cx, cy + top_tip_y, cz)
    for side in range(sides):
        p0 = lower[side]
        p1 = lower[(side + 1) % sides]
        mid = ((p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5, (p0[2] + p1[2]) * 0.5)
        normal = norm3((mid[0] - cx, 0.25, mid[2] - cz))
        builder.add_tri(bottom_tip, p1, p0, normal)
        q0 = upper[side]
        q1 = upper[(side + 1) % sides]
        mid2 = ((p0[0] + q0[0]) * 0.5, (p0[1] + q0[1]) * 0.5, (p0[2] + q0[2]) * 0.5)
        normal2 = norm3((mid2[0] - cx, 0.12, mid2[2] - cz))
        builder.add_quad(p0, p1, q1, q0, normal2)
        mid3 = ((q0[0] + q1[0]) * 0.5, (q0[1] + q1[1]) * 0.5, (q0[2] + q1[2]) * 0.5)
        normal3 = norm3((mid3[0] - cx, 0.35, mid3[2] - cz))
        builder.add_tri(q0, q1, top_tip, normal3)


def add_octahedron(builder, center, size, normal_hint=None):
    cx, cy, cz = center
    s = size
    verts = [
        (cx, cy + s, cz),
        (cx, cy - s, cz),
        (cx + s, cy, cz),
        (cx - s, cy, cz),
        (cx, cy, cz + s),
        (cx, cy, cz - s),
    ]
    faces = [
        (0, 2, 4),
        (0, 4, 3),
        (0, 3, 5),
        (0, 5, 2),
        (1, 4, 2),
        (1, 3, 4),
        (1, 5, 3),
        (1, 2, 5),
    ]
    for a, b, c in faces:
        p0, p1, p2 = verts[a], verts[b], verts[c]
        face = cross3(sub3(p1, p0), sub3(p2, p0))
        if dot3(face, sub3(p0, (cx, cy, cz))) < 0:
            p1, p2 = p2, p1
        builder.add_tri(p0, p1, p2, (0.0, 1.0, 0.0))


def bezier(u):
    v = 1.0 - u
    return (
        v * v * v * P0[0] + 3 * v * v * u * P1[0] + 3 * v * u * u * P2[0] + u * u * u * P3[0],
        v * v * v * P0[1] + 3 * v * v * u * P1[1] + 3 * v * u * u * P2[1] + u * u * u * P3[1],
    )


def bezier_tangent(u):
    v = 1.0 - u
    dx = (
        3 * v * v * (P1[0] - P0[0])
        + 6 * v * u * (P2[0] - P1[0])
        + 3 * u * u * (P3[0] - P2[0])
    )
    dz = (
        3 * v * v * (P1[1] - P0[1])
        + 6 * v * u * (P2[1] - P1[1])
        + 3 * u * u * (P3[1] - P2[1])
    )
    length = math.hypot(dx, dz) or 1.0
    return dx / length, dz / length


ARC_SAMPLES = 600
ARC = [0.0]
_prev = bezier(0.0)
for _i in range(1, ARC_SAMPLES + 1):
    _point = bezier(_i / ARC_SAMPLES)
    ARC.append(ARC[-1] + math.hypot(_point[0] - _prev[0], _point[1] - _prev[1]))
    _prev = _point


def arc_length(u):
    index = clamp(u, 0.0, 1.0) * ARC_SAMPLES
    low = int(index)
    high = min(ARC_SAMPLES, low + 1)
    frac = index - low
    return ARC[low] + (ARC[high] - ARC[low]) * frac


def rover_progress(t):
    if t <= MOVE_START:
        return 0.0
    if t >= MOVE_END:
        return 1.0
    return smoothstep((t - MOVE_START) / (MOVE_END - MOVE_START))


def rover_pose(t):
    u = rover_progress(t)
    x, z = bezier(u)
    tx, tz = bezier_tangent(u)
    yaw = math.degrees(math.atan2(tx, tz))
    return x, z, yaw, u


def rover_distance(t):
    return arc_length(rover_progress(t))


def rover_roll(t):
    return 0.0


def approach(t, start, end):
    return smoothstep(clamp((t - start) / max(1e-6, end - start), 0.0, 1.0))


def arm_reach(t):
    reach = 0.35 * approach(t, 13.2, 15.5)
    reach += 0.65 * approach(t, 17.0, 19.4)
    # tiny touch pulse around the moment the crystal wakes
    if 19.4 <= t <= 20.4:
        reach += 0.035 * math.sin(math.pi * clamp((t - 19.4) / 1.0, 0.0, 1.0))
    reach -= 0.18 * approach(t, 21.8, 24.2)
    return clamp(reach, 0.0, 1.05)


def build_scene():
    # Materials
    ground_mat = material((0.34, 0.13, 0.075), 0.0, 0.98)
    path_mat = material((0.20, 0.085, 0.055), 0.0, 0.96)
    mesa_dark = material((0.22, 0.08, 0.058), 0.0, 0.96)
    mesa_light = material((0.36, 0.145, 0.085), 0.0, 0.95)
    dune_mat = material((0.42, 0.17, 0.095), 0.0, 0.98)
    mountain_mat = material((0.21, 0.095, 0.12), 0.0, 1.0)
    rock_mat = material((0.26, 0.095, 0.062), 0.0, 0.95)
    pedestal_mat = material((0.095, 0.06, 0.065), 0.05, 0.9)
    crystal_mat = material(
        (0.02, 0.38, 0.48),
        0.15,
        0.14,
        emissive=[0.08, 0.72, 0.92],
        emissive_strength=1.7,
    )
    crystal_bright = material(
        (0.04, 0.55, 0.68),
        0.1,
        0.12,
        emissive=[0.14, 0.86, 1.0],
        emissive_strength=2.5,
    )
    glow_mat = material(
        (0.10, 0.72, 0.95),
        0.0,
        0.5,
        alpha=0.16,
        alpha_mode="blend",
        unlit=True,
    )
    glow_outer_mat = material(
        (0.06, 0.55, 0.85),
        0.0,
        0.6,
        alpha=0.065,
        alpha_mode="blend",
        unlit=True,
    )
    pool_mat = material(
        (0.08, 0.68, 0.88),
        0.0,
        0.5,
        alpha=0.17,
        alpha_mode="blend",
        unlit=True,
    )
    star_mat = material((0.72, 0.82, 1.0), 0.0, 0.5, unlit=True)
    planet_mat = material(
        (0.46, 0.43, 0.45),
        0.0,
        0.95,
        emissive=[0.18, 0.17, 0.21],
        emissive_strength=0.5,
    )
    cream = material((0.72, 0.69, 0.60), 0.35, 0.4)
    orange = material((0.85, 0.28, 0.045), 0.25, 0.42)
    teal = material((0.025, 0.36, 0.40), 0.45, 0.35)
    dark = material((0.035, 0.04, 0.045), 0.2, 0.55)
    tire = material((0.012, 0.012, 0.014), 0.0, 0.86)
    rim = material((0.52, 0.55, 0.58), 0.9, 0.25)
    marker = material(
        (0.95, 0.42, 0.03), 0.2, 0.35, emissive=[0.7, 0.2, 0.01], emissive_strength=1.4
    )
    lens = material(
        (0.10, 0.85, 0.95),
        0.1,
        0.2,
        emissive=[0.25, 0.95, 1.0],
        emissive_strength=4.5,
    )
    headlight = material(
        (1.0, 0.90, 0.74),
        0.1,
        0.2,
        emissive=[1.0, 0.86, 0.64],
        emissive_strength=3.6,
    )

    # Environment meshes
    ground = MeshBuilder()
    ground.add_quad((-40, -0.04, -40), (40, -0.04, -40), (40, -0.04, 40), (-40, -0.04, 40), (0, 1, 0))

    path = MeshBuilder()
    steps = 64
    for i in range(steps):
        u0 = i / steps
        u1 = (i + 1) / steps
        p0 = bezier(u0)
        p1 = bezier(u1)
        tx0, tz0 = bezier_tangent(u0)
        tx1, tz1 = bezier_tangent(u1)
        n0 = (tz0, -tx0)
        n1 = (tz1, -tx1)
        half = 0.64
        y = 0.002
        l0 = (p0[0] + n0[0] * half, y, p0[1] + n0[1] * half)
        r0 = (p0[0] - n0[0] * half, y, p0[1] - n0[1] * half)
        l1 = (p1[0] + n1[0] * half, y, p1[1] + n1[1] * half)
        r1 = (p1[0] - n1[0] * half, y, p1[1] - n1[1] * half)
        path.add_quad(l0, r0, r1, l1, (0.0, 1.0, 0.0))

    mesas_dark = MeshBuilder()
    mesas_light = MeshBuilder()
    mesa_specs = [
        (-18.2, 8.2, 5.0, 8.0, 11),
        (-15.8, -5.2, 6.4, 10.5, 12),
        (-8.6, -17.0, 7.2, 13.0, 13),
        (2.4, -22.5, 6.8, 11.0, 14),
        (13.4, -16.8, 7.0, 11.5, 15),
        (20.0, -0.5, 5.6, 8.5, 16),
        (16.8, 15.5, 4.8, 7.0, 17),
        (-20.8, 16.0, 5.8, 9.0, 18),
    ]
    for x, z, radius, height, seed in mesa_specs:
        add_mesa(mesas_dark, mesas_light, x, z, radius, height, sides=9, seed=seed)

    rock_scatter = MeshBuilder()
    rng = random.Random(23)
    placed = 0
    attempts = 0
    while placed < 34 and attempts < 500:
        attempts += 1
        x = rng.uniform(-13.0, 13.0)
        z = rng.uniform(-13.0, 13.0)
        if math.hypot(x, z) < 2.35:
            continue
        # keep the rover path and camera corridors readable
        nearest = min(
            math.hypot(x - bezier(i / 30)[0], z - bezier(i / 30)[1]) for i in range(31)
        )
        if nearest < 1.65:
            continue
        if math.hypot(x + 5.3, z - 8.2) < 2.2:
            continue
        radius = rng.uniform(0.18, 0.52)
        height = rng.uniform(0.16, 0.48)
        add_irregular_rock(
            rock_scatter,
            x,
            z,
            radius,
            height,
            sides=rng.choice([5, 6, 7]),
            seed=placed + 100,
            top_scale=rng.uniform(0.45, 0.7),
        )
        placed += 1

    dunes = MeshBuilder()
    for x, z, radius, height in [
        (-27, -9, 12, 3.4),
        (24, -12, 11, 3.0),
        (-15, 25, 10, 2.6),
        (20, 22, 12, 3.2),
        (29, 9, 9, 2.4),
    ]:
        dunes.add_cone((x, -0.04, z), radius, height, sides=12)

    mountains = MeshBuilder()
    for x, z, radius, height in [
        (-46, -24, 26, 14),
        (-20, -46, 24, 18),
        (14, -48, 26, 16),
        (44, -26, 24, 13),
        (46, 18, 22, 12),
        (-42, 24, 25, 13),
        (2, -58, 30, 22),
    ]:
        mountains.add_cone((x, -0.04, z), radius, height, sides=8)

    stars = MeshBuilder()
    star_rng = random.Random(41)
    for _ in range(90):
        azimuth = star_rng.uniform(0.0, math.tau)
        elevation = math.radians(star_rng.uniform(10.0, 68.0))
        distance = star_rng.uniform(38.0, 58.0)
        x = math.cos(elevation) * math.sin(azimuth) * distance
        y = 2.0 + math.sin(elevation) * distance
        z = math.cos(elevation) * math.cos(azimuth) * distance
        add_octahedron(stars, (x, y, z), star_rng.uniform(0.09, 0.22))

    pedestal = MeshBuilder()
    add_irregular_rock(pedestal, 0.0, 0.0, 0.62, CRYSTAL_Y, sides=9, seed=77, top_scale=0.74, bands=3)
    # A couple of small stones around the base to seat the crystal.
    for x, z, radius, height, seed in [
        (0.82, 0.34, 0.22, 0.16, 81),
        (-0.66, 0.56, 0.18, 0.13, 82),
        (0.34, -0.74, 0.20, 0.14, 83),
        (-0.64, -0.45, 0.16, 0.11, 84),
    ]:
        add_irregular_rock(pedestal, x, z, radius, height, sides=6, seed=seed, top_scale=0.55)

    environment_children = [
        obj("ground", geometry=ground.geometry(), material_=ground_mat, role="ground"),
        obj("path", geometry=path.geometry(), material_=path_mat, role="path"),
        obj("mesas", geometry=mesas_dark.geometry(), material_=mesa_dark, role="environment_rock"),
        obj("mesas_light", geometry=mesas_light.geometry(), material_=mesa_light, role="environment_rock"),
        obj("rock_scatter", geometry=rock_scatter.geometry(), material_=rock_mat, role="environment_rock"),
        obj("dunes", geometry=dunes.geometry(), material_=dune_mat, role="dune"),
        obj("mountains", geometry=mountains.geometry(), material_=mountain_mat, role="mountain"),
        obj("pedestal", geometry=pedestal.geometry(), material_=pedestal_mat, role="pedestal"),
    ]

    # Stars fade in as the sky turns to night.
    stars_obj = obj("stars", geometry=stars.geometry(), material_=star_mat, role="stars")
    star_states = [
        (0.0, 0.001),
        (19.5, 0.001),
        (24.0, 1.0),
        (30.0, 1.0),
    ]
    stars_obj["animation"] = {
        "keyframes": [
            keyframe(t * 1000.0, scale=[value, value, value], easing="ease_in_out" if index else "linear")
            for index, (t, value) in enumerate(star_states)
        ]
    }

    planet = obj(
        "planet",
        kind="sphere",
        geometry={"type": "sphere", "radius": 2.8, "rings": 18, "sectors": 24},
        material_=planet_mat,
        position=[-12.5, 23.5, -35.0],
        role="sky",
    )

    # Crystal formation
    core = MeshBuilder()
    add_bipyramid(
        core,
        radius=0.27,
        bottom_tip_y=-0.70,
        lower_ring_y=-0.44,
        upper_ring_y=0.46,
        top_tip_y=0.88,
        sides=6,
        twist_degrees=18.0,
    )
    crystal_children = [
        obj(
            "crystal_core",
            geometry=core.geometry(),
            material_=crystal_bright,
            position=[0.0, 0.72, 0.0],
            role="crystal_core",
        )
    ]
    for index, (x, z, height, tilt, yaw) in enumerate(
        [
            (-0.38, 0.15, 0.62, -16.0, 15.0),
            (0.34, -0.14, 0.52, 14.0, -20.0),
            (0.08, 0.40, 0.46, 22.0, 5.0),
            (-0.18, -0.36, 0.40, -24.0, 28.0),
        ]
    ):
        shard = MeshBuilder()
        add_bipyramid(
            shard,
            radius=0.12 if index > 0 else 0.16,
            bottom_tip_y=-0.05,
            lower_ring_y=0.12,
            upper_ring_y=height - 0.12,
            top_tip_y=height,
            sides=6,
            twist_degrees=20.0,
        )
        crystal_children.append(
            obj(
                f"crystal_spike_{index + 1}",
                geometry=shard.geometry(),
                material_=crystal_mat,
                position=[x, 0.06, z],
                rotation=[tilt, yaw, 0.0],
                role="crystal",
            )
        )

    crystal = obj(
        "crystal",
        kind="group",
        position=[0.0, CRYSTAL_Y, 0.0],
        children=crystal_children,
        role="crystal",
    )
    crystal_states = [(0.0, 0.0), (19.0, 10.0), (23.0, 52.0), (26.0, 78.0), (30.0, 100.0)]
    crystal["animation"] = {
        "keyframes": [
            keyframe(t * 1000.0, rotation=[0.0, angle, 0.0], easing="ease_in_out")
            for t, angle in crystal_states
        ]
    }

    def glow_scale(times, values):
        return [
            keyframe(t * 1000.0, scale=[value, value, value])
            for t, value in zip(times, values)
        ]

    glow_inner = obj(
        "crystal_glow_inner",
        kind="sphere",
        geometry={"type": "sphere", "radius": 0.82, "rings": 16, "sectors": 20},
        material_=glow_mat,
        position=[0.0, CRYSTAL_Y + 0.81, 0.0],
        role="crystal_glow",
    )
    glow_inner["animation"] = {
        "keyframes": glow_scale(
            [0.0, 19.6, 19.8, 20.8, 21.8, 23.2, 24.6, 26.0, 28.0, 30.0],
            [0.001, 0.001, 0.08, 0.55, 1.0, 1.06, 1.0, 1.05, 1.0, 1.03],
        )
    }
    glow_outer = obj(
        "crystal_glow_outer",
        kind="sphere",
        geometry={"type": "sphere", "radius": 1.42, "rings": 14, "sectors": 18},
        material_=glow_outer_mat,
        position=[0.0, CRYSTAL_Y + 0.81, 0.0],
        role="crystal_glow",
    )
    glow_outer["animation"] = {
        "keyframes": glow_scale(
            [0.0, 19.8, 20.2, 21.4, 22.6, 24.2, 26.0, 28.0, 30.0],
            [0.001, 0.001, 0.06, 0.4, 0.92, 1.0, 0.97, 1.02, 1.0],
        )
    }
    light_pool = obj(
        "crystal_light_pool",
        kind="cylinder",
        geometry={"type": "cylinder", "radius": 2.55, "height": 0.012, "segments": 36},
        material_=pool_mat,
        position=[0.0, 0.015, 0.0],
        role="crystal_light",
    )
    light_pool["animation"] = {
        "keyframes": glow_scale(
            [0.0, 19.8, 20.2, 21.6, 23.0, 25.0, 28.0, 30.0],
            [0.001, 0.001, 0.15, 0.65, 1.0, 0.95, 1.0, 0.98],
        )
    }

    # Rising crystal shards around the pedestal (separate animated objects).
    shard_specs = [
        (5.0, 1.28, 0.56, 0.13, 12.0),
        (55.0, 1.46, 0.70, 0.15, -8.0),
        (96.0, 1.34, 0.48, 0.12, 18.0),
        (196.0, 1.40, 0.62, 0.14, -16.0),
        (246.0, 1.30, 0.52, 0.12, 10.0),
        (296.0, 1.48, 0.66, 0.15, -12.0),
    ]
    shard_objects = []
    for index, (angle_deg, radius, height, base_radius, tilt) in enumerate(shard_specs):
        angle = math.radians(angle_deg)
        x = math.cos(angle) * radius
        z = math.sin(angle) * radius
        builder = MeshBuilder()
        add_bipyramid(
            builder,
            radius=base_radius,
            bottom_tip_y=0.0,
            lower_ring_y=0.16,
            upper_ring_y=height - 0.14,
            top_tip_y=height,
            sides=6,
            twist_degrees=15.0,
        )
        shard = obj(
            f"crystal_shard_{index + 1}",
            geometry=builder.geometry(),
            material_=crystal_mat,
            position=[x, -0.45, z],
            rotation=[tilt * 0.4, angle_deg, tilt],
            role="crystal_shard",
        )
        keys = []
        for t, scale_value, y_value, yaw in [
            (0.0, 0.001, -0.45, angle_deg),
            (19.8, 0.001, -0.45, angle_deg),
            (20.9, 0.42, -0.22, angle_deg + 8.0),
            (22.4, 1.0, 0.0, angle_deg + 14.0),
            (25.0, 1.0, 0.0, angle_deg + 18.0),
            (30.0, 1.0, 0.0, angle_deg + 22.0),
        ]:
            keys.append(
                keyframe(
                    t * 1000.0,
                    position=[x, y_value, z],
                    rotation=[tilt * 0.4, yaw, tilt],
                    scale=[scale_value, scale_value, scale_value],
                    easing="ease_in_out" if 0 < len(keys) < 5 else "linear",
                )
            )
        shard["animation"] = {"keyframes": keys}
        shard_objects.append(shard)

    # Rover
    rover_children = []
    wheel_specs = [(1, "fl", 0.44), (-1, "fr", 0.44), (1, "rl", -0.44), (-1, "rr", -0.44)]
    wheel_world_x = 0.66
    wheel_y = WHEEL_RADIUS
    for side, suffix, axle_z in wheel_specs:
        spin = obj(
            f"rover_wheel_{suffix}_spin",
            kind="group",
            position=[side * wheel_world_x, wheel_y, axle_z],
            role="rover_wheel",
            children=[
                obj(
                    f"rover_tire_{suffix}",
                    geometry={"type": "cylinder", "radius": WHEEL_RADIUS, "height": 0.18, "segments": 20},
                    material_=tire,
                    rotation=[0.0, 0.0, 90.0],
                    role="rover_wheel_tire",
                ),
                obj(
                    f"rover_rim_{suffix}",
                    geometry={"type": "cylinder", "radius": 0.155, "height": 0.19, "segments": 16},
                    material_=rim,
                    rotation=[0.0, 0.0, 90.0],
                    role="rover_wheel_rim",
                ),
                obj(
                    f"rover_marker_{suffix}",
                    geometry={"type": "box", "size": [0.025, 0.055, 0.045], "bevel": 0.008},
                    material_=marker,
                    position=[side * 0.10, 0.17, 0.0],
                    role="rover_wheel_marker",
                ),
            ],
        )
        rover_children.append(spin)

    body_children = [
        obj(
            "rover_hull",
            geometry={"type": "box", "size": [1.10, 0.36, 0.96], "bevel": 0.085},
            material_=cream,
            position=[0.0, 0.55, 0.0],
            role="rover_chassis",
        ),
        obj(
            "rover_deck",
            geometry={"type": "box", "size": [0.84, 0.10, 0.68], "bevel": 0.04},
            material_=teal,
            position=[0.0, 0.78, -0.04],
            role="rover_chassis",
        ),
        obj(
            "rover_bumper_front",
            geometry={"type": "box", "size": [0.96, 0.12, 0.12], "bevel": 0.03},
            material_=dark,
            position=[0.0, 0.38, 0.51],
            role="rover_bumper",
        ),
        obj(
            "rover_bumper_rear",
            geometry={"type": "box", "size": [0.96, 0.12, 0.12], "bevel": 0.03},
            material_=dark,
            position=[0.0, 0.38, -0.51],
            role="rover_bumper",
        ),
        obj(
            "rover_lightbar",
            geometry={"type": "box", "size": [0.48, 0.065, 0.04], "bevel": 0.015},
            material_=headlight,
            position=[0.0, 0.63, 0.495],
            role="rover_light",
        ),
        obj(
            "rover_chest_light",
            geometry={"type": "sphere", "radius": 0.055, "rings": 8, "sectors": 10},
            material_=lens,
            position=[0.0, 0.72, 0.34],
            role="rover_light",
        ),
    ]
    for side, suffix in [(1, "l"), (-1, "r")]:
        body_children.append(
            obj(
                f"rover_accent_{suffix}",
                geometry={"type": "box", "size": [0.035, 0.12, 0.54], "bevel": 0.015},
                material_=orange,
                position=[side * 0.555, 0.56, 0.0],
                role="rover_accent",
            )
        )
        body_children.append(
            obj(
                f"rover_headlight_{suffix}",
                geometry={"type": "sphere", "radius": 0.065, "rings": 8, "sectors": 10},
                material_=headlight,
                position=[side * 0.33, 0.56, 0.49],
                scale=[1.25, 0.85, 0.55],
                role="rover_light",
            )
        )
        body_children.append(
            obj(
                f"rover_fender_{suffix}",
                geometry={"type": "box", "size": [0.16, 0.11, 0.96], "bevel": 0.04},
                material_=teal,
                position=[side * 0.64, 0.53, 0.0],
                role="rover_fender",
            )
        )

    # Neck / head
    head_children = [
        obj(
            "rover_head_shell",
            geometry={"type": "box", "size": [0.42, 0.26, 0.34], "bevel": 0.07},
            material_=cream,
            role="rover_head",
        ),
        obj(
            "rover_visor",
            geometry={"type": "box", "size": [0.30, 0.14, 0.055], "bevel": 0.025},
            material_=dark,
            position=[0.0, 0.0, 0.18],
            role="rover_head",
        ),
        obj(
            "rover_eye",
            geometry={"type": "sphere", "radius": 0.062, "rings": 10, "sectors": 12},
            material_=lens,
            position=[0.0, 0.0, 0.215],
            role="rover_eye",
        ),
        obj(
            "rover_antenna",
            geometry={"type": "cylinder", "radius": 0.014, "height": 0.22, "segments": 10},
            material_=dark,
            position=[0.13, 0.22, -0.06],
            role="rover_head",
        ),
        obj(
            "rover_antenna_tip",
            geometry={"type": "sphere", "radius": 0.032, "rings": 8, "sectors": 10},
            material_=orange,
            position=[0.13, 0.34, -0.06],
            role="rover_head",
        ),
    ]
    for side, suffix in [(1, "l"), (-1, "r")]:
        head_children.append(
            obj(
                f"rover_ear_{suffix}",
                geometry={"type": "box", "size": [0.06, 0.14, 0.14], "bevel": 0.025},
                material_=orange,
                position=[side * 0.23, 0.01, 0.0],
                role="rover_head",
            )
        )
    head = obj("rover_head", kind="group", position=[0.0, 0.30, 0.0], children=head_children, role="rover_head")
    neck_children = [
        obj(
            "rover_mast",
            geometry={"type": "cylinder", "radius": 0.055, "height": 0.28, "segments": 12},
            material_=dark,
            position=[0.0, 0.14, 0.0],
            role="rover_neck",
        ),
        obj(
            "rover_neck_collar",
            geometry={"type": "cylinder", "radius": 0.09, "height": 0.06, "segments": 14},
            material_=teal,
            position=[0.0, 0.03, 0.0],
            role="rover_neck",
        ),
        head,
    ]
    neck = obj("rover_neck", kind="group", position=[0.0, 0.86, 0.08], children=neck_children, role="rover_neck")
    body_children.append(neck)

    # Arm hierarchy on the rover's +X side.
    hand = obj(
        "rover_hand",
        kind="group",
        children=[
            obj(
                "rover_palm",
                geometry={"type": "box", "size": [0.13, 0.12, 0.16], "bevel": 0.03},
                material_=teal,
                position=[0.0, -0.04, 0.02],
                role="rover_hand",
            ),
            obj(
                "rover_finger_a",
                geometry={"type": "box", "size": [0.035, 0.10, 0.06], "bevel": 0.012},
                material_=orange,
                position=[0.045, -0.12, 0.03],
                role="rover_hand",
            ),
            obj(
                "rover_finger_b",
                geometry={"type": "box", "size": [0.035, 0.10, 0.06], "bevel": 0.012},
                material_=orange,
                position=[-0.045, -0.12, 0.03],
                role="rover_hand",
            ),
        ],
        role="rover_hand",
    )
    wrist = obj(
        "rover_wrist",
        kind="group",
        position=[0.0, -0.40, 0.0],
        children=[
            obj(
                "rover_wrist_joint",
                geometry={"type": "sphere", "radius": 0.065, "rings": 8, "sectors": 10},
                material_=orange,
                role="rover_arm",
            ),
            hand,
        ],
        role="rover_arm",
    )
    elbow = obj(
        "rover_elbow",
        kind="group",
        position=[0.0, -0.42, 0.0],
        children=[
            obj(
                "rover_forearm",
                geometry={"type": "capsule", "radius": 0.05, "height": 0.30, "segments": 12, "rings": 6},
                material_=cream,
                position=[0.0, -0.20, 0.0],
                role="rover_arm",
            ),
            obj(
                "rover_elbow_joint",
                geometry={"type": "sphere", "radius": 0.075, "rings": 8, "sectors": 10},
                material_=orange,
                role="rover_arm",
            ),
            wrist,
        ],
        role="rover_arm",
    )
    shoulder = obj(
        "rover_shoulder",
        kind="group",
        position=[-0.60, 0.68, 0.18],
        children=[
            obj(
                "rover_upper_arm",
                geometry={"type": "capsule", "radius": 0.055, "height": 0.31, "segments": 12, "rings": 6},
                material_=cream,
                position=[0.0, -0.21, 0.0],
                role="rover_arm",
            ),
            obj(
                "rover_shoulder_joint",
                geometry={"type": "sphere", "radius": 0.09, "rings": 10, "sectors": 12},
                material_=orange,
                role="rover_arm",
            ),
            elbow,
        ],
        role="rover_arm",
    )
    body_children.append(shoulder)
    body = obj("rover_body", kind="group", children=body_children, role="rover_body")
    rover_children.insert(0, body)
    rover = obj("rover", kind="group", position=[P0[0], 0.0, P0[1]], children=rover_children, role="rover")

    # Rover animation
    sample_times = [i * 0.1 for i in range(int(DURATION_MS / 100) + 1)]
    animate(
        rover,
        sample_times,
        position=lambda t: (rover_pose(t)[0], 0.0, rover_pose(t)[1]),
        rotation=lambda t: (0.0, rover_pose(t)[2], 0.0),
    )
    animate(
        body,
        sample_times,
        position=lambda t: (
            0.0,
            0.012 * math.sin(t * 9.0) * math.sin(math.pi * clamp((t - MOVE_START) / (MOVE_END - MOVE_START), 0.0, 1.0)),
            0.0,
        ),
        rotation=lambda t: (
            0.7 * math.sin(t * 5.2) * math.sin(math.pi * clamp((t - MOVE_START) / (MOVE_END - MOVE_START), 0.0, 1.0)),
            0.0,
            1.2 * math.sin(t * 6.4) * math.sin(math.pi * clamp((t - MOVE_START) / (MOVE_END - MOVE_START), 0.0, 1.0)),
        ),
    )
    for spin in rover_children:
        if spin.get("role") != "rover_wheel":
            continue
        animate(
            spin,
            sample_times,
            rotation=lambda t: (math.degrees(rover_distance(t) / WHEEL_RADIUS), 0.0, 0.0),
        )

    def neck_rotation(t):
        scan_weight = 1.0 - approach(t, 11.8, 14.2)
        yaw = 9.0 * math.sin(t * 0.84) * scan_weight
        # after stopping, face the crystal and look up slightly
        look_up = -7.0 * approach(t, 13.2, 15.5)
        look_up -= 4.0 * approach(t, 21.2, 23.2)
        # a small excited nod after the crystal wakes
        look_up += 3.0 * math.sin((t - 22.0) * 2.4) * approach(t, 22.0, 23.0) * (1.0 - approach(t, 26.0, 27.5))
        return (look_up, yaw, 0.0)

    animate(neck, sample_times, rotation=neck_rotation)
    animate(head, sample_times, rotation=lambda t: (neck_rotation(t)[0] * 0.35, neck_rotation(t)[1] * 0.4, 0.0))

    def arm_angles(t):
        reach = arm_reach(t)
        shoulder_x = lerp(0.0, -53.0, reach)
        shoulder_z = lerp(-6.0, 125.0, reach)
        elbow_x = lerp(-12.0, -6.0, reach)
        wrist_x = lerp(0.0, 5.0, reach)
        return (shoulder_x, shoulder_z, elbow_x, wrist_x)

    animate(shoulder, sample_times, rotation=lambda t: (arm_angles(t)[0], 0.0, arm_angles(t)[1]))
    animate(elbow, sample_times, rotation=lambda t: (arm_angles(t)[2], 0.0, 0.0))
    animate(wrist, sample_times, rotation=lambda t: (arm_angles(t)[3], 0.0, 0.0))

    environment = {
        "sky_top": [0.14, 0.20, 0.46],
        "sky_horizon": [1.0, 0.48, 0.18],
        "ground_color": [0.26, 0.11, 0.075],
        "sun_direction": [0.62, 0.34, 0.32],
        "sun_color": [1.0, 0.62, 0.32],
        "sun_intensity": 4.8,
        "ambient_intensity": 0.42,
        "fog_color": [0.88, 0.44, 0.24],
        "fog_density": 0.0012,
        "exposure": 1.02,
        "keyframes": [
            {
                "at_ms": 0,
                "sky_top": [0.14, 0.20, 0.46],
                "sky_horizon": [1.0, 0.48, 0.18],
                "ground_color": [0.26, 0.11, 0.075],
                "sun_direction": [0.62, 0.34, 0.32],
                "sun_color": [1.0, 0.62, 0.32],
                "sun_intensity": 4.8,
                "ambient_intensity": 0.42,
                "fog_color": [0.88, 0.44, 0.24],
                "fog_density": 0.0012,
                "exposure": 1.02,
                "easing": "linear",
            },
            {
                "at_ms": 9000,
                "sky_top": [0.12, 0.16, 0.40],
                "sky_horizon": [0.95, 0.40, 0.16],
                "ground_color": [0.24, 0.10, 0.07],
                "sun_direction": [0.74, 0.20, 0.28],
                "sun_color": [1.0, 0.50, 0.24],
                "sun_intensity": 4.2,
                "ambient_intensity": 0.38,
                "fog_color": [0.82, 0.38, 0.21],
                "fog_density": 0.0014,
                "exposure": 1.04,
                "easing": "linear",
            },
            {
                "at_ms": 17000,
                "sky_top": [0.075, 0.095, 0.28],
                "sky_horizon": [0.85, 0.28, 0.16],
                "ground_color": [0.17, 0.075, 0.07],
                "sun_direction": [0.82, 0.08, 0.20],
                "sun_color": [1.0, 0.34, 0.16],
                "sun_intensity": 2.8,
                "ambient_intensity": 0.34,
                "fog_color": [0.72, 0.30, 0.22],
                "fog_density": 0.0018,
                "exposure": 1.10,
                "easing": "linear",
            },
            {
                "at_ms": 20500,
                "sky_top": [0.055, 0.075, 0.23],
                "sky_horizon": [0.48, 0.23, 0.32],
                "ground_color": [0.12, 0.08, 0.11],
                "sun_direction": [0.86, 0.025, 0.16],
                "sun_color": [0.78, 0.32, 0.30],
                "sun_intensity": 1.35,
                "ambient_intensity": 0.54,
                "fog_color": [0.36, 0.23, 0.31],
                "fog_density": 0.0019,
                "exposure": 1.22,
                "easing": "linear",
            },
            {
                "at_ms": 23500,
                "sky_top": [0.038, 0.058, 0.18],
                "sky_horizon": [0.13, 0.26, 0.39],
                "ground_color": [0.075, 0.125, 0.15],
                "sun_direction": [0.88, -0.02, 0.12],
                "sun_color": [0.48, 0.40, 0.50],
                "sun_intensity": 0.55,
                "ambient_intensity": 0.78,
                "fog_color": [0.08, 0.16, 0.22],
                "fog_density": 0.0020,
                "exposure": 1.40,
                "easing": "linear",
            },
            {
                "at_ms": 30000,
                "sky_top": [0.026, 0.042, 0.14],
                "sky_horizon": [0.105, 0.21, 0.34],
                "ground_color": [0.062, 0.108, 0.138],
                "sun_direction": [0.88, -0.04, 0.10],
                "sun_color": [0.38, 0.36, 0.52],
                "sun_intensity": 0.40,
                "ambient_intensity": 0.72,
                "fog_color": [0.065, 0.13, 0.19],
                "fog_density": 0.0021,
                "exposure": 1.38,
                "easing": "linear",
            },
        ],
    }

    scene = {
        "format": "or.scene3d/1",
        "name": "Crystal Expedition — Dusk on the Red Canyon",
        "width": WIDTH,
        "height": HEIGHT,
        "fps": FPS,
        "duration_ms": DURATION_MS,
        "camera": {
            "fov_degrees": 50.0,
            "near": 0.1,
            "far": 400.0,
            "projection": "perspective",
            "ortho_height": 20.0,
            "keyframes": [
                {
                    "at_ms": 0,
                    "position": [8.0, 3.2, 10.5],
                    "target": [0.0, 1.0, 0.0],
                    "fov_degrees": 50.0,
                    "easing": "linear",
                }
            ],
        },
        "environment": environment,
        "objects": [
            obj("environment", kind="group", children=environment_children, role="environment"),
            stars_obj,
            planet,
            crystal,
            glow_inner,
            glow_outer,
            light_pool,
            *shard_objects,
            rover,
        ],
    }
    return scene


def main():
    scene = build_scene()
    SCENE.write_text(json.dumps(scene, separators=(",", ":")))
    print(f"wrote {SCENE} ({SCENE.stat().st_size / 1024:.1f} KiB), {len(scene['objects'])} top-level objects")


if __name__ == "__main__":
    main()
