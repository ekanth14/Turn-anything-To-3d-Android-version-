# Blender Editing Pipeline

Open or generate editable 3D rooms from your Pixel 9 / Android scans in **Blender 4.x+**.

## Collections Produced by `build_blend.py`

| Collection | Contents |
| :--- | :--- |
| `01_Reference_Scan` | Photo-colored raw TSDF mesh (unselectable toggle) for snapping/tracing |
| `02_Architecture` | Named `Floor`, `Ceiling`, `Wall_0..N` in metric scale (`1 unit = 1 m`), Z-up, box UVs, Boolean door/window cutouts |
| `02_Cutters` | Hidden wireframe cutout boxes (use `--apply-booleans` to bake them permanently) |
| `03_Furniture` | Named editable furniture proxies with origins placed at bottom-center for easy moving |
| `04_Cameras` | Matched Pixel 9 photo cameras (`Numpad 0` to inspect with photo overlays) |

## Quick Commands

Build `.blend`, editable `.glb`, and `.obj` from `scan-cli` outputs:

```sh
blender --background --python blender/build_blend.py -- \
  --room data/demos/sample-studio/room.json \
  --scan data/scans/sample-studio/scan_room.glb \
  --photos data/captures-in/sample-studio/photos \
  --out data/exports/sample-studio.blend \
  --glb data/exports/sample-studio_editable.glb \
  --obj data/exports/sample-studio_editable.obj
```

Re-export after editing in Blender so you can drop it back into the web viewer:

```sh
blender --background data/exports/sample-studio.blend --python blender/export_back_to_viewer.py -- \
  --out data/exports/sample-studio_edited.glb
```

> **Note:** Even without running Blender headless, `scan-cli export` emits a multi-object
> `editable_room.glb` and `editable_room.obj` with pre-cut doorway/window panels that open
> directly in Blender via **File → Import → glTF 2.0 (.glb)**.
