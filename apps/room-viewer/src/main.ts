import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { PLYLoader } from 'three/addons/loaders/PLYLoader.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';
import { OBJExporter } from 'three/addons/exporters/OBJExporter.js';
import { buildSampleStudio, type RoomWallSpec, type StudioSceneBundle } from './sample-room';

type ViewMode = 'dollhouse' | 'layout' | 'knolling' | 'walk';
type SourceMode = 'rebuilt' | 'scan' | 'overlay' | 'wireframe';

const canvas = document.querySelector<HTMLCanvasElement>('#scene-canvas')!;
const statusEl = document.querySelector<HTMLOutputElement>('#status')!;
const sceneNameEl = document.querySelector<HTMLElement>('#scene-name')!;
const sceneDimsEl = document.querySelector<HTMLElement>('#scene-dims')!;
const camReadoutEl = document.querySelector<HTMLOutputElement>('#cam-readout')!;
const exportStatusEl = document.querySelector<HTMLOutputElement>('#export-status')!;
const layoutEl = document.querySelector<HTMLElement>('#layout-view')!;
const dropOverlay = document.querySelector<HTMLElement>('#drop-overlay')!;
const menuToggle = document.querySelector<HTMLButtonElement>('#menu-toggle')!;
const modelInput = document.querySelector<HTMLInputElement>('#model-input')!;

const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance' });
renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFSoftShadowMap;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.05;

const scene = new THREE.Scene();
scene.background = new THREE.Color('#1c232b');

const camera = new THREE.PerspectiveCamera(50, 1, 0.05, 100);
camera.position.set(4.6, 4.1, 4.9);

const orbit = new OrbitControls(camera, canvas);
orbit.enableDamping = true;
orbit.dampingFactor = 0.08;
orbit.target.set(0, 1.0, 0);
orbit.maxPolarAngle = Math.PI * 0.495;
orbit.minDistance = 0.35;
orbit.maxDistance = 24;

// Studio drafting lights
const hemi = new THREE.HemisphereLight(0xeef4fa, 0x3b352c, 0.9);
scene.add(hemi);
const key = new THREE.DirectionalLight(0xfff7ea, 1.8);
key.position.set(5, 7, 4);
key.castShadow = true;
key.shadow.mapSize.set(2048, 2048);
key.shadow.camera.near = 0.5;
key.shadow.camera.far = 25;
key.shadow.camera.left = -5;
key.shadow.camera.right = 5;
key.shadow.camera.top = 5;
key.shadow.camera.bottom = -5;
key.shadow.bias = -0.0005;
scene.add(key);

const grid = new THREE.GridHelper(12, 24, 0x3c4b5c, 0x28323e);
grid.position.y = -0.065;
scene.add(grid);

const studio: StudioSceneBundle = buildSampleStudio();
scene.add(studio.root);

let customModel: THREE.Object3D | null = null;
let viewMode: ViewMode = 'dollhouse';
let sourceMode: SourceMode = 'rebuilt';
const savedTransforms = new Map<THREE.Object3D, { pos: THREE.Vector3; rot: THREE.Euler }>();

// Save original positions so Knolling restores cleanly
for (const item of [studio.ceiling, ...studio.furniture, ...studio.walls.map(w => w.object)]) {
  savedTransforms.set(item, { pos: item.position.clone(), rot: item.rotation.clone() });
}

const walkKeys = new Set<string>();
window.addEventListener('keydown', e => {
  if (e.key === 'Home') {
    setCameraPreset('home');
    return;
  }
  if (e.key === 'Escape' && document.body.classList.contains('controls-open')) {
    document.body.classList.remove('controls-open');
    menuToggle.setAttribute('aria-expanded', 'false');
    menuToggle.focus();
  }
  walkKeys.add(e.key.toLowerCase());
});
window.addEventListener('keyup', e => walkKeys.delete(e.key.toLowerCase()));

menuToggle.addEventListener('click', () => {
  const open = !document.body.classList.contains('controls-open');
  document.body.classList.toggle('controls-open', open);
  menuToggle.setAttribute('aria-expanded', String(open));
});

function resize() {
  const stage = canvas.parentElement!;
  const w = Math.max(1, stage.clientWidth);
  const h = Math.max(1, stage.clientHeight);
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
}
window.addEventListener('resize', resize);
resize();

function restoreTransforms() {
  for (const [obj, t] of savedTransforms.entries()) {
    obj.position.copy(t.pos);
    obj.rotation.copy(t.rot);
  }
}

function applyWireframe(target: THREE.Object3D, enabled: boolean) {
  target.traverse(child => {
    if (child instanceof THREE.Mesh) {
      const mats = Array.isArray(child.material) ? child.material : [child.material];
      mats.forEach(m => {
        if ('wireframe' in m) (m as THREE.MeshStandardMaterial).wireframe = enabled;
      });
    }
  });
}

function applySourceMode(mode: SourceMode) {
  sourceMode = mode;
  document.querySelectorAll<HTMLButtonElement>('[data-source]').forEach(btn => {
    const active = btn.dataset.source === mode;
    btn.classList.toggle('active', active);
    btn.setAttribute('aria-pressed', String(active));
  });

  const activeRoot = customModel ?? studio.root;
  if (customModel) {
    applyWireframe(activeRoot, mode === 'wireframe');
    statusEl.textContent = mode === 'scan' ? 'Viewing imported model' : `Source: ${mode}`;
    return;
  }

  studio.walls.forEach(w => { w.object.visible = mode !== 'scan'; });
  studio.furniture.forEach(f => { f.visible = mode !== 'scan'; });
  studio.ceiling.visible = viewMode === 'walk' && mode !== 'scan';
  studio.scanProxy.visible = mode === 'scan' || mode === 'overlay';
  applyWireframe(studio.root, mode === 'wireframe');
  statusEl.textContent = `Ready — ${mode} view`;
}

function renderLayoutSvg(walls: RoomWallSpec[]) {
  const pad = 1.9;
  const minX = -studio.width * 0.5 - pad;
  const maxX = studio.width * 0.5 + pad;
  const minZ = -studio.depth * 0.5 - pad;
  const maxZ = studio.depth * 0.5 + pad;
  const vbW = maxX - minX;
  const vbH = maxZ - minZ;

  const segs = walls.map((w, i) => {
    const endX = w.origin.x + w.u.x * w.length;
    const endZ = w.origin.z + w.u.z * w.length;
    const midX = (w.origin.x + endX) * 0.5;
    const midZ = (w.origin.z + endZ) * 0.5;
    // Place label outside wall along -n normal
    const lx = midX - w.n.x * 0.24;
    const lz = midZ - w.n.z * 0.24;
    const isVert = Math.abs(w.u.z) > 0.5;
    const anchor = isVert ? (lx < 0 ? 'end' : 'start') : 'middle';
    const opLines = w.openings.map(op => {
      const x1 = w.origin.x + w.u.x * op.u0;
      const z1 = w.origin.z + w.u.z * op.u0;
      const x2 = w.origin.x + w.u.x * op.u1;
      const z2 = w.origin.z + w.u.z * op.u1;
      const stroke = op.kind === 'door' ? '#d98218' : '#1d63b8';
      return `<line x1="${x1.toFixed(3)}" y1="${z1.toFixed(3)}" x2="${x2.toFixed(3)}" y2="${z2.toFixed(3)}" stroke="${stroke}" stroke-width="0.14" />`;
    }).join('');
    return `<line x1="${w.origin.x.toFixed(3)}" y1="${w.origin.z.toFixed(3)}" x2="${endX.toFixed(3)}" y2="${endZ.toFixed(3)}" stroke="#16202a" stroke-width="0.12" />${opLines}<text x="${lx.toFixed(2)}" y="${(lz + 0.06).toFixed(2)}" font-size="0.19" text-anchor="${anchor}" fill="#4a5b6c">W${i} (${w.length.toFixed(2)}m)</text>`;
  }).join('');

  layoutEl.innerHTML = `
    <svg viewBox="${minX} ${minZ} ${vbW} ${vbH}" role="img" aria-label="Floor plan measuring ${studio.width.toFixed(2)} by ${studio.depth.toFixed(2)} meters">
      <rect x="${-studio.width * 0.5}" y="${-studio.depth * 0.5}" width="${studio.width}" height="${studio.depth}" fill="#eef2f5" stroke="#cdd6df" stroke-width="0.03" />
      <rect x="-0.9" y="-0.8" width="1.4" height="0.7" fill="#d3b99f" stroke="#6b4e38" stroke-width="0.03" />
      <text x="-0.2" y="-0.38" font-size="0.16" text-anchor="middle" fill="#16202a">Desk</text>
      <rect x="-0.18" y="0.18" width="0.48" height="0.46" fill="#9fb5cb" stroke="#233c56" stroke-width="0.03" />
      <text x="0.06" y="0.46" font-size="0.12" text-anchor="middle" fill="#16202a">Chair</text>
      <rect x="1.35" y="0.55" width="0.6" height="0.9" fill="#c1ccd8" stroke="#4d5d6e" stroke-width="0.03" />
      <text x="1.65" y="1.05" font-size="0.14" text-anchor="middle" fill="#16202a">Shelf</text>
      ${segs}
      <line x1="-2.1" y1="2.45" x2="-1.1" y2="2.45" stroke="#16202a" stroke-width="0.04" />
      <text x="-1.6" y="2.70" font-size="0.16" text-anchor="middle" fill="#16202a">1.00 m</text>
      <rect x="0.5" y="2.38" width="0.22" height="0.1" fill="#d98218" />
      <text x="0.80" y="2.49" font-size="0.14" fill="#4a5b6c">Door</text>
      <rect x="1.35" y="2.38" width="0.22" height="0.1" fill="#1d63b8" />
      <text x="1.65" y="2.49" font-size="0.14" fill="#4a5b6c">Window</text>
    </svg>
  `;
}

function setViewMode(mode: ViewMode) {
  viewMode = mode;
  document.querySelectorAll<HTMLButtonElement>('[data-mode]').forEach(btn => {
    const active = btn.dataset.mode === mode;
    btn.classList.toggle('active', active);
    btn.setAttribute('aria-pressed', String(active));
  });

  restoreTransforms();
  layoutEl.hidden = mode !== 'layout';
  canvas.style.visibility = mode === 'layout' ? 'hidden' : 'visible';

  if (mode === 'layout') {
    renderLayoutSvg(studio.layoutWalls);
    statusEl.textContent = '2D overhead layout';
    return;
  }

  if (mode === 'knolling' && !customModel) {
    // Lay out unbatched objects parallel in two clean non-overlapping rows
    studio.walls.forEach((w, i) => {
      w.object.visible = sourceMode !== 'scan';
      w.object.rotation.set(0, 0, 0);
      w.object.position.set(-7.6 + i * 4.5, 0, -2.6);
    });
    const furnPositions = [
      new THREE.Vector3(-3.0, 0, 1.4),
      new THREE.Vector3(-0.6, 0, 1.4),
      new THREE.Vector3(1.6, 0, 1.4),
    ];
    studio.furniture.forEach((obj, i) => {
      obj.visible = sourceMode !== 'scan';
      obj.position.copy(furnPositions[i] ?? new THREE.Vector3(i * 2.0, 0, 1.4));
    });
    studio.ceiling.visible = sourceMode !== 'scan';
    studio.ceiling.position.set(5.4, 0.03, 1.4);
    camera.position.set(0.5, 7.2, 10.5);
    orbit.target.set(0.2, 0.8, -0.4);
    orbit.update();
    statusEl.textContent = 'Knolling exploded view';
    return;
  }

  if (mode === 'walk') {
    studio.walls.forEach(w => { w.object.visible = sourceMode !== 'scan'; });
    camera.position.set(-0.9, 1.55, 1.2);
    orbit.target.set(0.2, 1.35, -0.8);
    studio.ceiling.visible = sourceMode !== 'scan';
    orbit.update();
    statusEl.textContent = 'Walk view — use WASD keys and drag to look';
    return;
  }

  studio.ceiling.visible = false;
  setCameraPreset('home');
  statusEl.textContent = 'Dollhouse view';
}

function setCameraPreset(preset: string) {
  switch (preset) {
    case 'top':
      camera.position.set(0, 7.6, 0.01);
      orbit.target.set(0, 0, 0);
      break;
    case 'front':
      camera.position.set(0, 1.6, 5.4);
      orbit.target.set(0, 1.2, 0);
      break;
    case 'side':
      camera.position.set(6.0, 1.8, 0);
      orbit.target.set(0, 1.2, 0);
      break;
    default:
      camera.position.set(4.6, 4.1, 4.9);
      orbit.target.set(0, 1.0, 0);
      break;
  }
  orbit.update();
}

document.querySelectorAll<HTMLButtonElement>('[data-mode]').forEach(btn =>
  btn.addEventListener('click', () => setViewMode(btn.dataset.mode as ViewMode)),
);
document.querySelectorAll<HTMLButtonElement>('[data-source]').forEach(btn =>
  btn.addEventListener('click', () => applySourceMode(btn.dataset.source as SourceMode)),
);
document.querySelectorAll<HTMLButtonElement>('[data-view]').forEach(btn =>
  btn.addEventListener('click', () => setCameraPreset(btn.dataset.view ?? 'home')),
);

document.querySelector<HTMLButtonElement>('#copy-link')!.addEventListener('click', async () => {
  const hash = `#cam=${camera.position.x.toFixed(2)},${camera.position.y.toFixed(2)},${camera.position.z.toFixed(2)}`;
  history.replaceState(null, '', hash);
  try {
    await navigator.clipboard.writeText(location.href);
    statusEl.textContent = 'Camera link copied';
  } catch {
    statusEl.textContent = 'Camera URL updated in address bar';
  }
});

// Download helper
function downloadBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// Unbatched Blender GLB & OBJ exporters
document.querySelector<HTMLButtonElement>('#export-glb')!.addEventListener('click', () => {
  const target = customModel ?? studio.root;
  exportStatusEl.textContent = 'Exporting unbatched GLB…';
  const prevProxy = studio.scanProxy.visible;
  studio.scanProxy.visible = false;
  const exporter = new GLTFExporter();
  exporter.parse(
    target,
    result => {
      studio.scanProxy.visible = prevProxy;
      if (result instanceof ArrayBuffer) {
        downloadBlob(new Blob([result], { type: 'model/gltf-binary' }), 'turn3d_editable.glb');
        exportStatusEl.textContent = `Exported turn3d_editable.glb (${Math.round(result.byteLength / 1024)} KB)`;
      }
    },
    err => {
      studio.scanProxy.visible = prevProxy;
      exportStatusEl.textContent = `Export failed: ${String(err)}`;
    },
    { binary: true },
  );
});

document.querySelector<HTMLButtonElement>('#export-obj')!.addEventListener('click', () => {
  const target = customModel ?? studio.root;
  const prevProxy = studio.scanProxy.visible;
  studio.scanProxy.visible = false;
  const exporter = new OBJExporter();
  const objText = exporter.parse(target);
  studio.scanProxy.visible = prevProxy;
  downloadBlob(new Blob([objText], { type: 'text/plain' }), 'turn3d_editable.obj');
  exportStatusEl.textContent = `Exported turn3d_editable.obj (${Math.round(objText.length / 1024)} KB)`;
});

// Drag-and-drop & file picker loader for GLB / PLY from Pixel 9, scan-cli, or Blender
async function loadLocalFile(file: File) {
  const buf = await file.arrayBuffer();
  const lower = file.name.toLowerCase();
  if (customModel) {
    scene.remove(customModel);
    customModel = null;
  }

  if (lower.endsWith('.glb') || lower.endsWith('.gltf')) {
    const loader = new GLTFLoader();
    loader.parse(
      buf,
      '',
      gltf => {
        studio.root.visible = false;
        customModel = gltf.scene;
        scene.add(customModel);
        fitCameraToObject(customModel, file.name);
      },
      err => {
        statusEl.textContent = `GLB load error: ${String(err)}`;
      },
    );
  } else if (lower.endsWith('.ply')) {
    const loader = new PLYLoader();
    const geom = loader.parse(buf);
    geom.computeVertexNormals();
    const hasColor = Boolean(geom.getAttribute('color'));
    const mat = new THREE.MeshStandardMaterial({ vertexColors: hasColor, color: hasColor ? 0xffffff : 0xc5ced8, roughness: 0.85 });
    const mesh = new THREE.Mesh(geom, mat);
    mesh.name = file.name;
    studio.root.visible = false;
    customModel = mesh;
    scene.add(customModel);
    fitCameraToObject(customModel, file.name);
  } else {
    statusEl.textContent = 'Unsupported file — drop a .glb, .gltf, or .ply file.';
  }
}

function fitCameraToObject(obj: THREE.Object3D, label: string) {
  const box = new THREE.Box3().setFromObject(obj);
  const size = box.getSize(new THREE.Vector3());
  const center = box.getCenter(new THREE.Vector3());
  const maxDim = Math.max(size.x, size.y, size.z, 0.5);
  orbit.target.copy(center);
  camera.position.copy(center).add(new THREE.Vector3(maxDim * 1.1, maxDim * 0.9, maxDim * 1.2));
  orbit.update();
  sceneNameEl.textContent = label;
  sceneDimsEl.textContent = `${size.x.toFixed(2)} m x ${size.y.toFixed(2)} m x ${size.z.toFixed(2)} m`;
  statusEl.textContent = `Loaded ${label}`;
}

modelInput.addEventListener('change', () => {
  const file = modelInput.files?.[0];
  if (file) void loadLocalFile(file);
});

const stage = canvas.parentElement!;
stage.addEventListener('dragover', e => {
  e.preventDefault();
  dropOverlay.hidden = false;
});
stage.addEventListener('dragleave', () => { dropOverlay.hidden = true; });
stage.addEventListener('drop', e => {
  e.preventDefault();
  dropOverlay.hidden = true;
  const file = e.dataTransfer?.files?.[0];
  if (file) void loadLocalFile(file);
});

// Restore camera URL hash if present
const camMatch = location.hash.match(/cam=(-?\d+\.?\d*),(-?\d+\.?\d*),(-?\d+\.?\d*)/);
if (camMatch) {
  camera.position.set(Number(camMatch[1]), Number(camMatch[2]), Number(camMatch[3]));
  orbit.update();
}

studio.ceiling.visible = false;
statusEl.textContent = 'Ready — Sample Studio';

const clock = new THREE.Clock();
const forward = new THREE.Vector3();
const right = new THREE.Vector3();

function animate() {
  requestAnimationFrame(animate);
  const dt = Math.min(clock.getDelta(), 0.05);

  if (viewMode === 'walk') {
    const speed = (walkKeys.has('shift') ? 3.2 : 1.6) * dt;
    camera.getWorldDirection(forward);
    forward.y = 0;
    forward.normalize();
    right.crossVectors(forward, THREE.Object3D.DEFAULT_UP).normalize();
    const move = new THREE.Vector3();
    if (walkKeys.has('w') || walkKeys.has('arrowup')) move.addScaledVector(forward, speed);
    if (walkKeys.has('s') || walkKeys.has('arrowdown')) move.addScaledVector(forward, -speed);
    if (walkKeys.has('d') || walkKeys.has('arrowright')) move.addScaledVector(right, speed);
    if (walkKeys.has('a') || walkKeys.has('arrowleft')) move.addScaledVector(right, -speed);
    if (move.lengthSq() > 0) {
      camera.position.add(move);
      orbit.target.add(move);
    }
  } else if (viewMode === 'dollhouse' && !customModel) {
    // Auto-hide ceiling and front-blocking walls for a crisp cutaway dollhouse view
    studio.ceiling.visible = camera.position.y < studio.height - 0.15 && sourceMode !== 'scan';
    for (const w of studio.walls) {
      if (sourceMode === 'scan') {
        w.object.visible = false;
        continue;
      }
      const wallMidX = w.spec.origin.x + w.spec.u.x * (w.spec.length * 0.5);
      const wallMidZ = w.spec.origin.z + w.spec.u.z * (w.spec.length * 0.5);
      const toCamX = camera.position.x - wallMidX;
      const toCamZ = camera.position.z - wallMidZ;
      // Hide wall if camera is behind its exterior face
      const facing = toCamX * w.spec.n.x + toCamZ * w.spec.n.z;
      w.object.visible = facing >= -0.05;
    }
  }

  orbit.update();
  renderer.render(scene, camera);
  camReadoutEl.textContent = `x ${camera.position.x.toFixed(2)}  y ${camera.position.y.toFixed(2)}  z ${camera.position.z.toFixed(2)}`;
}
animate();
