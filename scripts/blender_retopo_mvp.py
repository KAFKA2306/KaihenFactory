"""Run a deterministic synthetic Blender 4.2 Quadriflow retopology smoke test.

Invoke with: blender --background --python scripts/blender_retopo_mvp.py -- --output PATH
This is a pipeline probe, not evidence of production avatar suitability.
"""
import argparse
import json
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    return parser.parse_args(argv)


def silhouette(obj, axis, size=128):
    """Rasterize projected triangles into a small orthographic binary mask."""
    mesh = obj.data
    axes = [(1, 2), (0, 2), (0, 1)][axis]
    points = [(v.co[axes[0]], v.co[axes[1]]) for v in mesh.vertices]
    lo = [min(p[i] for p in points) for i in (0, 1)]
    hi = [max(p[i] for p in points) for i in (0, 1)]
    span = [max(hi[i] - lo[i], 1e-9) for i in (0, 1)]

    def px(p):
        return ((p[0] - lo[0]) / span[0] * (size - 1),
                (p[1] - lo[1]) / span[1] * (size - 1))

    mask = set()
    for poly in mesh.polygons:
        tri = [px(points[i]) for i in poly.vertices]
        if len(tri) < 3:
            continue
        a, b, c = tri[:3]
        area = (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0])
        if abs(area) < 1e-9:
            continue
        for y in range(max(0, int(min(p[1] for p in tri))), min(size, int(max(p[1] for p in tri))+1)):
            for x in range(max(0, int(min(p[0] for p in tri))), min(size, int(max(p[0] for p in tri))+1)):
                p = (x + .5, y + .5)
                w0 = (b[0]-p[0])*(c[1]-p[1]) - (b[1]-p[1])*(c[0]-p[0])
                w1 = (c[0]-p[0])*(a[1]-p[1]) - (c[1]-p[1])*(a[0]-p[0])
                w2 = (a[0]-p[0])*(b[1]-p[1]) - (a[1]-p[1])*(b[0]-p[0])
                if (w0 >= 0 and w1 >= 0 and w2 >= 0) or (w0 <= 0 and w1 <= 0 and w2 <= 0):
                    mask.add((x, y))
    return mask


def main():
    args = parse_args()
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete(use_global=False)

    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=32)
    source = bpy.context.object
    source.name = "SyntheticSource"
    # An asymmetric, smooth deformation makes the fixture less trivial than a sphere.
    for v in source.data.vertices:
        x, y, z = v.co
        v.co.x *= 1.0 + 0.12 * z
        v.co.y *= 0.82 + 0.08 * x
    source.data.update()
    source_copy = source.copy()
    source_copy.data = source.data.copy()
    source_copy.name = "PreservedSource"
    bpy.context.collection.objects.link(source_copy)
    source_copy.hide_set(True)
    source_copy.hide_render = True

    # Protected geometry stands for a separately tagged feature that must remain untouched.
    bpy.ops.mesh.primitive_uv_sphere_add(segments=16, ring_count=8, radius=0.12, location=(0, -0.82, 0.45))
    protected = bpy.context.object
    protected.name = "ProtectedFeature"
    before_protected = [(tuple(v.co), tuple(protected.matrix_world @ v.co)) for v in protected.data.vertices]
    source_faces = len(source.data.polygons)
    source_vertices = len(source.data.vertices)
    source_coordinates = [tuple(v.co) for v in source.data.vertices]
    source_masks = [silhouette(source, axis) for axis in range(3)]

    bpy.ops.object.select_all(action="DESELECT")
    source.select_set(True)
    bpy.context.view_layer.objects.active = source
    bpy.ops.object.quadriflow_remesh(target_faces=600, seed=17, use_preserve_sharp=True,
                                     use_preserve_boundary=True)

    result_masks = [silhouette(source, axis) for axis in range(3)]
    ious = []
    for original, result in zip(source_masks, result_masks):
        union = original | result
        ious.append(len(original & result) / len(union) if union else 1.0)
    after_protected = [(tuple(v.co), tuple(protected.matrix_world @ v.co)) for v in protected.data.vertices]
    report = {
        "schema": "kaihenfactory-blender-retopo-smoke/v1",
        "blender_version": bpy.app.version_string,
        "method": "bpy.ops.object.quadriflow_remesh",
        "fixture": "synthetic_asymmetric_uv_sphere_plus_separate_protected_sphere",
        "source_faces": source_faces,
        "retopo_faces": len(source.data.polygons),
        "source_object_retained": source_copy.name in bpy.data.objects,
        "preserved_source_geometry_unchanged": (len(source_copy.data.vertices) == source_vertices and
                                                   len(source_copy.data.polygons) == source_faces and
                                                   [tuple(v.co) for v in source_copy.data.vertices] == source_coordinates),
        "protected_object_retained": protected.name in bpy.data.objects,
        "protected_vertices_unchanged": before_protected == after_protected,
        "orthographic_silhouette_iou_xyz": ious,
        "limitations": ["synthetic geometry only", "silhouette rasterizer is a smoke metric, not perceptual QA",
                        "no UV/material/shape-key/weight transfer tested", "no avatar or multi-view render tested"],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
