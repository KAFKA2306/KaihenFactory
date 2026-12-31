# Item 672: Blender topology retopology MVP probe

## Direction and scope

This item follows the owner direction for topology-based retopology. It does not propose a Unity-side non-destructive add-on. The repository did not contain a representative avatar/FBX fixture, so the executable probe uses only a generated asymmetric UV sphere and a separate protected sphere. Its results establish that the Blender operation and preservation strategy run; they do not establish avatar suitability.

## Reproduction

With Blender 4.2.23 available:

```powershell
blender --background --python scripts/blender_retopo_mvp.py -- --output "$env:TEMP\kaihenfactory-retopo-smoke.json"
```

The `--` separates Blender arguments from script arguments. The previous `blender --python -- ...` form was invalid because it did not provide a script path. The probe calls Blender's built-in `bpy.ops.object.quadriflow_remesh` and reports its run as JSON.

## Observed run

- Blender: 4.2.23 LTS, build hash `d0cbe84903e8`.
- Quadriflow completed on the 1,536-face synthetic source; the remeshed object had 631 faces in the recorded run (the exact count can vary by build/runtime despite a fixed seed).
- A separately copied and hidden source mesh retained identical vertex coordinates and face count.
- The separate protected-feature object and its vertices remained unchanged.
- Three orthographic silhouette IoUs (X/Y/Z projection) were `0.5521`, `0.5948`, and `0.6077` at 128×128 raster resolution. These low values are a warning that this basic remesh does not yet meet a useful shape-preservation threshold; no acceptance threshold has been defined or passed.
- `gh issue view 672 --repo KAFKA2306/KaihenFactory` returned that issue 672 could not be resolved. The probe and this evidence therefore live in the existing Item 672 workspace/branch, not a linked GitHub issue.

## MVP boundary and next evidence

The script only checks a generated mesh, geometry retention, a separate protected object, and a simple raster silhouette metric. It does not transfer or verify UVs, materials, shape keys, vertex groups/weights, normals, or rig bindings. It does not render or compare a real avatar from multiple views, and its silhouette rasterizer is not a perceptual image QA system. SSIM is not reported because no rendered source/result image pair exists.

Before using this pipeline on avatar assets, add an explicitly authorized representative fixture, define per-view silhouette/SSIM and surface-distance thresholds, identify protected regions on the retopologized surface, and test attribute/weight transfer plus rollback. Keep the source mesh immutable and fail closed if any protected-region, transfer, or comparison gate fails. No real avatar or purchased asset was accessed for this probe.
