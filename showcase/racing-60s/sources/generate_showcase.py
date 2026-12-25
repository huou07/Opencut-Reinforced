#!/usr/bin/env python3
"""Generate the 60-second racing showcase scene and derived CC0 car asset.

The generated files are the editable authoring source for the OR project:
  racing60.or3d                 native or.scene3d/1 scene (60 s, 1080p, 30 fps)
  rally_coupe_lampiao.glb       CC0 rally car + wheel spin/steer animation
The original download is preserved untouched as
rally_coupe_lampiao_original.glb.
"""
from __future__ import annotations

import json
import math
import random
import struct
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCENE_PATH = HERE / "racing60.or3d"
MANIFEST_PATH = HERE / "racing60.manifest.json"
ORIGINAL_GLB = HERE / "rally_coupe_lampiao_original.glb"
DERIVED_GLB = HERE / "rally_coupe_lampiao.glb"

DURATION_MS = 60_000
FPS = 30
WIDTH = 1920
HEIGHT = 1080
START_TIME = 7.0
FINISH_TIME = 54.5
TRACK_SCALE = 0.72
ROAD_HALF_WIDTH = 6.0
LANE_OFFSET = 1.75
WHEEL_RADIUS_BLUE = 0.32
WHEEL_RADIUS_YELLOW = 0.30
WHEELBASE_BLUE = 2.70
WHEELBASE_YELLOW = 2.42

# Waypoints are (x, z); first and last are spline phantoms.
WAYPOINTS_RAW = [
    (0, -60), (0, 0), (0, 70), (0, 140),
    (22, 212), (84, 262), (165, 274), (238, 314),
    (280, 398), (266, 488), (204, 556), (122, 590),
    (48, 640), (8, 720), (28, 810), (98, 876),
    (192, 902), (272, 962), (310, 1050), (284, 1138),
    (210, 1198), (122, 1234), (58, 1298), (18, 1382),
    (0, 1468), (0, 1565), (0, 1780), (0, 1880),
]


def r(v, n=4):
    return round(float(v), n)


def rv(values, n=4):
    return [r(v, n) for v in values]


def add3(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub3(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def scale3(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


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


def clamp(value, low, high):
    return max(low, min(high, value))


def smoothstep(value):
    value = clamp(value, 0.0, 1.0)
    return value * value * (3.0 - 2.0 * value)


def deg(value):
    return value * 180.0 / math.pi


class MeshBuilder:
    def __init__(self):
        self.vertices: list[list[float]] = []
        self.normals: list[list[float]] = []
        self.indices: list[int] = []

    def add_quad(self, p0, p1, p2, p3, normal, double_sided=False):
        points = [p0, p1, p2, p3]
        face = cross3(sub3(p1, p0), sub3(p2, p0))
        if dot3(face, normal) < 0.0:
            points = [p0, p3, p2, p1]
        base = len(self.vertices)
        for point in points:
            self.vertices.append([r(point[0]), r(point[1]), r(point[2])])
            self.normals.append([r(normal[0], 5), r(normal[1], 5), r(normal[2], 5)])
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3])
        if double_sided:
            for point in points:
                self.vertices.append([r(point[0]), r(point[1]), r(point[2])])
                self.normals.append([r(-normal[0], 5), r(-normal[1], 5), r(-normal[2], 5)])
            base = len(self.vertices) - 4
            self.indices.extend([base, base + 2, base + 1, base, base + 3, base + 2])

    def add_tri(self, p0, p1, p2, normal):
        points = [p0, p1, p2]
        face = cross3(sub3(p1, p0), sub3(p2, p0))
        if dot3(face, normal) < 0.0:
            points = [p0, p2, p1]
        base = len(self.vertices)
        for point in points:
            self.vertices.append([r(point[0]), r(point[1]), r(point[2])])
            self.normals.append([r(normal[0], 5), r(normal[1], 5), r(normal[2], 5)])
        self.indices.extend([base, base + 1, base + 2])

    def add_box(self, center, size, yaw=0.0, normal_override=None):
        cx, cy, cz = center
        hx, hy, hz = size[0] / 2.0, size[1] / 2.0, size[2] / 2.0
        cos_y = math.cos(yaw)
        sin_y = math.sin(yaw)

        def world(x, y, z):
            rx = x * cos_y + z * sin_y
            rz = -x * sin_y + z * cos_y
            return (cx + rx, cy + y, cz + rz)

        def rot_normal(n):
            if normal_override is not None:
                return normal_override
            nx, ny, nz = n
            return (nx * cos_y + nz * sin_y, ny, -nx * sin_y + nz * cos_y)

        faces = [
            # +Z
            ([(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)], (0, 0, 1)),
            # -Z
            ([(hx, -hy, -hz), (-hx, -hy, -hz), (-hx, hy, -hz), (hx, hy, -hz)], (0, 0, -1)),
            # +X
            ([(hx, -hy, hz), (hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz)], (1, 0, 0)),
            # -X
            ([(-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz), (-hx, hy, -hz)], (-1, 0, 0)),
            # +Y
            ([(-hx, hy, hz), (hx, hy, hz), (hx, hy, -hz), (-hx, hy, -hz)], (0, 1, 0)),
            # -Y
            ([(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)], (0, -1, 0)),
        ]
        for local_points, normal in faces:
            pts = [world(*p) for p in local_points]
            self.add_quad(pts[0], pts[1], pts[2], pts[3], rot_normal(normal))

    def add_cone(self, base_center, radius, height, sides=6, yaw=0.0):
        bx, by, bz = base_center
        apex = (bx, by + height, bz)
        points = []
        for i in range(sides):
            angle = 2.0 * math.pi * i / sides + yaw
            points.append((bx + math.cos(angle) * radius, by, bz + math.sin(angle) * radius))
        # side triangles with flat outward normals
        for i in range(sides):
            p0 = points[i]
            p1 = points[(i + 1) % sides]
            normal = norm3(cross3(sub3(p1, p0), sub3(apex, p0)))
            if dot3(normal, (p0[0] - bx, 0.0, p0[2] - bz)) < 0:
                normal = (-normal[0], -normal[1], -normal[2])
            self.add_tri(p0, p1, apex, normal)
        # base cap
        center = (bx, by, bz)
        for i in range(sides):
            p0 = points[i]
            p1 = points[(i + 1) % sides]
            self.add_tri(center, p0, p1, (0, -1, 0))

    def add_cylinder_y(self, base_center, radius, height, sides=6):
        bx, by, bz = base_center
        bottom = []
        top = []
        for i in range(sides):
            angle = 2.0 * math.pi * i / sides
            x = bx + math.cos(angle) * radius
            z = bz + math.sin(angle) * radius
            bottom.append((x, by, z))
            top.append((x, by + height, z))
        for i in range(sides):
            p0 = bottom[i]
            p1 = bottom[(i + 1) % sides]
            p2 = top[(i + 1) % sides]
            p3 = top[i]
            normal = norm3((p0[0] - bx, 0.0, p0[2] - bz))
            self.add_quad(p0, p1, p2, p3, normal)
        center_top = (bx, by + height, bz)
        for i in range(sides):
            self.add_tri(center_top, top[i], top[(i + 1) % sides], (0, 1, 0))

    def geometry(self):
        return {
            "type": "mesh",
            "vertices": self.vertices,
            "normals": self.normals,
            "indices": self.indices,
        }


class Track:
    def __init__(self):
        waypoints = [(x * TRACK_SCALE, z * TRACK_SCALE) for x, z in WAYPOINTS_RAW]

        def catmull(p0, p1, p2, p3, t):
            t2 = t * t
            t3 = t2 * t
            return tuple(
                0.5
                * (
                    2 * p1[i]
                    + (-p0[i] + p2[i]) * t
                    + (2 * p0[i] - 5 * p1[i] + 4 * p2[i] - p3[i]) * t2
                    + (-p0[i] + 3 * p1[i] - 3 * p2[i] + p3[i]) * t3
                )
                for i in range(2)
            )

        samples = []
        for i in range(1, len(waypoints) - 2):
            p0, p1, p2, p3 = waypoints[i - 1], waypoints[i], waypoints[i + 1], waypoints[i + 2]
            for k in range(80):
                samples.append(catmull(p0, p1, p2, p3, k / 80.0))
        samples.append(waypoints[-2])
        self.samples = samples
        self.cumulative = [0.0]
        for i in range(1, len(samples)):
            self.cumulative.append(
                self.cumulative[-1]
                + math.hypot(samples[i][0] - samples[i - 1][0], samples[i][1] - samples[i - 1][1])
            )
        self.length = self.cumulative[-1]
        self.ds = 0.5
        self.count = int(self.length / self.ds) + 1
        self.points = [self._interp_raw(i * self.ds) for i in range(self.count)]
        self.tangents = []
        for i in range(self.count):
            a = self.points[max(0, i - 2)]
            b = self.points[min(self.count - 1, i + 2)]
            dx = b[0] - a[0]
            dz = b[1] - a[1]
            length = math.hypot(dx, dz) or 1.0
            self.tangents.append((dx / length, dz / length))
        self.headings = [math.atan2(t[0], t[1]) for t in self.tangents]
        curvature = []
        for i in range(self.count):
            lo = max(0, i - 6)
            hi = min(self.count - 1, i + 6)
            delta = self.headings[hi] - self.headings[lo]
            while delta > math.pi:
                delta -= 2.0 * math.pi
            while delta < -math.pi:
                delta += 2.0 * math.pi
            curvature.append(delta / ((hi - lo) * self.ds + 1e-9))
        for _ in range(8):
            smoothed = []
            for i in range(self.count):
                lo = max(0, i - 3)
                hi = min(self.count, i + 4)
                smoothed.append(sum(curvature[lo:hi]) / len(curvature[lo:hi]))
            curvature = smoothed
        self.curvature = curvature

    def _interp_raw(self, s):
        s = clamp(s, 0.0, self.length)
        lo, hi = 0, len(self.cumulative) - 1
        while lo + 1 < hi:
            mid = (lo + hi) // 2
            if self.cumulative[mid] <= s:
                lo = mid
            else:
                hi = mid
        t = (s - self.cumulative[lo]) / max(1e-9, self.cumulative[hi] - self.cumulative[lo])
        return (
            self.samples[lo][0] + (self.samples[hi][0] - self.samples[lo][0]) * t,
            self.samples[lo][1] + (self.samples[hi][1] - self.samples[lo][1]) * t,
        )

    def point(self, s):
        s = clamp(s, 0.0, self.length)
        index = clamp(s / self.ds, 0.0, self.count - 1.001)
        lo = int(index)
        t = index - lo
        hi = min(self.count - 1, lo + 1)
        return (
            self.points[lo][0] + (self.points[hi][0] - self.points[lo][0]) * t,
            self.points[lo][1] + (self.points[hi][1] - self.points[lo][1]) * t,
        )

    def tangent(self, s):
        s = clamp(s, 0.0, self.length)
        index = clamp(s / self.ds, 0.0, self.count - 1.001)
        lo = int(index)
        t = index - lo
        hi = min(self.count - 1, lo + 1)
        tx = self.tangents[lo][0] + (self.tangents[hi][0] - self.tangents[lo][0]) * t
        tz = self.tangents[lo][1] + (self.tangents[hi][1] - self.tangents[lo][1]) * t
        length = math.hypot(tx, tz) or 1.0
        return (tx / length, tz / length)

    def normal(self, s):
        tx, tz = self.tangent(s)
        # left normal for a +Z-forward car (left is +X when heading +Z)
        return (tz, -tx)

    def curvature_at(self, s):
        s = clamp(s, 0.0, self.length)
        index = clamp(s / self.ds, 0.0, self.count - 1.001)
        lo = int(index)
        t = index - lo
        hi = min(self.count - 1, lo + 1)
        return self.curvature[lo] + (self.curvature[hi] - self.curvature[lo]) * t

    def world(self, s, lateral=0.0, y=0.0):
        px, pz = self.point(s)
        nx, nz = self.normal(s)
        return (px + nx * lateral, y, pz + nz * lateral)

    def yaw(self, s):
        tx, tz = self.tangent(s)
        return deg(math.atan2(tx, tz))


class RaceTiming:
    def __init__(self, track: Track):
        self.track = track
        ds = track.ds
        n = track.count
        v_top = 42.0
        a_lat = 8.5
        a_acc = 7.0
        a_brake = 11.0
        v = []
        for k in track.curvature:
            v.append(max(10.0, min(v_top, math.sqrt(a_lat / max(abs(k), 1e-4)))))
        v[0] = 0.0
        for i in range(1, n):
            v[i] = min(v[i], math.sqrt(v[i - 1] ** 2 + 2.0 * a_acc * ds))
        for i in range(n - 2, -1, -1):
            v[i] = min(v[i], math.sqrt(v[i + 1] ** 2 + 2.0 * a_brake * ds))
        time = [0.0] * n
        for i in range(1, n):
            v0, v1 = v[i - 1], v[i]
            if v0 + v1 > 1e-4:
                time[i] = time[i - 1] + 2.0 * ds / (v0 + v1)
            else:
                time[i] = time[i - 1] + math.sqrt(2.0 * ds / a_acc)
        self.finish_s = track.length - 120.0
        finish_index_float = self.finish_s / ds
        finish_index = min(n - 2, int(finish_index_float))
        finish_frac = finish_index_float - finish_index
        raw_time = time[finish_index] + (
            time[min(n - 1, finish_index + 1)] - time[finish_index]
        ) * finish_frac
        self.travel = FINISH_TIME - START_TIME
        self.speed_scale = raw_time / self.travel
        self.speed = [value * self.speed_scale for value in v]
        self.time_at_s = [value / self.speed_scale for value in time]
        self.time_at_s[-1] = self.time_at_s[finish_index] + max(
            0.0, (track.length - self.finish_s)
        ) / max(1.0, self.speed[finish_index])
        self.v_finish = self.speed[finish_index]
        self.decel = 30.0
        self.stop_time = FINISH_TIME + self.v_finish / self.decel
        self.stop_s = self.finish_s + self.v_finish * self.v_finish / (2.0 * self.decel)

    def speed_at_s(self, s):
        index = clamp(s / self.track.ds, 0.0, self.track.count - 1.001)
        lo = int(index)
        t = index - lo
        hi = min(self.track.count - 1, lo + 1)
        return self.speed[lo] + (self.speed[hi] - self.speed[lo]) * t

    def s_at_time(self, t):
        if t <= START_TIME:
            return 0.0
        if t <= FINISH_TIME:
            target = t - START_TIME
            time = self.time_at_s
            lo, hi = 0, len(time) - 1
            while lo + 1 < hi:
                mid = (lo + hi) // 2
                if time[mid] <= target:
                    lo = mid
                else:
                    hi = mid
            span = max(1e-9, time[hi] - time[lo])
            frac = clamp((target - time[lo]) / span, 0.0, 1.0)
            return (lo + frac) * self.track.ds
        dt = min(t - FINISH_TIME, self.v_finish / self.decel)
        return self.finish_s + self.v_finish * dt - 0.5 * self.decel * dt * dt

    def base_speed_at_time(self, t):
        if t <= START_TIME or t >= self.stop_time:
            return 0.0
        if t <= FINISH_TIME:
            return self.speed_at_s(self.s_at_time(t))
        return max(0.0, self.v_finish - self.decel * (t - FINISH_TIME))

    def base_s_at_time(self, t):
        return self.s_at_time(t)

    def progress(self, who, t):
        base = self.base_s_at_time(t)
        if t <= START_TIME or t >= FINISH_TIME:
            return base
        u = (t - START_TIME) / self.travel
        delta = 3.2 * (math.sin(math.pi * u) ** 2)
        return base + delta if who == "blue" else max(0.0, base - delta)

    def velocity(self, who, t):
        base = self.base_speed_at_time(t)
        if t <= START_TIME or t >= FINISH_TIME:
            return base
        u = (t - START_TIME) / self.travel
        slope = 3.2 * 2.0 * math.sin(math.pi * u) * math.cos(math.pi * u) * math.pi / self.travel
        return base + slope if who == "blue" else base - slope


TRACK = Track()
TIMING = RaceTiming(TRACK)


def car_pose(who, t):
    s = TIMING.progress(who, t)
    tx, tz = TRACK.tangent(s)
    nx, nz = TRACK.normal(s)
    lane = LANE_OFFSET if who == "blue" else -LANE_OFFSET
    px, pz = TRACK.point(s)
    x = px + nx * lane
    z = pz + nz * lane
    yaw = deg(math.atan2(tx, tz))
    return {
        "s": s,
        "x": x,
        "y": 0.0,
        "z": z,
        "tx": tx,
        "tz": tz,
        "nx": nx,
        "nz": nz,
        "yaw": yaw,
        "curvature": TRACK.curvature_at(s),
    }


def key_ms(t):
    return int(round(t * 1000.0))


def rotation_object_animation(obj, times, rotation_fn, position_fn=None, scale_fn=None):
    keyframes = []
    for t in times:
        frame = {"at_ms": key_ms(t), "easing": "linear"}
        rotation = rotation_fn(t)
        if rotation is not None:
            frame["rotation"] = rv(rotation, 3)
        if position_fn is not None:
            frame["position"] = rv(position_fn(t), 4)
        if scale_fn is not None:
            frame["scale"] = rv(scale_fn(t), 4)
        keyframes.append(frame)
    obj["animation"] = {"keyframes": keyframes}


def material(color, metallic=0.0, roughness=0.5, **extra):
    result = {
        "base_color": rv(color),
        "metallic": r(metallic),
        "roughness": r(roughness),
    }
    result.update(extra)
    return result


def object_dict(
    obj_id,
    kind,
    *,
    geometry=None,
    material_=None,
    position=None,
    rotation=None,
    scale=None,
    color=None,
    metallic=None,
    roughness=None,
    model=None,
    children=None,
    role=None,
    source=None,
    visible=True,
):
    obj = {"id": obj_id, "kind": kind}
    if model is not None:
        obj["model"] = model
    transform = {}
    if position is not None:
        transform["position"] = rv(position, 4)
    if rotation is not None:
        transform["rotation"] = rv(rotation, 3)
    if scale is not None:
        transform["scale"] = rv(scale, 4)
    if transform:
        obj["transform"] = transform
    if geometry is not None:
        obj["geometry"] = geometry
    if material_ is not None:
        obj["material"] = material_
    if color is not None:
        obj["color"] = rv(color)
    if metallic is not None:
        obj["metallic"] = r(metallic)
    if roughness is not None:
        obj["roughness"] = r(roughness)
    if children:
        obj["children"] = children
    if role is not None:
        obj["role"] = role
    if source is not None:
        obj["source"] = source
    if not visible:
        obj["visible"] = False
    return obj


# ---------------------------------------------------------------------------
# Mesh generation helpers for the environment
# ---------------------------------------------------------------------------

def add_ribbon(builder: MeshBuilder, lat_center, width, y, s0=0.0, s1=None, step=2.0):
    if s1 is None:
        s1 = TRACK.length
    s = s0
    while s < s1 - 1e-6:
        s2 = min(s + step, s1)
        p0 = TRACK.point(s)
        n0 = TRACK.normal(s)
        p1 = TRACK.point(s2)
        n1 = TRACK.normal(s2)
        lat_left = lat_center + width / 2.0
        lat_right = lat_center - width / 2.0
        l0 = (p0[0] + n0[0] * lat_left, y, p0[1] + n0[1] * lat_left)
        r0 = (p0[0] + n0[0] * lat_right, y, p0[1] + n0[1] * lat_right)
        l1 = (p1[0] + n1[0] * lat_left, y, p1[1] + n1[1] * lat_left)
        r1 = (p1[0] + n1[0] * lat_right, y, p1[1] + n1[1] * lat_right)
        builder.add_quad(l0, r0, r1, l1, (0.0, 1.0, 0.0))
        s = s2


def add_dash_strip(builder, lat, width, y, s_start, length):
    p0 = TRACK.point(s_start)
    p1 = TRACK.point(s_start + length)
    n0 = TRACK.normal(s_start)
    n1 = TRACK.normal(s_start + length)
    l0 = (p0[0] + n0[0] * (lat + width / 2), y, p0[1] + n0[1] * (lat + width / 2))
    r0 = (p0[0] + n0[0] * (lat - width / 2), y, p0[1] + n0[1] * (lat - width / 2))
    l1 = (p1[0] + n1[0] * (lat + width / 2), y, p1[1] + n1[1] * (lat + width / 2))
    r1 = (p1[0] + n1[0] * (lat - width / 2), y, p1[1] + n1[1] * (lat - width / 2))
    builder.add_quad(l0, r0, r1, l1, (0.0, 1.0, 0.0))


def add_vertical_wall(builder: MeshBuilder, lat, y0, y1, s0=0.0, s1=None, step=2.0):
    if s1 is None:
        s1 = TRACK.length
    s = s0
    while s < s1 - 1e-6:
        s2 = min(s + step, s1)
        p0 = TRACK.point(s)
        n0 = TRACK.normal(s)
        p1 = TRACK.point(s2)
        n1 = TRACK.normal(s2)
        b0 = (p0[0] + n0[0] * lat, y0, p0[1] + n0[1] * lat)
        t0 = (b0[0], y1, b0[2])
        b1 = (p1[0] + n1[0] * lat, y0, p1[1] + n1[1] * lat)
        t1 = (b1[0], y1, b1[2])
        normal_in = (-n0[0], 0.0, -n0[1]) if lat > 0 else (n0[0], 0.0, n0[1])
        builder.add_quad(b0, b1, t1, t0, normal_in)
        builder.add_quad(b0, b1, t1, t0, (-normal_in[0], 0.0, -normal_in[2]))
        s = s2


def add_vertical_panel(builder: MeshBuilder, s_center, length, lat, y0, y1):
    s0 = max(0.0, s_center - length / 2.0)
    s1 = min(TRACK.length, s_center + length / 2.0)
    p0 = TRACK.point(s0)
    p1 = TRACK.point(s1)
    n0 = TRACK.normal(s0)
    n1 = TRACK.normal(s1)
    b0 = (p0[0] + n0[0] * lat, y0, p0[1] + n0[1] * lat)
    t0 = (b0[0], y1, b0[2])
    b1 = (p1[0] + n1[0] * lat, y0, p1[1] + n1[1] * lat)
    t1 = (b1[0], y1, b1[2])
    normal = (-n0[0], 0.0, -n0[1]) if lat > 0 else (n0[0], 0.0, n0[1])
    builder.add_quad(b0, b1, t1, t0, normal, double_sided=True)


def build_track_environment():
    builders = {}

    def builder(name):
        if name not in builders:
            builders[name] = MeshBuilder()
        return builders[name]

    # Ground plane far below the track surface.
    ground = builder("ground")
    ground.add_quad(
        (-420, -0.14, -260),
        (420, -0.14, -260),
        (420, -0.14, 1650),
        (-420, -0.14, 1650),
        (0, 1, 0),
    )

    # Gravel run-off shoulders (both sides).
    gravel = builder("gravel")
    add_ribbon(gravel, ROAD_HALF_WIDTH + 1.0, 2.0, -0.02)
    add_ribbon(gravel, -(ROAD_HALF_WIDTH + 1.0), 2.0, -0.02)

    # Asphalt road ribbon and lane markings.
    road = builder("road")
    add_ribbon(road, 0.0, ROAD_HALF_WIDTH * 2.0, 0.0, step=1.5)
    lines = builder("lines")
    add_ribbon(lines, ROAD_HALF_WIDTH - 0.32, 0.16, 0.018, step=1.5)
    add_ribbon(lines, -(ROAD_HALF_WIDTH - 0.32), 0.16, 0.018, step=1.5)
    s = 6.0
    while s < TRACK.length - 6.0:
        if not (TRACK.length - 120.0 - 4 < s < TRACK.length - 120.0 + 4):
            add_dash_strip(lines, 0.0, 0.16, 0.02, s, 3.2)
        s += 9.0

    # Barriers and top rails (both sides).
    barrier = builder("barrier")
    add_vertical_wall(barrier, ROAD_HALF_WIDTH + 2.3, 0.0, 0.78)
    add_vertical_wall(barrier, -(ROAD_HALF_WIDTH + 2.3), 0.0, 0.78)
    rail = builder("rail")
    add_ribbon(rail, ROAD_HALF_WIDTH + 2.3, 0.16, 0.81, step=2.0)
    add_ribbon(rail, -(ROAD_HALF_WIDTH + 2.3), 0.16, 0.81, step=2.0)

    # Coloured sponsor panels along the barriers.
    palette = {
        "sponsor_red": (0.72, 0.06, 0.04),
        "sponsor_white": (0.88, 0.88, 0.86),
        "sponsor_blue": (0.04, 0.20, 0.62),
        "sponsor_yellow": (0.90, 0.62, 0.05),
        "sponsor_teal": (0.03, 0.45, 0.43),
        "sponsor_orange": (0.88, 0.28, 0.04),
    }
    panel_colors = list(palette.keys())
    index = 0
    for s_pos in range(28, int(TRACK.length - 24), 42):
        side = 1 if (index % 2 == 0) else -1
        lat = side * (ROAD_HALF_WIDTH + 2.75)
        add_vertical_panel(
            builder(panel_colors[index % len(panel_colors)]),
            s_pos,
            9.5,
            lat,
            0.95,
            1.72,
        )
        index += 1

    # Start and finish checkered lines.
    start_s = 3.0
    finish_s = TIMING.finish_s
    for line_s, prefix in [(start_s, "start"), (finish_s, "finish")]:
        white = builder(f"{prefix}_check_white")
        dark = builder(f"{prefix}_check_dark")
        cols = 12
        rows = 2
        width = ROAD_HALF_WIDTH * 2.0
        cell_w = width / cols
        cell_l = 0.85
        for row in range(rows):
            for col in range(cols):
                s0 = line_s - cell_l + row * cell_l
                s1 = s0 + cell_l
                lat0 = -ROAD_HALF_WIDTH + col * cell_w
                lat1 = lat0 + cell_w
                p0 = TRACK.point(s0)
                n0 = TRACK.normal(s0)
                p1 = TRACK.point(s1)
                n1 = TRACK.normal(s1)
                y = 0.032
                q = [
                    (p0[0] + n0[0] * lat0, y, p0[1] + n0[1] * lat0),
                    (p0[0] + n0[0] * lat1, y, p0[1] + n0[1] * lat1),
                    (p1[0] + n1[0] * lat1, y, p1[1] + n1[1] * lat1),
                    (p1[0] + n1[0] * lat0, y, p1[1] + n1[1] * lat0),
                ]
                target = white if (row + col) % 2 == 0 else dark
                target.add_quad(q[0], q[1], q[2], q[3], (0, 1, 0))

    # Mountains around the circuit.
    mountains = builder("mountains")
    mountain_specs = [
        (-260, 280, 180, 120), (-330, 760, 220, 150), (-250, 1200, 190, 130),
        (310, 980, 230, 160), (370, 520, 180, 110), (300, 60, 150, 90),
        (90, 1560, 280, 180), (-160, 1520, 230, 145), (430, 1360, 240, 170),
        (-420, 420, 200, 130),
    ]
    for x, z, radius, height in mountain_specs:
        mountains.add_cone((x, -0.15, z), radius, height, sides=9, yaw=0.3)
    hills = builder("hills")
    for x, z, radius, height in [
        (-120, 360, 70, 22), (150, 520, 80, 28), (-160, 880, 90, 30),
        (180, 1120, 75, 25), (-120, 1240, 85, 24), (170, 210, 60, 18),
    ]:
        hills.add_cone((x, -0.14, z), radius, height, sides=8, yaw=0.2)

    # Trees: two foliage tones and trunks, merged into low-draw meshes.
    foliage_dark = builder("foliage_dark")
    foliage_light = builder("foliage_light")
    trunks = builder("trunks")
    rng = random.Random(17)
    finish_z = TRACK.point(TIMING.finish_s)[1]
    for s_pos in range(16, int(TRACK.length - 18), 11):
        for side in (-1, 1):
            if rng.random() < 0.32:
                continue
            px, pz = TRACK.point(s_pos)
            nx, nz = TRACK.normal(s_pos)
            offset = side * rng.uniform(15.0, 46.0)
            x = px + nx * offset + rng.uniform(-3, 3)
            z = pz + nz * offset + rng.uniform(-3, 3)
            # keep grandstands and the finish podium clear
            if side < 0:
                if (-14 < z < 42) or (finish_z - 28 < z < finish_z + 42):
                    if abs(x) < 36:
                        continue
            if side > 0 and finish_z - 12 < z < finish_z + 10 and abs(x) < 18:
                continue
            height = rng.uniform(5.5, 10.5)
            radius = rng.uniform(1.8, 3.0)
            trunk_h = height * 0.28
            trunks.add_cylinder_y((x, -0.1, z), radius * 0.16, trunk_h + 0.1, sides=5)
            target = foliage_dark if rng.random() < 0.55 else foliage_light
            target.add_cone((x, -0.1 + trunk_h, z), radius, height * 0.46, sides=6, yaw=rng.random())
            target.add_cone(
                (x, -0.1 + trunk_h + height * 0.36, z),
                radius * 0.72,
                height * 0.42,
                sides=6,
                yaw=rng.random(),
            )

    # Grandstands at start and finish (right side, outside the barrier).
    concrete = builder("grandstand")
    seats_start = builder("seats_start")
    seats_finish = builder("seats_finish")
    roof = builder("grandstand_roof")
    for center_z, seat_builder in [(15.0, seats_start), (finish_z + 8.0, seats_finish)]:
        for row in range(6):
            height = 0.55 + row * 0.55
            x_center = -16.2 - row * 1.35
            concrete.add_box(
                (x_center, height / 2.0 - 0.05, center_z),
                (1.35, height + 0.1, 44.0),
            )
            seat_builder.add_box(
                (x_center, height + 0.06, center_z),
                (1.05, 0.12, 43.2),
            )
        # roof canopy and rear wall
        roof.add_box((-20.0, 5.6, center_z), (9.2, 0.25, 45.0))
        concrete.add_box((-24.1, 2.7, center_z), (0.35, 5.4, 44.0))
        for post_z_off in (-20.5, 20.5):
            concrete.add_box(
                (-24.0, 2.7, center_z + post_z_off), (0.35, 5.4, 0.35)
            )
        # front advertising wall
        concrete.add_box((-15.7, 0.75, center_z), (0.22, 1.5, 44.0))

    # Start/finish gantry boxes are scene objects below; stage podium for stickman.
    platform_center = TRACK.world(TIMING.finish_s - 3.0, 10.3, 0.08)
    return builders, platform_center


# ---------------------------------------------------------------------------
# Blue assistant-authored car
# ---------------------------------------------------------------------------

def build_blue_car_geometry():
    blue_body = material((0.025, 0.16, 0.72), 0.78, 0.20)
    blue_accent = material((0.015, 0.08, 0.36), 0.65, 0.28)
    glass = material(
        (0.025, 0.040, 0.060),
        0.0,
        0.32,
        alpha=0.94,
        alpha_mode="blend",
        double_sided=True,
        unlit=True,
    )
    dark_trim = material((0.012, 0.014, 0.018), 0.25, 0.55)
    silver = material((0.62, 0.65, 0.70), 0.92, 0.22)
    tire_mat = material((0.012, 0.012, 0.014), 0.0, 0.86)
    headlight = material(
        (1.0, 0.94, 0.80), 0.10, 0.15, emissive=[1.0, 0.92, 0.74], emissive_strength=6.0
    )
    taillight = material(
        (0.72, 0.03, 0.02), 0.10, 0.22, emissive=[1.0, 0.06, 0.03], emissive_strength=5.0
    )
    marker = material(
        (0.95, 0.42, 0.03), 0.25, 0.35, emissive=[0.6, 0.18, 0.01], emissive_strength=1.5
    )

    # Body shell: lofted rounded cross-sections along Z (front is +Z).
    stations = [
        # z, half_width, bottom, top, shoulder_roundness
        (-2.28, 0.66, 0.40, 0.70),
        (-2.05, 0.82, 0.29, 0.83),
        (-1.35, 0.87, 0.24, 0.79),
        (-0.55, 0.90, 0.23, 0.79),
        (0.18, 0.90, 0.23, 0.75),
        (0.85, 0.86, 0.24, 0.66),
        (1.55, 0.78, 0.26, 0.55),
        (2.15, 0.64, 0.30, 0.45),
        (2.30, 0.48, 0.35, 0.42),
    ]
    rings = []
    for z, hw, bottom, top in stations:
        mid = bottom + (top - bottom) * 0.48
        ring = [
            (-hw * 0.72, bottom, z),
            (hw * 0.72, bottom, z),
            (hw, bottom + 0.09, z),
            (hw, mid + 0.08, z),
            (hw * 0.82, top - 0.03, z),
            (hw * 0.48, top, z),
            (-hw * 0.48, top, z),
            (-hw * 0.82, top - 0.03, z),
            (-hw, mid + 0.08, z),
            (-hw, bottom + 0.09, z),
        ]
        rings.append(ring)
    vertices = []
    indices = []
    for ring in rings:
        base = len(vertices)
        vertices.extend(ring)
        count = len(ring)
        for i in range(count):
            indices.extend([base + i, base + (i + 1) % count])
    # connect stations with oriented triangles
    body_mesh = MeshBuilder()
    ring_count = len(stations)
    ring_size = 10
    for station_index in range(ring_count - 1):
        r0 = rings[station_index]
        r1 = rings[station_index + 1]
        for i in range(ring_size):
            j = (i + 1) % ring_size
            p00, p01 = r0[i], r0[j]
            p10, p11 = r1[i], r1[j]
            # outward normal from ring centroid
            cx = 0.0
            cy = (r0[i][1] + r1[i][1]) * 0.5
            cz = (r0[i][2] + r1[i][2]) * 0.5
            normal = norm3((p00[0] + p10[0] - 2 * cx, p00[1] + p10[1] - 2 * cy, 0.0))
            if abs(normal[0]) + abs(normal[1]) < 0.1:
                normal = (0, 0, 1 if station_index > 4 else -1)
            body_mesh.add_quad(p00, p10, p11, p01, normal)
    # close rear/front with centre fans
    for end_index, normal in [(0, (0, 0, -1)), (ring_count - 1, (0, 0, 1))]:
        ring = rings[end_index]
        center = (
            0.0,
            sum(p[1] for p in ring) / len(ring),
            ring[0][2],
        )
        for i in range(ring_size):
            body_mesh.add_tri(center, ring[i], ring[(i + 1) % ring_size], normal)

    # Cabin / greenhouse (dark glass canopy), roof panel and pillars.
    cabin_stations = [
        (-1.35, 0.62, 0.79, 0.82),
        (-0.88, 0.70, 0.80, 1.22),
        (0.08, 0.68, 0.79, 1.26),
        (0.62, 0.58, 0.77, 1.03),
        (0.98, 0.46, 0.73, 0.79),
    ]
    cabin_rings = []
    for z, hw, bottom, top in cabin_stations:
        cabin_rings.append(
            [
                (-hw * 0.92, bottom, z),
                (hw * 0.92, bottom, z),
                (hw * 0.86, bottom + (top - bottom) * 0.5, z),
                (hw * 0.66, top, z),
                (-hw * 0.66, top, z),
                (-hw * 0.86, bottom + (top - bottom) * 0.5, z),
            ]
        )
    glass_mesh = MeshBuilder()
    crs = len(cabin_stations)
    rsize = 6
    for station_index in range(crs - 1):
        r0 = cabin_rings[station_index]
        r1 = cabin_rings[station_index + 1]
        for i in range(rsize):
            j = (i + 1) % rsize
            p00, p01 = r0[i], r0[j]
            p10, p11 = r1[i], r1[j]
            cy = (p00[1] + p10[1]) * 0.5
            cx = (p00[0] + p10[0]) * 0.5
            cz = (p00[2] + p10[2]) * 0.5
            normal = norm3((p00[0] + p10[0] - 0, p00[1] + p10[1] - cy * 1.4 + 0.15, 0.0))
            if abs(normal[0]) + abs(normal[1]) < 0.1:
                normal = (0, 0, 1 if station_index > 1 else -1)
            glass_mesh.add_quad(p00, p10, p11, p01, normal)
    for end_index, normal in [(0, (0, 0, -1)), (crs - 1, (0, 0, 1))]:
        ring = cabin_rings[end_index]
        center = (0.0, sum(p[1] for p in ring) / len(ring), ring[0][2])
        for i in range(rsize):
            glass_mesh.add_tri(center, ring[i], ring[(i + 1) % rsize], normal)

    # Parts in blue car local coordinates (ground at y=0, forward +Z).
    parts = []
    parts.append(
        object_dict(
            "blue_body",
            "box",
            geometry=body_mesh.geometry(),
            material_=blue_body,
            role="car_body",
        )
    )
    parts.append(
        object_dict(
            "blue_glass",
            "box",
            geometry=glass_mesh.geometry(),
            material_=glass,
            role="glass",
        )
    )
    parts.append(
        object_dict(
            "blue_roof",
            "box",
            geometry={"type": "box", "size": [1.08, 0.07, 1.04], "bevel": 0.02},
            material_=blue_body,
            position=[0.0, 1.26, -0.30],
            role="roof",
        )
    )
    # Spoiler struts + wing.
    parts.append(
        object_dict(
            "blue_wing_left",
            "box",
            geometry={"type": "box", "size": [0.07, 0.24, 0.12], "bevel": 0.02},
            material_=dark_trim,
            position=[-0.58, 0.96, -1.95],
            role="wing",
        )
    )
    parts.append(
        object_dict(
            "blue_wing_right",
            "box",
            geometry={"type": "box", "size": [0.07, 0.24, 0.12], "bevel": 0.02},
            material_=dark_trim,
            position=[0.58, 0.96, -1.95],
            role="wing",
        )
    )
    parts.append(
        object_dict(
            "blue_wing",
            "box",
            geometry={"type": "box", "size": [1.56, 0.055, 0.30], "bevel": 0.02},
            material_=dark_trim,
            position=[0.0, 1.10, -1.99],
            rotation=[8.0, 0.0, 0.0],
            role="wing",
        )
    )
    # Front splitter, side skirts, rear diffuser.
    parts.append(
        object_dict(
            "blue_splitter",
            "box",
            geometry={"type": "box", "size": [1.74, 0.055, 0.42], "bevel": 0.02},
            material_=dark_trim,
            position=[0.0, 0.22, 2.13],
            role="trim",
        )
    )
    for side in (-1, 1):
        parts.append(
            object_dict(
                f"blue_skirt_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "box", "size": [0.05, 0.07, 1.75], "bevel": 0.02},
                material_=dark_trim,
                position=[side * 0.89, 0.25, 0.0],
                role="trim",
            )
        )
        # Mirrors
        parts.append(
            object_dict(
                f"blue_mirror_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "box", "size": [0.13, 0.08, 0.20], "bevel": 0.03},
                material_=blue_accent,
                position=[side * 0.98, 0.87, 0.48],
                role="mirror",
            )
        )
        # Headlight housings + lamps
        parts.append(
            object_dict(
                f"blue_headlight_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "sphere", "radius": 0.085, "rings": 10, "sectors": 14},
                material_=headlight,
                position=[side * 0.46, 0.48, 2.285],
                scale=[1.35, 0.72, 0.55],
                role="headlight",
            )
        )
        parts.append(
            object_dict(
                f"blue_headlight_house_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "box", "size": [0.29, 0.15, 0.07], "bevel": 0.03},
                material_=dark_trim,
                position=[side * 0.46, 0.48, 2.255],
                role="headlight",
            )
        )
        # Tail lamps
        parts.append(
            object_dict(
                f"blue_taillight_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "box", "size": [0.46, 0.11, 0.05], "bevel": 0.02},
                material_=taillight,
                position=[side * 0.45, 0.66, -2.29],
                role="taillight",
            )
        )
    # Fender flares and window pillars frame the canopy.
    for side, suffix in [(1, "left"), (-1, "right")]:
        for axle_name, z_axle in [("front", 1.36), ("rear", -1.34)]:
            parts.append(
                object_dict(
                    f"blue_fender_{axle_name}_{suffix}",
                    "box",
                    geometry={"type": "box", "size": [0.30, 0.17, 0.98], "bevel": 0.05},
                    material_=blue_body,
                    position=[side * 0.83, 0.62, z_axle],
                    role="fender",
                )
            )
        parts.append(
            object_dict(
                f"blue_pillar_b_{suffix}",
                "box",
                geometry={"type": "box", "size": [0.055, 0.50, 0.09], "bevel": 0.02},
                material_=blue_body,
                position=[side * 0.685, 1.01, -0.32],
                role="pillar",
            )
        )
        parts.append(
            object_dict(
                f"blue_pillar_a_{suffix}",
                "box",
                geometry={"type": "box", "size": [0.055, 0.45, 0.10], "bevel": 0.02},
                material_=blue_body,
                position=[side * 0.67, 0.98, 0.60],
                rotation=[-28.0, 0.0, 0.0],
                role="pillar",
            )
        )
        parts.append(
            object_dict(
                f"blue_pillar_c_{suffix}",
                "box",
                geometry={"type": "box", "size": [0.06, 0.46, 0.12], "bevel": 0.02},
                material_=blue_body,
                position=[side * 0.67, 0.99, -1.22],
                rotation=[25.0, 0.0, 0.0],
                role="pillar",
            )
        )
        parts.append(
            object_dict(
                f"blue_roof_rail_{suffix}",
                "box",
                geometry={"type": "box", "size": [0.07, 0.055, 1.28], "bevel": 0.02},
                material_=blue_body,
                position=[side * 0.57, 1.255, -0.33],
                role="roof",
            )
        )
    # grille and exhaust
    parts.append(
        object_dict(
            "blue_grille",
            "box",
            geometry={"type": "box", "size": [0.72, 0.15, 0.06], "bevel": 0.03},
            material_=dark_trim,
            position=[0.0, 0.34, 2.30],
            role="grille",
        )
    )
    for side in (-1, 1):
        parts.append(
            object_dict(
                f"blue_exhaust_{'left' if side > 0 else 'right'}",
                "box",
                geometry={"type": "cylinder", "radius": 0.045, "height": 0.18, "segments": 14},
                material_=silver,
                position=[side * 0.40, 0.31, -2.32],
                rotation=[90.0, 0.0, 0.0],
                role="exhaust",
            )
        )
    return parts, {
        "blue": blue_body,
        "silver": silver,
        "rim_dark": material((0.075, 0.085, 0.10), 0.72, 0.34),
        "tire": tire_mat,
        "marker": marker,
        "glass": glass,
    }


def build_wheel_objects(prefix, side, front, wheel_radius, materials_):
    """Return (steer_group, spin_group, wheel_children) in car-local space."""
    axle_z = 1.36 if front else -1.34
    wheel_x = side * 0.80
    steer_id = f"{prefix}_{'f' if front else 'r'}{'l' if side > 0 else 'r'}_steer"
    spin_id = f"{prefix}_{'f' if front else 'r'}{'l' if side > 0 else 'r'}_spin"
    # Tyre: cylinder axis Y rotated 90 degrees around Z to lie along X.
    tire = object_dict(
        f"{spin_id}_tire",
        "box",
        geometry={
            "type": "cylinder",
            "radius": wheel_radius,
            "height": 0.24,
            "segments": 26,
        },
        material_=materials_["tire"],
        rotation=[0.0, 0.0, 90.0],
        role="wheel_tire",
    )
    # Rim: dark barrel/face disc plus bright multi-spoke hub (axis X).
    rim_dark_builder = MeshBuilder()
    spoke_all_builder = MeshBuilder()
    rim_radius = wheel_radius * 0.63
    rim_width = 0.24
    sides = 18
    for i in range(sides):
        a0 = 2 * math.pi * i / sides
        a1 = 2 * math.pi * (i + 1) / sides
        p0 = (rim_width / 2, math.cos(a0) * rim_radius, math.sin(a0) * rim_radius)
        p1 = (rim_width / 2, math.cos(a1) * rim_radius, math.sin(a1) * rim_radius)
        q0 = (-rim_width / 2, math.cos(a0) * rim_radius, math.sin(a0) * rim_radius)
        q1 = (-rim_width / 2, math.cos(a1) * rim_radius, math.sin(a1) * rim_radius)
        normal = norm3((0.0, math.cos((a0 + a1) / 2), math.sin((a0 + a1) / 2)))
        rim_dark_builder.add_quad(p0, p1, q1, q0, normal)
    for face_x, normal in [(rim_width / 2, (1, 0, 0)), (-rim_width / 2, (-1, 0, 0))]:
        center = (face_x, 0.0, 0.0)
        for i in range(sides):
            a0 = 2 * math.pi * i / sides
            a1 = 2 * math.pi * (i + 1) / sides
            p0 = (face_x, math.cos(a0) * rim_radius, math.sin(a0) * rim_radius)
            p1 = (face_x, math.cos(a1) * rim_radius, math.sin(a1) * rim_radius)
            rim_dark_builder.add_tri(center, p0, p1, normal)
    for spoke in range(5):
        angle = 2.0 * math.pi * spoke / 5.0
        cos_a = math.cos(angle)
        sin_a = math.sin(angle)
        length = rim_radius * 0.90
        width = 0.072
        thickness = rim_width + 0.035
        single_spoke = MeshBuilder()
        single_spoke.add_box((0.0, 0.0, 0.0), (thickness, width, length))
        rot = angle - math.pi / 2.0
        cr = math.cos(rot)
        sr = math.sin(rot)
        base = len(spoke_all_builder.vertices)
        for vertex, normal in zip(single_spoke.vertices, single_spoke.normals):
            x, y, z = vertex
            ry = y * cr - z * sr
            rz = y * sr + z * cr
            spoke_all_builder.vertices.append(
                [
                    r(x),
                    r(ry + cos_a * length * 0.5),
                    r(rz + sin_a * length * 0.5),
                ]
            )
            ny = normal[1] * cr - normal[2] * sr
            nz = normal[1] * sr + normal[2] * cr
            spoke_all_builder.normals.append(
                [r(normal[0], 5), r(ny, 5), r(nz, 5)]
            )
        spoke_all_builder.indices.extend([base + i for i in single_spoke.indices])
    hub = MeshBuilder()
    hub.add_box((0.0, 0.0, 0.0), (rim_width + 0.06, rim_radius * 0.34, rim_radius * 0.34))
    base = len(spoke_all_builder.vertices)
    spoke_all_builder.vertices.extend(hub.vertices)
    spoke_all_builder.normals.extend(hub.normals)
    spoke_all_builder.indices.extend([base + i for i in hub.indices])
    rim_dark = object_dict(
        f"{spin_id}_rim",
        "box",
        geometry=rim_dark_builder.geometry(),
        material_=materials_["rim_dark"],
        role="wheel_rim",
    )
    rim_spokes = object_dict(
        f"{spin_id}_spokes",
        "box",
        geometry=spoke_all_builder.geometry(),
        material_=materials_["silver"],
        role="wheel_rim",
    )
    # Asymmetric bright valve/rim marker to make wheel spin unmistakable.
    marker = object_dict(
        f"{spin_id}_marker",
        "box",
        geometry={"type": "box", "size": [0.045, 0.075, 0.055], "bevel": 0.01},
        material_=materials_["marker"],
        position=[side * 0.13, wheel_radius * 0.62, 0.0],
        role="wheel_marker",
    )
    spin_group = object_dict(
        spin_id,
        "group",
        children=[tire, rim_dark, rim_spokes, marker],
        role="wheel_spin",
    )
    steer_group = object_dict(
        steer_id,
        "group",
        position=[wheel_x, wheel_radius, axle_z],
        children=[spin_group],
        role="wheel_steer",
    )
    return steer_group, spin_group


def build_stickman():
    white = material((0.90, 0.90, 0.88), 0.0, 0.42)
    orange = material((0.90, 0.20, 0.055), 0.0, 0.48)
    dark = material((0.035, 0.04, 0.045), 0.0, 0.62)
    eye = material((0.01, 0.01, 0.012), 0.0, 0.3)

    def capsule(total_length, radius, segments=14, rings=6):
        height = max(0.01, total_length - 2.0 * radius)
        return {
            "type": "capsule",
            "radius": r(radius),
            "height": r(height),
            "segments": segments,
            "rings": rings,
        }

    def part(part_id, geometry, mat, position=(0, 0, 0), rotation=None, role=None):
        return object_dict(
            part_id,
            "box",
            geometry=geometry,
            material_=mat,
            position=position,
            rotation=rotation,
            role=role,
        )

    def group(group_id, position, children, role):
        return object_dict(
            group_id, "group", position=position, children=children, role=role
        )

    # Head and neck.
    head_mesh = part(
        "stick_head_mesh",
        {"type": "sphere", "radius": 0.115, "rings": 14, "sectors": 18},
        white,
        position=[0.0, 0.09, 0.0],
        role="head",
    )
    eyes = [
        part(
            f"stick_eye_{side}",
            {"type": "sphere", "radius": 0.018, "rings": 8, "sectors": 10},
            eye,
            position=[side * 0.04, 0.115, 0.098],
            role="eye",
        )
        for side, side_name in [(-1, "r"), (1, "l")]
    ]
    head_group = group(
        "stick_head",
        [0.0, 0.10, 0.0],
        [head_mesh] + eyes,
        "stick_head",
    )
    neck_mesh = part(
        "stick_neck_mesh",
        {"type": "cylinder", "radius": 0.033, "height": 0.09, "segments": 12},
        white,
        position=[0.0, 0.045, 0.0],
        role="neck",
    )
    neck_group = group("stick_neck", [0.0, 0.59, 0.0], [neck_mesh, head_group], "stick_neck")

    # Torso is a capsule from pelvis to shoulders.
    torso_mesh = part(
        "stick_torso_mesh",
        capsule(0.58, 0.10),
        orange,
        position=[0.0, 0.29, 0.0],
        role="torso",
    )

    # Arms.
    shoulder_groups = []
    for side, suffix in [(1, "l"), (-1, "r")]:
        upper_mesh = part(
            f"stick_upperarm_{suffix}_mesh",
            capsule(0.28, 0.041),
            white,
            position=[0.0, -0.14, 0.0],
            role="upper_arm",
        )
        forearm_mesh = part(
            f"stick_forearm_{suffix}_mesh",
            capsule(0.26, 0.038),
            white,
            position=[0.0, -0.13, 0.0],
            role="forearm",
        )
        hand_mesh = part(
            f"stick_hand_{suffix}_mesh",
            {"type": "sphere", "radius": 0.055, "rings": 10, "sectors": 12},
            white,
            position=[0.0, -0.025, 0.0],
            role="hand",
        )
        wrist = group(f"stick_wrist_{suffix}", [0.0, -0.26, 0.0], [hand_mesh], "stick_wrist")
        elbow = group(
            f"stick_elbow_{suffix}",
            [0.0, -0.28, 0.0],
            [forearm_mesh, wrist],
            "stick_elbow",
        )
        shoulder = group(
            f"stick_shoulder_{suffix}",
            [side * 0.145, 0.48, 0.0],
            [upper_mesh, elbow],
            "stick_shoulder",
        )
        shoulder_groups.append(shoulder)

    # Legs.
    hip_groups = []
    for side, suffix in [(1, "l"), (-1, "r")]:
        thigh_mesh = part(
            f"stick_thigh_{suffix}_mesh",
            capsule(0.45, 0.049),
            white,
            position=[0.0, -0.225, 0.0],
            role="thigh",
        )
        shin_mesh = part(
            f"stick_shin_{suffix}_mesh",
            capsule(0.45, 0.044),
            white,
            position=[0.0, -0.225, 0.0],
            role="shin",
        )
        foot_mesh = part(
            f"stick_foot_{suffix}_mesh",
            {"type": "box", "size": [0.11, 0.06, 0.24], "bevel": 0.025},
            dark,
            position=[0.0, -0.01, 0.07],
            role="foot",
        )
        ankle = group(f"stick_ankle_{suffix}", [0.0, -0.45, 0.0], [foot_mesh], "stick_ankle")
        knee = group(
            f"stick_knee_{suffix}",
            [0.0, -0.45, 0.0],
            [shin_mesh, ankle],
            "stick_knee",
        )
        hip = group(
            f"stick_hip_{suffix}",
            [side * 0.095, 0.0, 0.0],
            [thigh_mesh, knee],
            "stick_hip",
        )
        hip_groups.append(hip)

    chest_group = group(
        "stick_chest",
        [0.0, 0.0, 0.0],
        [torso_mesh, neck_group] + shoulder_groups,
        "stick_chest",
    )
    pelvis_group = group(
        "stick_pelvis",
        [0.0, 0.94, 0.0],
        [chest_group] + hip_groups,
        "stick_pelvis",
    )
    return pelvis_group


def stickman_pose(t):
    """Return world root position/yaw and joint Euler degrees at time t."""
    # Finish podium position and orientation.
    finish_point = TRACK.point(TIMING.finish_s - 3.0)
    nx, nz = TRACK.normal(TIMING.finish_s - 3.0)
    tx, tz = TRACK.tangent(TIMING.finish_s - 3.0)
    base_x = finish_point[0] + nx * 10.3
    base_z = finish_point[1] + nz * 10.3
    base_y = 0.16
    yaw_tangent = deg(math.atan2(tx, tz))

    # Running path along the track tangent from 56 s to 60 s with smooth
    # acceleration/deceleration at each end (no teleport, only ±2.5 m).
    run_direction_x = tx
    run_direction_z = tz
    if t < 56.0:
        offset = 0.0
        run_velocity = 0.0
    else:
        u = clamp((t - 56.0) / 4.0, 0.0, 1.0)
        envelope = math.sin(math.pi * u) ** 2
        offset = 4.0 * math.sin(2.0 * math.pi * u) * envelope
        # derivative numerically for smooth facing and phase integration
        dt = 0.01
        u1 = clamp((t + dt - 56.0) / 4.0, 0.0, 1.0)
        u0 = clamp((t - dt - 56.0) / 4.0, 0.0, 1.0)
        o1 = 4.0 * math.sin(2.0 * math.pi * u1) * (math.sin(math.pi * u1) ** 2)
        o0 = 4.0 * math.sin(2.0 * math.pi * u0) * (math.sin(math.pi * u0) ** 2)
        run_velocity = (o1 - o0) / (2.0 * dt)
    # Facing smoothly pivots from road-facing at rest to the velocity direction.
    yaw = yaw_tangent - 90.0 + 90.0 * math.tanh(3.0 * run_velocity)

    # Phase from integrated distance so the stride matches the ground travel.
    if t <= 56.0:
        phase = 0.0
        run_distance = 0.0
    else:
        steps = 120
        run_distance = 0.0
        for i in range(steps):
            tt = 56.0 + (t - 56.0) * (i + 0.5) / steps
            uu = clamp((tt - 56.0) / 4.0, 0.0, 1.0)
            uu1 = clamp((tt + 0.005 - 56.0) / 4.0, 0.0, 1.0)
            uu0 = clamp((tt - 0.005 - 56.0) / 4.0, 0.0, 1.0)
            o1 = 4.0 * math.sin(2 * math.pi * uu1) * (math.sin(math.pi * uu1) ** 2)
            o0 = 4.0 * math.sin(2 * math.pi * uu0) * (math.sin(math.pi * uu0) ** 2)
            vel = abs((o1 - o0) / 0.01)
            run_distance += vel * (t - 56.0) / steps
        phase = math.pi * run_distance / 0.62

    # Idle / cheer / run blends.
    cheer = smoothstep((t - 48.5) / 2.0)
    run = smoothstep((t - 55.8) / 0.5)
    if t < START_TIME:
        idle_bounce = 0.0
    else:
        idle_bounce = 0.0

    # Root vertical bounce: subtle breathing, cheering hops and running bob.
    jump = 0.0
    for jump_t in (54.55, 55.25, 58.1):
        dt = t - jump_t
        if 0.0 <= dt <= 0.42:
            jump += 0.26 * math.sin(math.pi * dt / 0.42)
    bob = 0.0
    if t < 56.0:
        bob = 0.01 * math.sin(2 * math.pi * 0.35 * t)
        if cheer > 0.01:
            bob += 0.035 * cheer * (0.5 + 0.5 * math.sin(2 * math.pi * 1.8 * t))
    else:
        bob = 0.045 * abs(math.sin(phase))
    root_y = base_y + bob + jump
    root_x = base_x + run_direction_x * offset
    root_z = base_z + run_direction_z * offset

    # Arms: rest at idle, raised overhead and waving during cheer/run.
    wave_omega = 2.0 * math.pi * 1.85
    wave = math.sin(wave_omega * t)
    wave_elbow = math.sin(wave_omega * t + 0.9)
    # Idle arm posture: relaxed down, slight bend.
    left_shoulder_z = 6.0 * cheer + (0.0)
    right_shoulder_z = -6.0 * cheer
    left_shoulder_z = (1 - cheer) * 5.0 + cheer * (142.0 + 18.0 * wave)
    right_shoulder_z = (1 - cheer) * (-5.0) + cheer * (-142.0 - 18.0 * wave)
    left_shoulder_x = (1 - cheer) * 0.0 + cheer * (-8.0 + 12.0 * math.sin(wave_omega * t * 0.5))
    right_shoulder_x = (1 - cheer) * 0.0 + cheer * (-8.0 - 12.0 * math.sin(wave_omega * t * 0.5))
    left_elbow_z = (1 - cheer) * -16.0 + cheer * (36.0 + 22.0 * wave_elbow)
    right_elbow_z = (1 - cheer) * 16.0 + cheer * -(36.0 + 22.0 * wave_elbow)
    left_wrist_z = cheer * (12.0 * math.sin(wave_omega * t + 1.2))
    right_wrist_z = -cheer * (12.0 * math.sin(wave_omega * t + 1.2))
    # Elbow forward bend at idle (both arms slightly bent).
    elbow_x_idle = -12.0
    left_elbow_x = (1 - cheer) * elbow_x_idle + cheer * (0.0)
    right_elbow_x = (1 - cheer) * elbow_x_idle + cheer * (0.0)

    # Legs: standing stance with cheer bounce, then run cycle after 56 s.
    # Standing stance: small knee bend, feet planted; bounce cheekily when cheering.
    stand_cheer = cheer * (1.0 - run)
    stand_bob_phase = 2.0 * math.pi * 1.8 * t
    stand_flex = 0.10 + 0.22 * stand_cheer * (0.5 + 0.5 * math.sin(stand_bob_phase))
    jump_flex = min(0.55, jump * 1.8)
    hip_l_x = -stand_flex - jump_flex
    hip_r_x = -stand_flex - jump_flex
    knee_l_x = 2.0 * stand_flex + 1.5 * jump_flex
    knee_r_x = 2.0 * stand_flex + 1.5 * jump_flex
    ankle_l_x = -stand_flex - 0.4 * jump_flex
    ankle_r_x = -stand_flex - 0.4 * jump_flex
    hip_l_z = 4.0
    hip_r_z = -4.0
    if run > 0.001:
        swing = 0.58
        hip_l_run = -swing * math.sin(phase)
        hip_r_run = swing * math.sin(phase)
        knee_l_run = 0.18 + 0.95 * max(0.0, math.sin(phase - 0.35)) ** 1.2
        knee_r_run = 0.18 + 0.95 * max(0.0, math.sin(phase + math.pi - 0.35)) ** 1.2
        ankle_l_run = 0.25 * math.sin(phase) - 0.3 * knee_l_run
        ankle_r_run = 0.25 * math.sin(phase + math.pi) - 0.3 * knee_r_run
        hip_l_x = hip_l_x * (1 - run) + hip_l_run * run
        hip_r_x = hip_r_x * (1 - run) + hip_r_run * run
        knee_l_x = knee_l_x * (1 - run) + knee_l_run * run
        knee_r_x = knee_r_x * (1 - run) + knee_r_run * run
        ankle_l_x = ankle_l_x * (1 - run) + ankle_l_run * run
        ankle_r_x = ankle_r_x * (1 - run) + ankle_r_run * run
        hip_l_z = hip_l_z * (1 - run) + 0.0 * run
        hip_r_z = hip_r_z * (1 - run) + 0.0 * run

    # Pelvis/chest/neck/head secondary motion.
    pelvis_pitch = -stand_flex * 0.30 + 0.0
    pelvis_roll = 0.025 * math.sin(2 * math.pi * 0.35 * t) * (1 - cheer) + cheer * 0.03 * math.sin(stand_bob_phase)
    pelvis_yaw = 0.0
    chest_yaw = 0.0
    chest_pitch = 0.0
    head_pitch = 0.0
    head_yaw = 0.0
    if run > 0.001:
        pelvis_yaw = 0.10 * math.sin(phase) * run
        chest_yaw = -0.23 * math.sin(phase) * run
        chest_pitch = -0.08 * run
        head_yaw = 0.10 * math.sin(phase) * run
        head_pitch = -0.04 * run
    else:
        chest_pitch = -0.04 * cheer + 0.025 * math.sin(2 * math.pi * 0.5 * t) * (1 - cheer)
        head_pitch = 0.03 * cheer + 0.035 * math.sin(2 * math.pi * 1.8 * t) * cheer
        head_yaw = 8.0 * math.sin(2 * math.pi * 0.2 * t) * (1 - cheer)
        if 42 < t < 50:
            head_yaw = 12.0 * smoothstep((t - 42) / 4.0) * (1 - smoothstep((t - 48) / 2.0))

    return {
        "root": {
            "position": [root_x, root_y, root_z],
            "rotation": [0.0, yaw, 0.0],
        },
        "joints": {
            "stick_pelvis": [deg(pelvis_pitch), deg(pelvis_yaw), deg(pelvis_roll)],
            "stick_chest": [deg(chest_pitch), deg(chest_yaw), 0.0],
            "stick_neck": [0.0, 0.0, 0.0],
            "stick_head": [head_pitch, head_yaw, 0.0],
            "stick_shoulder_l": [left_shoulder_x, 0.0, left_shoulder_z],
            "stick_shoulder_r": [right_shoulder_x, 0.0, right_shoulder_z],
            "stick_elbow_l": [left_elbow_x, 0.0, left_elbow_z],
            "stick_elbow_r": [right_elbow_x, 0.0, right_elbow_z],
            "stick_wrist_l": [0.0, 0.0, left_wrist_z],
            "stick_wrist_r": [0.0, 0.0, right_wrist_z],
            "stick_hip_l": [deg(hip_l_x), 0.0, hip_l_z],
            "stick_hip_r": [deg(hip_r_x), 0.0, hip_r_z],
            "stick_knee_l": [deg(knee_l_x), 0.0, 0.0],
            "stick_knee_r": [deg(knee_r_x), 0.0, 0.0],
            "stick_ankle_l": [deg(ankle_l_x), 0.0, 0.0],
            "stick_ankle_r": [deg(ankle_r_x), 0.0, 0.0],
        },
    }


# ---------------------------------------------------------------------------
# Environment / lighting / camera / scene assembly
# ---------------------------------------------------------------------------

def environment_keyframes():
    return [
        {
            "at_ms": 0,
            "sky_top": [0.16, 0.38, 0.76],
            "sky_horizon": [0.82, 0.78, 0.66],
            "ground_color": [0.13, 0.17, 0.12],
            "sun_direction": [0.58, 0.34, 0.42],
            "sun_color": [1.0, 0.88, 0.74],
            "sun_intensity": 3.7,
            "ambient_intensity": 0.58,
            "fog_color": [0.78, 0.80, 0.82],
            "fog_density": 0.00018,
            "exposure": 1.02,
            "easing": "linear",
        },
        {
            "at_ms": 15000,
            "sky_top": [0.15, 0.42, 0.84],
            "sky_horizon": [0.78, 0.84, 0.90],
            "ground_color": [0.15, 0.20, 0.13],
            "sun_direction": [0.26, 0.66, 0.30],
            "sun_color": [1.0, 0.95, 0.86],
            "sun_intensity": 4.7,
            "ambient_intensity": 0.68,
            "fog_color": [0.76, 0.82, 0.88],
            "fog_density": 0.00015,
            "exposure": 1.0,
            "easing": "linear",
        },
        {
            "at_ms": 30000,
            "sky_top": [0.12, 0.40, 0.86],
            "sky_horizon": [0.66, 0.80, 0.94],
            "ground_color": [0.14, 0.21, 0.13],
            "sun_direction": [0.02, 0.90, 0.18],
            "sun_color": [1.0, 0.98, 0.92],
            "sun_intensity": 5.2,
            "ambient_intensity": 0.76,
            "fog_color": [0.76, 0.84, 0.92],
            "fog_density": 0.00013,
            "exposure": 1.0,
            "easing": "linear",
        },
        {
            "at_ms": 45000,
            "sky_top": [0.20, 0.33, 0.64],
            "sky_horizon": [0.96, 0.68, 0.40],
            "ground_color": [0.20, 0.17, 0.12],
            "sun_direction": [-0.52, 0.40, -0.10],
            "sun_color": [1.0, 0.70, 0.38],
            "sun_intensity": 4.8,
            "ambient_intensity": 0.56,
            "fog_color": [0.88, 0.62, 0.42],
            "fog_density": 0.00032,
            "exposure": 1.14,
            "easing": "linear",
        },
        {
            "at_ms": 54000,
            "sky_top": [0.16, 0.21, 0.46],
            "sky_horizon": [1.0, 0.52, 0.25],
            "ground_color": [0.18, 0.13, 0.10],
            "sun_direction": [-0.78, 0.23, -0.22],
            "sun_color": [1.0, 0.50, 0.22],
            "sun_intensity": 4.5,
            "ambient_intensity": 0.54,
            "fog_color": [0.86, 0.48, 0.27],
            "fog_density": 0.00042,
            "exposure": 1.34,
            "easing": "linear",
        },
        {
            "at_ms": 60000,
            "sky_top": [0.10, 0.14, 0.36],
            "sky_horizon": [0.96, 0.38, 0.18],
            "ground_color": [0.15, 0.11, 0.09],
            "sun_direction": [-0.86, 0.12, -0.28],
            "sun_color": [1.0, 0.38, 0.16],
            "sun_intensity": 4.0,
            "ambient_intensity": 0.48,
            "fog_color": [0.70, 0.34, 0.20],
            "fog_density": 0.00062,
            "exposure": 1.42,
            "easing": "linear",
        },
    ]


def track_frame(s):
    px, pz = TRACK.point(s)
    tx, tz = TRACK.tangent(s)
    nx, nz = TRACK.normal(s)
    return {
        "p": (px, 0.0, pz),
        "t": (tx, 0.0, tz),
        "n": (nx, 0.0, nz),
        "yaw": deg(math.atan2(tx, tz)),
    }


def blend(a, b, f):
    return tuple(a[i] + (b[i] - a[i]) * f for i in range(len(a)))


def camera_shot_pose(shot, t):
    """Analytic camera pose for a named shot at time t."""
    blue = car_pose("blue", t)
    yellow = car_pose("yellow", t)
    mid = (
        (blue["x"] + yellow["x"]) * 0.5,
        0.0,
        (blue["z"] + yellow["z"]) * 0.5,
    )
    avg_s = (blue["s"] + yellow["s"]) * 0.5
    frame = track_frame(avg_s)
    t_axis = frame["t"]
    n_axis = frame["n"]

    if shot == "aerial_start":
        start = track_frame(0.0)
        u = clamp((t - 0.0) / 7.0, 0.0, 1.0)
        u = smoothstep(u)
        pos = add3(
            start["p"],
            add3(
                scale3(start["n"], 10.0 - 4.0 * u),
                add3(scale3(start["t"], -28.0 + 12.0 * u), (0.0, 18.5 - 5.0 * u, 0.0)),
            ),
        )
        target = add3(start["p"], add3(scale3(start["t"], 45.0 + 10.0 * u), (0.0, 1.5, 0.0)))
        fov = 50.0 - 4.0 * u
        return pos, target, fov

    if shot == "low_launch":
        pos = add3(
            mid,
            add3(
                scale3(n_axis, 6.9),
                add3(scale3(t_axis, -2.6), (0.0, 0.55, 0.0)),
            ),
        )
        target = add3(mid, add3(scale3(t_axis, 1.4), (0.0, 0.58, 0.0)))
        return pos, target, 40.0

    if shot == "chase":
        pos = add3(
            mid,
            add3(
                scale3(t_axis, -8.2),
                add3(scale3(n_axis, 2.0), (0.0, 3.1, 0.0)),
            ),
        )
        target = add3(mid, add3(scale3(t_axis, 5.5), (0.0, 0.85, 0.0)))
        return pos, target, 45.0

    if shot == "side_curves":
        pos = add3(
            mid,
            add3(
                scale3(n_axis, 10.8),
                add3(scale3(t_axis, -1.0), (0.0, 1.95, 0.0)),
            ),
        )
        target = add3(mid, (0.0, 0.78, 0.0))
        return pos, target, 39.0

    if shot == "aerial_mid":
        pos = add3(
            mid,
            add3(
                scale3(t_axis, -12.0),
                add3(scale3(n_axis, 8.5), (0.0, 19.0, 0.0)),
            ),
        )
        target = add3(mid, add3(scale3(t_axis, 4.0), (0.0, 0.5, 0.0)))
        return pos, target, 48.0

    if shot == "orbit":
        u = clamp((t - 31.0) / 6.0, 0.0, 1.0)
        angle = math.radians(38.0 + 190.0 * u)
        radius = 8.8
        pos = add3(
            mid,
            add3(
                scale3(t_axis, math.cos(angle) * radius),
                add3(scale3(n_axis, math.sin(angle) * radius), (0.0, 3.3, 0.0)),
            ),
        )
        target = add3(mid, (0.0, 0.75, 0.0))
        return pos, target, 41.0

    if shot == "wheel_close":
        blue_pos = (blue["x"], blue["y"], blue["z"])
        wheel_world = add3(
            blue_pos,
            add3(
                scale3(t_axis, 1.38),
                add3(scale3(n_axis, 0.78), (0.0, WHEEL_RADIUS_BLUE, 0.0)),
            ),
        )
        pos = add3(
            blue_pos,
            add3(
                scale3(n_axis, 3.65),
                add3(scale3(t_axis, -0.35), (0.0, 0.55, 0.0)),
            ),
        )
        target = add3(wheel_world, add3(scale3(t_axis, 0.22), (0.0, 0.04, 0.0)))
        return pos, target, 35.0

    if shot == "body_side":
        pos = add3(
            mid,
            add3(
                scale3(n_axis, 8.9),
                add3(scale3(t_axis, -1.2), (0.0, 1.42, 0.0)),
            ),
        )
        target = add3(mid, (0.0, 0.72, 0.0))
        return pos, target, 39.0

    if shot == "front_hero":
        pos = add3(
            mid,
            add3(
                scale3(t_axis, 11.2),
                add3(scale3(n_axis, 1.8), (0.0, 1.55, 0.0)),
            ),
        )
        target = add3(mid, (0.0, 0.78, 0.0))
        return pos, target, 42.0

    if shot == "sunset_side":
        pos = add3(
            mid,
            add3(
                scale3(n_axis, 8.7),
                add3(scale3(t_axis, 0.6), (0.0, 1.12, 0.0)),
            ),
        )
        target = add3(mid, (0.0, 0.72, 0.0))
        return pos, target, 36.0

    if shot == "finish_approach":
        pos = add3(
            mid,
            add3(
                scale3(t_axis, -14.5),
                add3(scale3(n_axis, 8.0), (0.0, 4.6, 0.0)),
            ),
        )
        target = add3(mid, add3(scale3(t_axis, 13.0), (0.0, 1.0, 0.0)))
        return pos, target, 46.0

    if shot == "finish_cross":
        pos = add3(
            mid,
            add3(
                scale3(t_axis, 16.0),
                add3(scale3(n_axis, -1.5), (0.0, 2.4, 0.0)),
            ),
        )
        target = add3(mid, add3(scale3(t_axis, -0.5), (0.0, 1.0, 0.0)))
        return pos, target, 46.0

    if shot == "victory_wide":
        finish = track_frame(TIMING.finish_s)
        u = clamp((t - 54.9) / 5.1, 0.0, 1.0)
        u = smoothstep(u)
        pos = add3(
            finish["p"],
            add3(
                scale3(finish["n"], 0.0 + 0.8 * u),
                add3(scale3(finish["t"], -16.0 + 1.5 * u), (0.0, 4.0 - 0.4 * u, 0.0)),
            ),
        )
        target = add3(
            finish["p"],
            add3(
                scale3(finish["n"], 3.0),
                add3(scale3(finish["t"], 20.0 - 0.5 * u), (0.0, 1.4 - 0.05 * u, 0.0)),
            ),
        )
        return pos, target, 62.0 - 2.0 * u

    raise ValueError(shot)


SHOT_PLAN = [
    ("aerial_start", 0.0, 7.0, 0.35),
    ("low_launch", 7.0, 13.0, 0.20),
    ("chase", 13.0, 19.0, 0.25),
    ("side_curves", 19.0, 25.0, 0.20),
    ("aerial_mid", 25.0, 31.0, 0.25),
    ("orbit", 31.0, 37.0, 0.20),
    ("wheel_close", 37.0, 41.0, 0.10),
    ("body_side", 41.0, 44.0, 0.15),
    ("front_hero", 44.0, 47.0, 0.10),
    ("sunset_side", 47.0, 50.0, 0.15),
    ("finish_approach", 50.0, 53.0, 0.20),
    ("finish_cross", 53.0, 54.9, 0.12),
    ("victory_wide", 54.9, 60.0, 0.25),
]


def build_camera_keyframes():
    keyframes = []
    for shot, start, end, step in SHOT_PLAN:
        times = []
        t = start
        while t < end - 1e-6:
            times.append(round(t, 4))
            t += step
        times.append(end)
        for t in times:
            pos, target, fov = camera_shot_pose(shot, t)
            keyframes.append(
                {
                    "at_ms": key_ms(t),
                    "position": rv(pos, 4),
                    "target": rv(target, 4),
                    "fov_degrees": r(fov, 2),
                    "easing": "linear",
                }
            )
    # De-duplicate exact cut pairs if any coincident values, but keep both
    # sides of a cut (previous shot end and next shot start share a timestamp).
    # Consecutive identical poses at the same timestamp can be collapsed, but
    # different poses at a cut are intentional.
    cleaned = []
    for key in keyframes:
        if (
            cleaned
            and cleaned[-1]["at_ms"] == key["at_ms"]
            and math.dist(cleaned[-1]["position"], key["position"]) < 1e-4
            and math.dist(cleaned[-1]["target"], key["target"]) < 1e-4
        ):
            continue
        cleaned.append(key)
    return cleaned


def build_scene():
    builders, platform_center = build_track_environment()

    # Materials for environment meshes.
    env_materials = {
        "ground": material((0.15, 0.25, 0.11), 0.0, 0.95),
        "gravel": material((0.34, 0.30, 0.23), 0.0, 0.92),
        "road": material((0.045, 0.047, 0.052), 0.0, 0.88),
        "lines": material((0.88, 0.86, 0.78), 0.0, 0.55),
        "barrier": material((0.55, 0.56, 0.58), 0.25, 0.55),
        "rail": material((0.66, 0.68, 0.72), 0.85, 0.28),
        "sponsor_red": material((0.72, 0.06, 0.04), 0.0, 0.5),
        "sponsor_white": material((0.88, 0.88, 0.86), 0.0, 0.5),
        "sponsor_blue": material((0.04, 0.20, 0.62), 0.0, 0.5),
        "sponsor_yellow": material((0.90, 0.62, 0.05), 0.0, 0.5),
        "sponsor_teal": material((0.03, 0.45, 0.43), 0.0, 0.5),
        "sponsor_orange": material((0.88, 0.28, 0.04), 0.0, 0.5),
        "start_check_white": material((0.92, 0.92, 0.88), 0.0, 0.5),
        "start_check_dark": material((0.025, 0.025, 0.028), 0.0, 0.55),
        "finish_check_white": material((0.92, 0.92, 0.88), 0.0, 0.5),
        "finish_check_dark": material((0.025, 0.025, 0.028), 0.0, 0.55),
        "mountains": material((0.17, 0.22, 0.21), 0.0, 0.98),
        "hills": material((0.14, 0.24, 0.12), 0.0, 0.95),
        "foliage_dark": material((0.035, 0.14, 0.045), 0.0, 0.9),
        "foliage_light": material((0.075, 0.23, 0.065), 0.0, 0.9),
        "trunks": material((0.16, 0.09, 0.045), 0.0, 0.92),
        "grandstand": material((0.32, 0.33, 0.35), 0.0, 0.7),
        "grandstand_roof": material((0.075, 0.085, 0.10), 0.25, 0.5),
        "seats_start": material((0.05, 0.20, 0.62), 0.0, 0.6),
        "seats_finish": material((0.68, 0.08, 0.05), 0.0, 0.6),
    }

    environment_children = []
    for name in [
        "ground", "gravel", "road", "lines", "barrier", "rail",
        "start_check_white", "start_check_dark", "finish_check_white", "finish_check_dark",
        "mountains", "hills", "foliage_dark", "foliage_light", "trunks",
    ] + list(k for k in env_materials if k.startswith("sponsor_")):
        builder = builders.get(name)
        if builder is None or not builder.vertices:
            continue
        environment_children.append(
            object_dict(
                f"env_{name}",
                "box",
                geometry=builder.geometry(),
                material_=env_materials[name],
                role="environment",
            )
        )

    track_children = [
        object_dict("track_road", "box", geometry=builders["road"].geometry(), material_=env_materials["road"], role="track"),
        object_dict("track_lines", "box", geometry=builders["lines"].geometry(), material_=env_materials["lines"], role="track"),
        object_dict("track_barrier", "box", geometry=builders["barrier"].geometry(), material_=env_materials["barrier"], role="barrier"),
        object_dict("track_rail", "box", geometry=builders["rail"].geometry(), material_=env_materials["rail"], role="barrier"),
        object_dict("track_gravel", "box", geometry=builders["gravel"].geometry(), material_=env_materials["gravel"], role="track"),
        object_dict("start_line", "box", geometry=builders["start_check_white"].geometry(), material_=env_materials["start_check_white"], role="start_line"),
        object_dict("start_line_dark", "box", geometry=builders["start_check_dark"].geometry(), material_=env_materials["start_check_dark"], role="start_line"),
        object_dict("finish_line", "box", geometry=builders["finish_check_white"].geometry(), material_=env_materials["finish_check_white"], role="finish_line"),
        object_dict("finish_line_dark", "box", geometry=builders["finish_check_dark"].geometry(), material_=env_materials["finish_check_dark"], role="finish_line"),
    ]

    # Start and finish gantries.
    finish_frame = track_frame(TIMING.finish_s)
    finish_x, finish_z = finish_frame["p"][0], finish_frame["p"][2]
    gantry_blue = material((0.04, 0.16, 0.58), 0.3, 0.35)
    gantry_white = material((0.90, 0.90, 0.86), 0.1, 0.45)
    gantry_red = material((0.72, 0.06, 0.04), 0.2, 0.42)
    gantry_dark = material((0.025, 0.028, 0.035), 0.35, 0.45)
    gantry_green = material((0.05, 0.75, 0.16), 0.0, 0.3, emissive=[0.1, 1.0, 0.2], emissive_strength=4.0)
    gantry_red_light = material((0.8, 0.04, 0.02), 0.0, 0.3, emissive=[1.0, 0.05, 0.02], emissive_strength=4.0)

    def gantry(prefix, z_center, banner_material, checker=False):
        children = []
        for side, suffix in [(-1, "left"), (1, "right")]:
            children.append(
                object_dict(
                    f"{prefix}_pillar_{suffix}",
                    "box",
                    geometry={"type": "box", "size": [0.42, 6.4, 0.42], "bevel": 0.05},
                    material_=gantry_dark,
                    position=[side * 8.8, 3.2, z_center],
                    role="gantry",
                )
            )
        children.append(
            object_dict(
                f"{prefix}_beam",
                "box",
                geometry={"type": "box", "size": [18.2, 0.42, 0.46], "bevel": 0.05},
                material_=gantry_dark,
                position=[0.0, 6.35, z_center],
                role="gantry",
            )
        )
        if checker:
            children.append(
                object_dict(
                    f"{prefix}_banner_dark",
                    "box",
                    geometry={"type": "box", "size": [12.8, 1.25, 0.13]},
                    material_=gantry_dark,
                    position=[0.0, 5.38, z_center],
                    role="banner",
                )
            )
            children.append(
                object_dict(
                    f"{prefix}_banner_white",
                    "box",
                    geometry={"type": "box", "size": [4.2, 1.2, 0.16]},
                    material_=gantry_white,
                    position=[-4.2, 5.38, z_center],
                    role="banner",
                )
            )
            children.append(
                object_dict(
                    f"{prefix}_banner_red",
                    "box",
                    geometry={"type": "box", "size": [4.2, 1.2, 0.16]},
                    material_=gantry_red,
                    position=[4.2, 5.38, z_center],
                    role="banner",
                )
            )
            for index in range(8):
                children.append(
                    object_dict(
                        f"{prefix}_checker_{index}",
                        "box",
                        geometry={"type": "box", "size": [0.7, 0.28, 0.17]},
                        material_=gantry_dark if index % 2 == 0 else gantry_white,
                        position=[-2.8 + index * 0.8, 5.95, z_center],
                        role="banner",
                    )
                )
        else:
            children.append(
                object_dict(
                    f"{prefix}_banner",
                    "box",
                    geometry={"type": "box", "size": [12.8, 1.25, 0.13]},
                    material_=banner_material,
                    position=[0.0, 5.38, z_center],
                    role="banner",
                )
            )
            for index in range(5):
                children.append(
                    object_dict(
                        f"{prefix}_stripe_{index}",
                        "box",
                        geometry={"type": "box", "size": [0.9, 1.3, 0.17]},
                        material_=gantry_white,
                        position=[-4.8 + index * 2.4, 5.38, z_center],
                        role="banner",
                    )
                )
        # lights
        for index, side in enumerate([-1, 0, 1]):
            children.append(
                object_dict(
                    f"{prefix}_light_{index}",
                    "box",
                    geometry={"type": "box", "size": [0.36, 0.36, 0.16], "bevel": 0.07},
                    material_=gantry_red_light if prefix == "start" else gantry_green,
                    position=[side * 1.4, 6.78, z_center],
                    role="gantry_light",
                )
            )
        return object_dict(prefix, "group", children=children, role="gantry")

    start_gantry = gantry("start_gantry", 3.0, gantry_blue)
    finish_gantry = gantry("finish_gantry", finish_z, gantry_white, checker=True)

    # Grandstand objects.
    start_children = [
        object_dict("grandstand_start_structure", "box", geometry=builders["grandstand"].geometry(), material_=env_materials["grandstand"], role="grandstand"),
        object_dict("grandstand_start_seats", "box", geometry=builders["seats_start"].geometry(), material_=env_materials["seats_start"], role="grandstand"),
        object_dict("grandstand_roof", "box", geometry=builders["grandstand_roof"].geometry(), material_=env_materials["grandstand_roof"], role="grandstand"),
    ]
    # Note: builders contain both start and finish grandstand geometry, so we
    # split by generating separate builders? Keep one combined stand mesh is
    # wrong for separate objects; instead create one grandstands environment
    # object to avoid duplicated geometry.
    start_children = []

    # Podium / spectator platform near the finish line.
    platform = object_dict(
        "finish_podium",
        "box",
        geometry={"type": "box", "size": [2.7, 0.16, 7.8], "bevel": 0.05},
        material_=material((0.22, 0.08, 0.06), 0.0, 0.65),
        position=[platform_center[0], 0.08, platform_center[2]],
        role="finish_area",
    )
    podium_trim = object_dict(
        "finish_podium_trim",
        "box",
        geometry={"type": "box", "size": [7.9, 0.10, 0.14], "bevel": 0.02},
        material_=material((0.85, 0.75, 0.20), 0.2, 0.4),
        position=[platform_center[0] + 1.23, 0.15, platform_center[2]],
        rotation=[0.0, 0.0, 0.0],
        role="finish_area",
    )
    # Rotate trim to sit along podium outer edge? Podium is world-axis aligned
    # because the finish straight is +Z; trim at x=+11.5 edge is along Z.
    podium_trim["geometry"]["size"] = [0.12, 0.10, 7.6]
    podium_trim["transform"]["position"] = [platform_center[0] + 1.35, 0.15, platform_center[2]]

    # Blue car hierarchy and animation.
    blue_parts, blue_materials = build_blue_car_geometry()
    blue_start = car_pose("blue", 0.0)

    blue_root = object_dict(
        "car_blue",
        "group",
        position=[blue_start["x"], 0.0, blue_start["z"]],
        rotation=[0.0, blue_start["yaw"], 0.0],
        role="race_car_blue",
    )
    car_times = [i * 0.1 for i in range(int(DURATION_MS / 100) + 1)]
    rotation_object_animation(
        blue_root,
        car_times,
        lambda t: (0.0, car_pose("blue", t)["yaw"], 0.0),
        position_fn=lambda t: (
            car_pose("blue", t)["x"],
            0.0,
            car_pose("blue", t)["z"],
        ),
    )
    # chassis roll/pitch
    chassis = object_dict("blue_chassis", "group", children=list(blue_parts), role="car_body")
    wheel_children = []
    blue_root["children"] = [chassis]
    def blue_velocity_accel(t):
        dt = 0.05
        s1 = TIMING.progress("blue", min(DURATION_MS / 1000.0, t + dt))
        s0 = TIMING.progress("blue", max(0.0, t - dt))
        s2 = TIMING.progress("blue", min(DURATION_MS / 1000.0, t + 2 * dt))
        s_1 = TIMING.progress("blue", max(0.0, t - 2 * dt))
        v = (s1 - s0) / (2.0 * dt) if t > dt else 0.0
        a = (s2 - 2.0 * s1 + s0) / (dt * dt) if t > 2 * dt else 0.0
        return v, a
    def blue_chassis_rotation(t):
        pose = car_pose("blue", t)
        v, a = blue_velocity_accel(t)
        lat = v * v * pose["curvature"]
        roll = clamp(-lat * 0.004, -0.065, 0.065)
        pitch = clamp(-a * 0.0035, -0.035, 0.035)
        return (deg(pitch), 0.0, deg(roll))
    rotation_object_animation(chassis, car_times, blue_chassis_rotation)
    # wheels
    for side, suffix in [(1, "l"), (-1, "r")]:
        for front in (True, False):
            steer, spin = build_wheel_objects("blue", side, front, WHEEL_RADIUS_BLUE, blue_materials)
            steer["children"] = [spin]
            wheel_children.append(steer)
            spin_anim_times = car_times
            def spin_rotation(t):
                s = TIMING.progress("blue", t)
                return (deg(s / WHEEL_RADIUS_BLUE), 0.0, 0.0)
            rotation_object_animation(spin, spin_anim_times, spin_rotation)
            if front:
                def steer_rotation(t):
                    pose = car_pose("blue", t)
                    steer_rad = clamp(math.atan(WHEELBASE_BLUE * pose["curvature"]), -0.62, 0.62)
                    return (0.0, deg(steer_rad), 0.0)
                rotation_object_animation(steer, spin_anim_times, steer_rotation)
    blue_root["children"] = [chassis] + wheel_children

    # Preserved original source model (hidden); the derived GLB above carries
    # the added wheel animation. Keeping this object in the scene makes
    # prepare_scene_for_project package the untouched original in the bundle.
    source_model_yellow = object_dict(
        "source_model_yellow",
        "model",
        model=ORIGINAL_GLB.name,
        visible=False,
        role="source_asset",
        source={
            "url": "https://raw.githubusercontent.com/kayquer/rally-cars-low-poly-3d-models/main/models/rally_coupe_lampiao.glb",
            "author": "Kayque Rotondo",
            "license": "CC0-1.0",
            "attribution": "Rally Cars Low Poly 3D Models — Lampião 32 (CC0 1.0)",
        },
    )

    # Yellow imported car.
    yellow_start = car_pose("yellow", 0.0)
    yellow_root = object_dict(
        "car_yellow",
        "model",
        model=DERIVED_GLB.name,
        position=[yellow_start["x"], 0.0, yellow_start["z"]],
        rotation=[0.0, yellow_start["yaw"], 0.0],
        scale=[1.0, 1.0, 1.0],
        role="race_car_yellow",
        source={
            "url": "https://raw.githubusercontent.com/kayquer/rally-cars-low-poly-3d-models/main/models/rally_coupe_lampiao.glb",
            "author": "Kayque Rotondo",
            "license": "CC0-1.0",
            "attribution": "Rally Cars Low Poly 3D Models — Lampião 32 (CC0 1.0)",
        },
    )
    rotation_object_animation(
        yellow_root,
        car_times,
        lambda t: (0.0, car_pose("yellow", t)["yaw"], 0.0),
        position_fn=lambda t: (
            car_pose("yellow", t)["x"],
            0.0,
            car_pose("yellow", t)["z"],
        ),
    )

    # Stickman.
    pelvis = build_stickman()
    stick_times = [i * 0.05 for i in range(int(DURATION_MS / 50) + 1)]
    poses = {t: stickman_pose(t) for t in stick_times}
    # Build a lookup of joint values per key time.
    joint_names = [
        "stick_pelvis", "stick_chest", "stick_neck", "stick_head",
        "stick_shoulder_l", "stick_shoulder_r", "stick_elbow_l", "stick_elbow_r",
        "stick_wrist_l", "stick_wrist_r", "stick_hip_l", "stick_hip_r",
        "stick_knee_l", "stick_knee_r", "stick_ankle_l", "stick_ankle_r",
    ]
    stick_root = object_dict("stickman", "group", position=poses[0.0]["root"]["position"], rotation=poses[0.0]["root"]["rotation"], children=[pelvis], role="stickman")
    rotation_object_animation(
        stick_root,
        stick_times,
        lambda t: poses[t]["root"]["rotation"],
        position_fn=lambda t: poses[t]["root"]["position"],
    )
    def animate_object_tree(obj):
        if obj["id"] in joint_names:
            name = obj["id"]
            rotation_object_animation(obj, stick_times, lambda t, n=name: poses[t]["joints"][n])
        for child in obj.get("children", []):
            animate_object_tree(child)
    animate_object_tree(pelvis)

    # Environment/track groups.
    env_children = []
    for name in [
        "ground", "mountains", "hills", "foliage_dark", "foliage_light", "trunks",
        "grandstand", "grandstand_roof", "seats_start", "seats_finish",
    ]:
        builder = builders.get(name)
        if builder is None or not builder.vertices:
            continue
        env_children.append(
            object_dict(
                f"env_{name}",
                "box",
                geometry=builder.geometry(),
                material_=env_materials[name],
                role="environment" if not name.startswith(("grandstand", "seats_")) else "grandstand",
            )
        )
    env_group = object_dict("environment", "group", children=env_children, role="environment")

    sponsor_children = []
    for name in [k for k in env_materials if k.startswith("sponsor_")]:
        builder = builders.get(name)
        if builder is None or not builder.vertices:
            continue
        sponsor_children.append(
            object_dict(
                f"boards_{name}",
                "box",
                geometry=builder.geometry(),
                material_=env_materials[name],
                role="sponsor_board",
            )
        )
    track_group = object_dict(
        "track",
        "group",
        children=[
            object_dict("track_road", "box", geometry=builders["road"].geometry(), material_=env_materials["road"], role="track"),
            object_dict("track_lines", "box", geometry=builders["lines"].geometry(), material_=env_materials["lines"], role="track"),
            object_dict("track_gravel", "box", geometry=builders["gravel"].geometry(), material_=env_materials["gravel"], role="track"),
            object_dict("track_barrier", "box", geometry=builders["barrier"].geometry(), material_=env_materials["barrier"], role="barrier"),
            object_dict("track_rail", "box", geometry=builders["rail"].geometry(), material_=env_materials["rail"], role="barrier"),
            object_dict("start_line", "box", geometry=builders["start_check_white"].geometry(), material_=env_materials["start_check_white"], role="start_line"),
            object_dict("start_line_dark", "box", geometry=builders["start_check_dark"].geometry(), material_=env_materials["start_check_dark"], role="start_line"),
            object_dict("finish_line", "box", geometry=builders["finish_check_white"].geometry(), material_=env_materials["finish_check_white"], role="finish_line"),
            object_dict("finish_line_dark", "box", geometry=builders["finish_check_dark"].geometry(), material_=env_materials["finish_check_dark"], role="finish_line"),
        ] + sponsor_children,
        role="track",
    )

    start_group = object_dict("start_area", "group", children=[start_gantry], role="start_area")
    finish_group = object_dict(
        "finish_area",
        "group",
        children=[finish_gantry, platform, podium_trim],
        role="finish_area",
    )

    start_frame = track_frame(0.0)
    finish_frame = track_frame(TIMING.finish_s)
    env_base = {
        "sky_top": [0.16, 0.38, 0.76],
        "sky_horizon": [0.82, 0.78, 0.66],
        "ground_color": [0.13, 0.17, 0.12],
        "sun_direction": [0.58, 0.34, 0.42],
        "sun_color": [1.0, 0.88, 0.74],
        "sun_intensity": 3.7,
        "ambient_intensity": 0.58,
        "fog_color": [0.78, 0.80, 0.82],
        "fog_density": 0.00018,
        "exposure": 1.02,
        "keyframes": environment_keyframes(),
    }
    scene = {
        "format": "or.scene3d/1",
        "name": "OR 60s Racing Showcase — Blue Comet vs Lampião 32",
        "width": WIDTH,
        "height": HEIGHT,
        "fps": FPS,
        "duration_ms": DURATION_MS,
        "environment": env_base,
        "camera": {
            "fov_degrees": 45.0,
            "near": 0.1,
            "far": 2200.0,
            "projection": "perspective",
            "ortho_height": 20.0,
            "keyframes": build_camera_keyframes(),
        },
        "objects": [
            env_group,
            track_group,
            start_group,
            finish_group,
            blue_root,
            yellow_root,
            source_model_yellow,
            stick_root,
        ],
    }
    manifest = {
        "format": "or.component-manifest/1",
        "subject": "60-second two-car 3D racing showcase",
        "style": "cinematic",
        "requirements": [
            {"id": "blue_car", "matcher": {"role": "race_car_blue"}, "min_count": 1, "max_count": 1, "required": True},
            {"id": "imported_car", "matcher": {"role": "race_car_yellow"}, "min_count": 1, "max_count": 1, "required": True,
             "material": {"requires_material": False}},
            {"id": "track", "matcher": {"role": "track"}, "min_count": 1, "required": True},
            {"id": "finish_line", "matcher": {"role": "finish_line"}, "min_count": 2, "required": True},
            {"id": "finish_gantry", "matcher": {"role": "gantry"}, "min_count": 4, "required": True},
            {"id": "stickman", "matcher": {"role": "stickman"}, "min_count": 1, "max_count": 1, "required": True},
            {"id": "wheels", "matcher": {"role": "wheel_tire"}, "min_count": 4, "required": True},
            {"id": "environment", "matcher": {"role": "environment"}, "min_count": 1, "required": True},
        ],
    }
    return scene, manifest


# ---------------------------------------------------------------------------
# Derived CC0 GLB: remove flat shadow helper and add wheel spin/steer channels
# ---------------------------------------------------------------------------

def quat_mul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def quat_axis_x(angle):
    h = angle * 0.5
    return (math.sin(h), 0.0, 0.0, math.cos(h))


def quat_axis_y(angle):
    h = angle * 0.5
    return (0.0, math.sin(h), 0.0, math.cos(h))


def write_animated_rally_glb():
    data = ORIGINAL_GLB.read_bytes()
    magic, version, total = struct.unpack_from("<4sII", data, 0)
    assert magic == b"glTF" and version == 2
    offset = 12
    json_len, json_type = struct.unpack_from("<II", data, offset)
    offset += 8
    gltf = json.loads(data[offset:offset + json_len])
    offset += json_len
    bin_len, bin_type = struct.unpack_from("<II", data, offset)
    offset += 8
    binary = bytearray(data[offset:offset + bin_len])

    # Hide the supplied flat shadow card: OR casts real shadows.
    shadow_nodes = {i for i, n in enumerate(gltf.get("nodes", [])) if n.get("name") == "Shadow"}
    for scene in gltf.get("scenes", []):
        scene["nodes"] = [n for n in scene.get("nodes", []) if n not in shadow_nodes]

    # Append animation data.
    while len(binary) % 4:
        binary.append(0)
    n_keys = 1801
    times = [i / 30.0 for i in range(n_keys)]

    def append_view(raw_bytes, target=None):
        while len(binary) % 4:
            binary.append(0)
        start = len(binary)
        binary.extend(raw_bytes)
        view = {"buffer": 0, "byteOffset": start, "byteLength": len(raw_bytes)}
        if target is not None:
            view["target"] = target
        gltf.setdefault("bufferViews", []).append(view)
        return len(gltf["bufferViews"]) - 1

    times_view = append_view(struct.pack(f"<{n_keys}f", *times))
    gltf["accessors"].append({
        "bufferView": times_view,
        "componentType": 5126,
        "count": n_keys,
        "type": "SCALAR",
        "min": [0.0],
        "max": [times[-1]],
    })
    times_accessor = len(gltf["accessors"]) - 1

    wheel_names = {
        "Wheel_FL": ("front", 1),
        "Wheel_FR": ("front", 0),
        "Wheel_RL": ("rear", 0),
        "Wheel_RR": ("rear", 0),
    }
    node_by_name = {n.get("name"): i for i, n in enumerate(gltf.get("nodes", []))}
    samplers = []
    channels = []

    for name, (axle, front_flag) in wheel_names.items():
        node_index = node_by_name.get(name)
        if node_index is None:
            continue
        quats = []
        for t in times:
            s = TIMING.progress("yellow", t)
            curvature = TRACK.curvature_at(s)
            steer = 0.0 if axle != "front" else clamp(math.atan(WHEELBASE_YELLOW * curvature), -0.62, 0.62)
            spin = s / WHEEL_RADIUS_YELLOW
            q = quat_mul(quat_axis_y(steer), quat_axis_x(spin))
            quats.extend(q)
        view = append_view(struct.pack(f"<{len(quats)}f", *quats))
        gltf["accessors"].append({
            "bufferView": view,
            "componentType": 5126,
            "count": n_keys,
            "type": "VEC4",
        })
        out_accessor = len(gltf["accessors"]) - 1
        samplers.append({"input": times_accessor, "output": out_accessor, "interpolation": "LINEAR"})
        channels.append({"sampler": len(samplers) - 1, "target": {"node": node_index, "path": "rotation"}})

    gltf["animations"] = [{
        "name": "RaceWheelSpinAndSteer",
        "samplers": samplers,
        "channels": channels,
    }]
    gltf.setdefault("buffers", [{"byteLength": 0}])[0]["byteLength"] = len(binary)

    json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4:
        json_bytes += b" "
    while len(binary) % 4:
        binary.append(0)
    total_length = 12 + 8 + len(json_bytes) + 8 + len(binary)
    out = bytearray()
    out.extend(b"glTF")
    out.extend(struct.pack("<II", 2, total_length))
    out.extend(struct.pack("<II", len(json_bytes), 0x4E4F534A))
    out.extend(json_bytes)
    out.extend(struct.pack("<II", len(binary), 0x004E4942))
    out.extend(binary)
    DERIVED_GLB.write_bytes(out)


def main():
    blue_finish = TIMING.progress("blue", FINISH_TIME)
    yellow_finish = TIMING.progress("yellow", FINISH_TIME)
    assert abs(blue_finish - TIMING.finish_s) < 1e-4, (blue_finish, TIMING.finish_s)
    assert abs(yellow_finish - TIMING.finish_s) < 1e-4, (yellow_finish, TIMING.finish_s)
    assert TIMING.progress("blue", FINISH_TIME - 0.2) < TIMING.finish_s
    assert TIMING.progress("yellow", FINISH_TIME - 0.2) < TIMING.finish_s
    print(f"track length: {TRACK.length:.1f} m, finish_s: {TIMING.finish_s:.1f}")
    print(
        f"finish pos: {TRACK.point(TIMING.finish_s)}, speed scale: {TIMING.speed_scale:.3f}, "
        f"v_finish: {TIMING.v_finish:.1f} m/s, stop_s: {TIMING.stop_s:.1f} m"
    )
    print(f"camera keyframes: {len(build_camera_keyframes())}")
    write_animated_rally_glb()
    scene, manifest = build_scene()
    SCENE_PATH.write_text(json.dumps(scene, separators=(",", ":")))
    MANIFEST_PATH.write_text(json.dumps(manifest, indent=2))
    print(
        f"wrote {SCENE_PATH} ({SCENE_PATH.stat().st_size / 1024 / 1024:.2f} MiB), "
        f"{len(scene['objects'])} top-level objects"
    )


if __name__ == "__main__":
    main()
