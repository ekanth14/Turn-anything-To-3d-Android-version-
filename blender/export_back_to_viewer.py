#!/usr/bin/env python3
"""Re-export an edited Blender project back to viewer-ready Y-up GLB.

Usage:
    blender --background edited_room.blend --python blender/export_back_to_viewer.py -- \\
        --out data/exports/edited_room_viewer.glb
"""

import argparse
import os
import sys
import bpy


def main():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True, help="Output GLB path (Y-up for Three.js viewer)")
    ap.add_argument("--include-scan", action="store_true", help="Include 01_Reference_Scan objects")
    args = ap.parse_args(argv)

    bpy.ops.object.select_all(action="DESELECT")
    skip_collections = {"02_Cutters", "04_Cameras"}
    if not args.include_scan:
        skip_collections.add("01_Reference_Scan")

    for col in bpy.data.collections:
        if col.name in skip_collections:
            continue
        for obj in col.objects:
            if obj.type == "MESH":
                obj.select_set(True)

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=os.path.abspath(args.out),
        export_format="GLB",
        use_selection=True,
        export_apply=True,
        export_yup=True,
    )
    print(f"Re-exported viewer GLB: {args.out}")


if __name__ == "__main__":
    main()
