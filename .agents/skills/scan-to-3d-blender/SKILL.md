---
name: scan-to-3d-blender
description: Reconstruct Pixel 9 / Android house-capture/5 bundles with scan-cli (Rust) into editable Blender (.blend/.glb/.obj) projects and Three.js viewer rooms.
---

# Scan to 3D & Blender (Pixel 9 / Android)

Use the lightweight Rust CLI (`target/release/scan-cli`) for depth fusion, layout extraction,
and unbatched mesh export, then run `blender/build_blend.py` for `.blend` authoring.

## Workflow

1. **Extract safely** (rejects path traversal and zip bombs):
   ```sh
   ./target/release/scan-cli unzip --src my-room.zip --out data/captures-in/my-room
   ```
2. **Reconstruct depth mesh** (sparse TSDF + Naive Surface Nets + photo coloring):
   ```sh
   ./target/release/scan-cli reconstruct --bundle data/captures-in/my-room --out data/scans/my-room --mode room
   ```
   Use `--mode object --voxel 0.015` for desk-object scans (`0.15-1.5 m`).
3. **Extract aligned room layout** (floor at `y = 0`, dominant walls aligned to X/Z):
   ```sh
   ./target/release/scan-cli layout --bundle data/captures-in/my-room --mesh data/scans/my-room/scan_world.ply --out data/demos/my-room
   ```
4. **Export editable multi-object GLB/OBJ**:
   ```sh
   ./target/release/scan-cli export --room data/demos/my-room/room.json --out data/exports/my-room
   ```
5. **Build organized `.blend` project** (collections `01_Reference_Scan`, `02_Architecture`, `03_Furniture`, `04_Cameras`):
   ```sh
   blender --background --python blender/build_blend.py -- \
     --room data/demos/my-room/room.json \
     --scan data/scans/my-room/scan_room.glb \
     --photos data/captures-in/my-room/photos \
     --out data/exports/my-room.blend \
     --glb data/exports/my-room_editable.glb \
     --obj data/exports/my-room_editable.obj
   ```

## Standards
- Keep personal captures, `.blend`, and generated `.glb`/`.ply` outputs ignored by Git.
- Internal coordinates are meters, right-handed, `+Y` up (floor `y = 0`); Blender exports convert deterministically to right-handed `Z`-up with `scale_length = 1.0`.
- Preserve unbatched named objects (`Floor`, `Ceiling`, `Wall_0..N`, `Furniture_*`) for editing.
