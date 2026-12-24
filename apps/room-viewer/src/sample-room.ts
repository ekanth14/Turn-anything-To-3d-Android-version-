import * as THREE from 'three';

export interface RoomOpeningSpec {
  kind: 'door' | 'window';
  u0: number;
  u1: number;
  v0: number;
  v1: number;
}

export interface RoomWallSpec {
  name: string;
  origin: THREE.Vector3;
  u: THREE.Vector3;
  n: THREE.Vector3;
  length: number;
  height: number;
  thickness: number;
  openings: RoomOpeningSpec[];
}

export interface StudioSceneBundle {
  name: string;
  width: number;
  depth: number;
  height: number;
  root: THREE.Group;
  walls: { spec: RoomWallSpec; object: THREE.Group }[];
  ceiling: THREE.Object3D;
  furniture: THREE.Object3D[];
  scanProxy: THREE.Group;
  layoutWalls: RoomWallSpec[];
  dispose: () => void;
}

function addBoxMesh(
  name: string,
  sx: number,
  sy: number,
  sz: number,
  mat: THREE.Material,
  pos: THREE.Vector3,
  parent: THREE.Object3D,
): THREE.Mesh {
  const geo = new THREE.BoxGeometry(sx, sy, sz);
  const mesh = new THREE.Mesh(geo, mat);
  mesh.name = name;
  mesh.position.copy(pos);
  mesh.castShadow = true;
  mesh.receiveShadow = true;
  parent.add(mesh);
  return mesh;
}

function buildWallGroup(spec: RoomWallSpec, mat: THREE.Material): THREE.Group {
  const group = new THREE.Group();
  group.name = spec.name;
  const basis = new THREE.Matrix4().makeBasis(spec.u, new THREE.Vector3(0, 1, 0), spec.n);
  basis.setPosition(spec.origin);
  group.applyMatrix4(basis);

  const addPanel = (u0: number, u1: number, v0: number, v1: number, idx: number) => {
    const pw = u1 - u0;
    const ph = v1 - v0;
    if (pw < 0.01 || ph < 0.01) return;
    addBoxMesh(
      `${spec.name}_panel_${idx}`,
      pw,
      ph,
      spec.thickness,
      mat,
      new THREE.Vector3((u0 + u1) * 0.5, (v0 + v1) * 0.5, -spec.thickness * 0.5),
      group,
    );
  };

  let cursor = 0;
  let pi = 0;
  for (const op of [...spec.openings].sort((a, b) => a.u0 - b.u0)) {
    addPanel(cursor, op.u0, 0, spec.height, pi++);
    addPanel(op.u0, op.u1, 0, op.v0, pi++);
    addPanel(op.u0, op.u1, op.v1, spec.height, pi++);
    cursor = op.u1;
  }
  addPanel(cursor, spec.length, 0, spec.height, pi);
  return group;
}

/**
 * Original synthetic studio room (4.20 m x 3.40 m x 2.70 m) matching
 * `crates/scan-core/src/sample_bundle.rs` for out-of-the-box inspection & Blender export.
 */
export function buildSampleStudio(): StudioSceneBundle {
  const width = 4.2;
  const depth = 3.4;
  const height = 2.7;
  const hw = width * 0.5;
  const hd = depth * 0.5;

  const root = new THREE.Group();
  root.name = 'Sample_Studio';

  const matFloor = new THREE.MeshStandardMaterial({ color: 0x8d7252, roughness: 0.68, metalness: 0.0 });
  const matWall = new THREE.MeshStandardMaterial({ color: 0xdce2e8, roughness: 0.88, metalness: 0.0 });
  const matTrim = new THREE.MeshStandardMaterial({ color: 0xc2ccd6, roughness: 0.72, metalness: 0.0 });
  const matCeil = new THREE.MeshStandardMaterial({ color: 0xeaf0f5, roughness: 0.94, metalness: 0.0 });
  const matDesk = new THREE.MeshStandardMaterial({ color: 0x6b4e38, roughness: 0.52, metalness: 0.0 });
  const matMetal = new THREE.MeshStandardMaterial({ color: 0x2c3744, roughness: 0.35, metalness: 0.75 });
  const matChair = new THREE.MeshStandardMaterial({ color: 0x233c56, roughness: 0.72, metalness: 0.0 });
  const matShelf = new THREE.MeshStandardMaterial({ color: 0x4d5d6e, roughness: 0.62, metalness: 0.1 });
  const matAccent = new THREE.MeshStandardMaterial({ color: 0x1d63b8, roughness: 0.45, metalness: 0.0 });
  const matGlass = new THREE.MeshStandardMaterial({
    color: 0xaad4f5,
    roughness: 0.12,
    metalness: 0.05,
    transparent: true,
    opacity: 0.42,
  });

  const floor = addBoxMesh('Floor', width, 0.06, depth, matFloor, new THREE.Vector3(0, -0.03, 0), root);
  floor.castShadow = false;
  const ceiling = addBoxMesh('Ceiling', width, 0.06, depth, matCeil, new THREE.Vector3(0, height + 0.03, 0), root);

  const wallSpecs: RoomWallSpec[] = [
    {
      name: 'Wall_0',
      origin: new THREE.Vector3(-hw, 0, -hd),
      u: new THREE.Vector3(1, 0, 0),
      n: new THREE.Vector3(0, 0, 1),
      length: width,
      height,
      thickness: 0.12,
      openings: [{ kind: 'door', u0: 2.75, u1: 3.65, v0: 0, v1: 2.1 }],
    },
    {
      name: 'Wall_1',
      origin: new THREE.Vector3(hw, 0, -hd),
      u: new THREE.Vector3(0, 0, 1),
      n: new THREE.Vector3(-1, 0, 0),
      length: depth,
      height,
      thickness: 0.12,
      openings: [],
    },
    {
      name: 'Wall_2',
      origin: new THREE.Vector3(hw, 0, hd),
      u: new THREE.Vector3(-1, 0, 0),
      n: new THREE.Vector3(0, 0, -1),
      length: width,
      height,
      thickness: 0.12,
      openings: [{ kind: 'window', u0: 1.4, u1: 2.8, v0: 0.9, v1: 2.15 }],
    },
    {
      name: 'Wall_3',
      origin: new THREE.Vector3(-hw, 0, hd),
      u: new THREE.Vector3(0, 0, -1),
      n: new THREE.Vector3(1, 0, 0),
      length: depth,
      height,
      thickness: 0.12,
      openings: [],
    },
  ];

  const walls = wallSpecs.map(spec => {
    const object = buildWallGroup(spec, matWall);
    // Subtle window pane or door casing
    if (spec.openings.some(o => o.kind === 'window')) {
      const win = spec.openings.find(o => o.kind === 'window')!;
      addBoxMesh(
        'Window_Glass',
        win.u1 - win.u0,
        win.v1 - win.v0,
        0.02,
        matGlass,
        new THREE.Vector3((win.u0 + win.u1) * 0.5, (win.v0 + win.v1) * 0.5, -0.06),
        object,
      );
    }
    if (spec.openings.some(o => o.kind === 'door')) {
      const door = spec.openings.find(o => o.kind === 'door')!;
      addBoxMesh('Door_Jamb_L', 0.05, door.v1, 0.14, matTrim, new THREE.Vector3(door.u0, door.v1 * 0.5, -0.06), object);
      addBoxMesh('Door_Jamb_R', 0.05, door.v1, 0.14, matTrim, new THREE.Vector3(door.u1, door.v1 * 0.5, -0.06), object);
      addBoxMesh('Door_Header', door.u1 - door.u0 + 0.05, 0.05, 0.14, matTrim, new THREE.Vector3((door.u0 + door.u1) * 0.5, door.v1, -0.06), object);
    }
    root.add(object);
    return { spec, object };
  });

  // Furniture_Desk_0
  const desk = new THREE.Group();
  desk.name = 'Furniture_Desk_0';
  desk.position.set(-0.2, 0, -0.45);
  addBoxMesh('Desk_Top', 1.4, 0.045, 0.7, matDesk, new THREE.Vector3(0, 0.7275, 0), desk);
  for (const [lx, lz] of [[-0.62, -0.28], [0.62, -0.28], [-0.62, 0.28], [0.62, 0.28]]) {
    addBoxMesh('Desk_Leg', 0.045, 0.705, 0.045, matMetal, new THREE.Vector3(lx, 0.3525, lz), desk);
  }
  // Monitor & laptop prop on desk
  addBoxMesh('Monitor_Stand', 0.18, 0.02, 0.16, matMetal, new THREE.Vector3(0, 0.76, -0.18), desk);
  addBoxMesh('Monitor_Neck', 0.04, 0.24, 0.03, matMetal, new THREE.Vector3(0, 0.87, -0.21), desk);
  addBoxMesh('Monitor_Screen', 0.62, 0.36, 0.025, matMetal, new THREE.Vector3(0, 1.01, -0.19), desk);
  addBoxMesh('Monitor_Glow', 0.58, 0.32, 0.005, matAccent, new THREE.Vector3(0, 1.01, -0.175), desk);
  root.add(desk);

  // Furniture_Chair_0
  const chair = new THREE.Group();
  chair.name = 'Furniture_Chair_0';
  chair.position.set(0.06, 0, 0.415);
  addBoxMesh('Chair_Seat', 0.48, 0.06, 0.46, matChair, new THREE.Vector3(0, 0.46, 0), chair);
  addBoxMesh('Chair_Back', 0.46, 0.44, 0.05, matChair, new THREE.Vector3(0, 0.68, 0.21), chair);
  addBoxMesh('Chair_Stem', 0.05, 0.43, 0.05, matMetal, new THREE.Vector3(0, 0.215, 0), chair);
  addBoxMesh('Chair_Base', 0.52, 0.035, 0.52, matMetal, new THREE.Vector3(0, 0.0175, 0), chair);
  root.add(chair);

  // Furniture_Storage_0
  const shelf = new THREE.Group();
  shelf.name = 'Furniture_Storage_0';
  shelf.position.set(1.65, 0, 1.0);
  addBoxMesh('Shelf_Left', 0.03, 1.85, 0.9, matShelf, new THREE.Vector3(-0.285, 0.925, 0), shelf);
  addBoxMesh('Shelf_Right', 0.03, 1.85, 0.9, matShelf, new THREE.Vector3(0.285, 0.925, 0), shelf);
  for (let i = 0; i < 5; i++) {
    addBoxMesh(`Shelf_Board_${i}`, 0.54, 0.025, 0.88, matDesk, new THREE.Vector3(0, 0.08 + i * 0.42, 0), shelf);
  }
  root.add(shelf);

  // Synthetic scan overlay proxy (point-cloud / amber coverage dots representing ARCore depth)
  const scanProxy = new THREE.Group();
  scanProxy.name = 'Reference_Scan_Proxy';
  const pts: number[] = [];
  const cols: number[] = [];
  const amber = new THREE.Color(0xd98218);
  const teal = new THREE.Color(0x3ea876);
  const cobalt = new THREE.Color(0x1d63b8);
  for (let x = -hw + 0.1; x <= hw - 0.1; x += 0.22) {
    for (let y = 0.1; y <= height - 0.1; y += 0.22) {
      pts.push(x, y, -hd + 0.02, x, y, hd - 0.02);
      const c1 = y > 1.0 ? teal : amber;
      cols.push(c1.r, c1.g, c1.b, cobalt.r, cobalt.g, cobalt.b);
    }
  }
  for (let z = -hd + 0.1; z <= hd - 0.1; z += 0.22) {
    for (let x = -hw + 0.1; x <= hw - 0.1; x += 0.22) {
      pts.push(x, 0.02, z);
      cols.push(teal.r, teal.g, teal.b);
    }
  }
  const pcGeo = new THREE.BufferGeometry();
  pcGeo.setAttribute('position', new THREE.Float32BufferAttribute(pts, 3));
  pcGeo.setAttribute('color', new THREE.Float32BufferAttribute(cols, 3));
  const pcMat = new THREE.PointsMaterial({ size: 0.055, vertexColors: true });
  scanProxy.add(new THREE.Points(pcGeo, pcMat));
  scanProxy.visible = false;
  root.add(scanProxy);

  const dispose = () => {
    root.traverse(obj => {
      if (obj instanceof THREE.Mesh || obj instanceof THREE.Points) {
        obj.geometry.dispose();
        const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
        mats.forEach(m => m.dispose());
      }
    });
  };

  return {
    name: 'Sample Studio',
    width,
    depth,
    height,
    root,
    walls,
    ceiling,
    furniture: [desk, chair, shelf],
    scanProxy,
    layoutWalls: wallSpecs,
    dispose,
  };
}
