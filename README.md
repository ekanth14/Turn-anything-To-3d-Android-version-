# Turn Anything To 3D — Pixel 9 / Android + Rust + Blender

An Android-first, lightweight, crash-resistant 3D capture and editing toolkit inspired by [`wesbos/3d-model-anything`](https://github.com/wesbos/3d-model-anything), rebuilt with a **pure, panic-free Rust engine** and first-class **Blender editing support**.

## Why Rust Core (and How It Relates to Rattle)

- All heavy computation (`.f16z` Float16 depth codec, pose/intrinsics math, sparse-voxel TSDF fusion, Naive Surface Nets meshing, plane/layout extraction, PLY/GLB/OBJ exporters, and traversal-safe ZIP) lives in **`crates/scan-core`**, compiled with:
  - `#![forbid(unsafe_code)]`
  - `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`
  - `std::panic::catch_unwind` at every JNI boundary in `crates/scan-jni` (`libscan_core_jni.so`)
- **`anthropics/rattle`** (December 2026 research preview) currently supports **x86-64 Linux only** and requires 32 GiB RAM + Bazel to bootstrap, so it cannot compile for Pixel 9 ARM64. An optional standalone mirror of our pure container/bounds invariants lives in [`verify/rattle-kernel/`](verify/rattle-kernel/README.md).

## Components

| Path | Role |
| :--- | :--- |
| `crates/scan-core/` | Pure, panic-free Rust engine (`f16`, `math`, `coverage`, `ply`, `glb`, `obj`, `tsdf`, `layout`, `safe_zip`, `sample_bundle`) |
| `crates/scan-jni/` | Panic-guarded Android ARM64 `libscan_core_jni.so` bridge |
| `crates/scan-cli/` | Lightweight native desktop CLI (`sample`, `reconstruct`, `layout`, `export`, `inspect`, `zip`, `unzip`) |
| `apps/android-capture/` | Thin Kotlin + Jetpack Compose + ARCore app for Pixel 9 (`RAW_DEPTH_ONLY`, Room & Object modes, offline ZIP share & quick GLB export) |
| `blender/` | Blender 4.x+ `build_blend.py` and `export_back_to_viewer.py` scripts |
| `apps/room-viewer/` | Vite + Three.js viewer (Dollhouse, 2D Layout, Knolling, Walk, Overlay, Wireframe, drag-and-drop GLB/PLY, one-click Blender GLB/OBJ export) |
| `verify/rattle-kernel/` | Optional Rattle-dialect invariant mirror (research only) |
| `.agents/skills/scan-to-3d-blender/` | Agent skill guiding reconstruction and Blender export |

## Quick Start

### 1. Test & build the Rust engine
```sh
cargo clippy --workspace --lib --bins -- -D warnings
cargo test --workspace
cargo build --release -p scan-cli
```

### 2. Run the end-to-end pipeline (synthetic Pixel 9 studio bundle)
```sh
./target/release/scan-cli sample --out data/captures-in/sample-studio
./target/release/scan-cli reconstruct --bundle data/captures-in/sample-studio --out data/scans/sample-studio
./target/release/scan-cli layout --bundle data/captures-in/sample-studio --mesh data/scans/sample-studio/scan_world.ply --out data/demos/sample-studio
./target/release/scan-cli export --room data/demos/sample-studio/room.json --out data/exports/sample-studio
```

### 3. Build an editable Blender project (`.blend`, `.glb`, `.obj`)
```sh
blender --background --python blender/build_blend.py -- \
  --room data/demos/sample-studio/room.json \
  --scan data/scans/sample-studio/scan_room.glb \
  --photos data/captures-in/sample-studio/photos \
  --out data/exports/sample-studio.blend \
  --glb data/exports/sample-studio_editable.glb \
  --obj data/exports/sample-studio_editable.obj \
  --apply-booleans
```

### 4. Run the web viewer
```sh
npm install
npm run dev
```
Open `http://127.0.0.1:5188`. Drop any `.glb` or `.ply` exported from Pixel 9, `scan-cli`, or Blender straight onto the viewport.

### 5. Build & install on Pixel 9
```sh
# Cross-compile Rust JNI core for arm64-v8a
NDK_BIN="$ANDROID_HOME/ndk/27.2.12479018/toolchains/llvm/prebuilt/linux-x86_64/bin"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android28-clang" \
CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android28-clang" \
AR_aarch64_linux_android="$NDK_BIN/llvm-ar" \
  cargo build --release --target aarch64-linux-android -p scan-jni
mkdir -p apps/android-capture/app/src/main/jniLibs/arm64-v8a
cp target/aarch64-linux-android/release/libscan_core_jni.so apps/android-capture/app/src/main/jniLibs/arm64-v8a/

# Build debug APK & install over USB/ADB
cd apps/android-capture
gradle :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## Privacy
Personal captures, raw photos, `.blend`, `.glb`, `.ply`, and `.zip` exports are ignored by `.gitignore`. The Android app requests zero network permissions and stores all scans locally.