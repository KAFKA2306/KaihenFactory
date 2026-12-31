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

## Practical verification on DESKTOP (2026-12-31)

### Root registration

- `KAIHEN_DATA_ROOT` was unset.
- The default data directory was not literally empty: it contained one application workspace container, and `KaihenFactory/default` existed with Unity `Assets` and `ProjectSettings` markers. No user file names or local paths are recorded here.
- Launched the PR branch with `mise run open-app`, selected the requested BOOTH root in the folder picker, and observed the GUI remain open while catalog refresh completed.
- Sanitized task log result: 299 products, 20 Vault files, `KAIHEN_SYNC_COMPLETE`, child exit code 0. Three public-reference fetches logged payload-size warnings; sync still completed.
- Re-read the app configuration: `BOOTH_ROOT` exactly matched the requested root; the configured workspace project existed and contained both Unity markers. No GUI crash log was created, and the application process remained responsive after sync.
- The previously reported disappearance was not reproduced on this PR branch. The historical cause remains unidentified because no earlier crash log was available.
- The separate Unity target path specified for this handoff did not exist on this desktop; the configured default workspace project above is the one verified by readback.

### Real-avatar QA

- The application displayed an already registered real avatar card (Miltina) and existing three-view/4-angle preview data after sync.
- No new retopology or attribute-transfer QA was run. Blender was not available through PATH or the checked standard install locations, and the specified separate Unity target path was absent.
- The synthetic baseline above remains X/Y/Z silhouette IoU `0.5521`, `0.5948`, `0.6077` at 128×128, with 631 output faces from 1,536 input faces. These are not real-avatar results and do not verify protection of face, joints, fingers, PhysBones, hidden/accessory priority, weights, or attributes.

### VLM anomaly diagnosis

Not run. No VLM diagnosis implementation or configured model endpoint was found in the repository, and no real-avatar render anomaly was generated in this session.

### PR state

At the last GitHub read, PR #76 was OPEN and MERGEABLE; `verify` CI was SUCCESS (completed `2026-12-31T00:18:59Z`). No merge was performed.
