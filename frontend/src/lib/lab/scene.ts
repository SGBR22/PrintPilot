/** 3D-сборка проекта. Грузится отдельно, только когда открыли вкладку. */

import {
  ACESFilmicToneMapping,
  Box3,
  BufferAttribute,
  BufferGeometry,
  Color,
  DirectionalLight,
  GridHelper,
  Mesh,
  MeshStandardMaterial,
  PCFShadowMap,
  PerspectiveCamera,
  PlaneGeometry,
  PMREMGenerator,
  Raycaster,
  Scene,
  ShadowMaterial,
  Vector2,
  Vector3,
  WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { TransformControls } from 'three/examples/jsm/controls/TransformControls.js';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';

import type { ScenePart } from '$lib/api/client';

import { arrange } from './scene-layout';

export interface ScenePiece {
  /** Деталь и номер копии. */
  key: string;
  /** Одинаковый источник — общая геометрия. */
  source: string;
  mesh: Float32Array<ArrayBuffer>;
  done: boolean;
  color: string | null;
  place?: Pick<ScenePart, 'position' | 'rotation'>;
}

export interface Selected {
  key: string;
  /** Габариты модели, мм. */
  size: [number, number, number];
}

type Place = Pick<ScenePart, 'position' | 'rotation'>;
type Piece = Mesh<BufferGeometry, MeshStandardMaterial>;

const TENTH_DEGREE = Math.PI / 1800;

export function createScene(
  canvas: HTMLCanvasElement,
  { onselect, onplace }: { onselect: (selected: Selected | null) => void; onplace: (key: string, place: Place) => void },
) {
  const renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  renderer.toneMapping = ACESFilmicToneMapping;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = PCFShadowMap;

  const scene = new Scene();
  const pmrem = new PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04);
  scene.environment = environment.texture;
  scene.environmentIntensity = 0.55;
  room.dispose();
  pmrem.dispose();

  const camera = new PerspectiveCamera(32, 1, 1, 20_000);
  camera.up.set(0, 0, 1);
  const sun = new DirectionalLight(0xffffff, 2.4);
  sun.castShadow = true;
  sun.shadow.mapSize.set(2048, 2048);
  sun.shadow.normalBias = 0.6;
  const floor = new Mesh(new PlaneGeometry(1, 1), new ShadowMaterial({ opacity: 0.28 }));
  floor.receiveShadow = true;
  scene.add(sun, sun.target, floor);
  let grid: GridHelper | null = null;

  const orbit = new OrbitControls(camera, canvas);
  const gizmo = new TransformControls(camera, canvas);
  gizmo.setTranslationSnap(1);
  gizmo.setRotationSnap(Math.PI / 12);
  gizmo.setSize(0.8);
  scene.add(gizmo.getHelper());

  const geometries = new Map<string, BufferGeometry>();
  let pieces: Piece[] = [];
  let selected: Piece | null = null;
  /** Насколько детали разведены от середины: 0 — собрано. */
  let explode = 0;
  const homes = new Map<Piece, Vector3>();

  // Кадр рисуется по изменению, а не постоянно: телефон не греется.
  let frame = 0;
  function draw(): void {
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      renderer.render(scene, camera);
    });
  }
  orbit.addEventListener('change', draw);
  gizmo.addEventListener('change', draw);

  function geometry({ source, mesh }: ScenePiece): BufferGeometry {
    let made = geometries.get(source);
    if (!made) {
      made = new BufferGeometry().setAttribute('position', new BufferAttribute(mesh, 3));
      made.computeVertexNormals();
      // Крутить деталь удобно вокруг её середины.
      made.center();
      geometries.set(source, made);
    }
    return made;
  }

  function sizeOf(piece: Piece): Vector3 {
    piece.geometry.boundingBox ?? piece.geometry.computeBoundingBox();
    return piece.geometry.boundingBox!.getSize(new Vector3());
  }

  function bounds(): Box3 {
    const box = new Box3();
    for (const piece of pieces) box.expandByObject(piece);
    return box;
  }

  function spread(): void {
    const middle = new Vector3();
    for (const home of homes.values()) middle.add(home);
    middle.divideScalar(Math.max(1, homes.size));
    for (const [piece, home] of homes) {
      piece.position.copy(home).sub(middle).multiplyScalar(1 + explode * 1.5).add(middle);
    }
    draw();
  }

  /** Стол, свет и камера под размер сборки. */
  function stage(): void {
    const box = bounds();
    if (box.isEmpty()) return;
    const [size, middle] = [box.getSize(new Vector3()), box.getCenter(new Vector3())];
    const reach = Math.max(size.x, size.y, size.z, 40);
    const side = Math.ceil((reach * 2) / 100) * 100;
    if (grid) {
      scene.remove(grid);
      grid.dispose();
    }
    grid = new GridHelper(side, 24);
    grid.rotation.x = Math.PI / 2;
    grid.position.set(middle.x, middle.y, box.min.z - 0.05);
    grid.material.transparent = true;
    grid.material.depthWrite = false;
    scene.add(grid);
    floor.scale.set(side * 3, side * 3, 1);
    floor.position.set(middle.x, middle.y, box.min.z - 0.1);
    sun.position.set(middle.x - reach * 0.8, middle.y - reach * 1.1, middle.z + reach * 1.9);
    sun.target.position.copy(middle);
    const { camera: eye } = sun.shadow;
    [eye.left, eye.right, eye.top, eye.bottom, eye.near, eye.far] = [-reach * 1.4, reach * 1.4, reach * 1.4, -reach * 1.4, 1, reach * 6];
    eye.updateProjectionMatrix();
    paint();
  }

  function look(from: 'iso' | 'front' | 'top' = 'iso'): void {
    const box = bounds();
    if (box.isEmpty()) return;
    const middle = box.getCenter(new Vector3());
    const way = { iso: [-0.55, -0.9, 0.62], front: [0, -1, 0.08], top: [0, -0.001, 1] }[from];
    const back = new Vector3(...(way as [number, number, number])).normalize();
    const right = new Vector3().crossVectors(camera.up, back).normalize();
    const above = new Vector3().crossVectors(back, right);
    // Отходим ровно настолько, чтобы в кадр вошёл каждый угол сборки.
    const tall = Math.tan((camera.fov * Math.PI) / 360) * 0.86;
    let distance = 1;
    for (let corner = 0; corner < 8; corner++) {
      const at = new Vector3(corner & 1 ? box.max.x : box.min.x, corner & 2 ? box.max.y : box.min.y, corner & 4 ? box.max.z : box.min.z).sub(middle);
      const reach = Math.max(Math.abs(at.dot(right)) / (tall * camera.aspect), Math.abs(at.dot(above)) / tall);
      distance = Math.max(distance, reach + at.dot(back));
    }
    camera.position.copy(back).multiplyScalar(distance).add(middle);
    [camera.near, camera.far] = [distance / 100, distance * 20];
    camera.updateProjectionMatrix();
    orbit.target.copy(middle);
    orbit.maxDistance = distance * 5;
    orbit.update();
    draw();
  }

  let accent = new Color('#888');
  function paint(): void {
    const style = getComputedStyle(canvas);
    accent = new Color(resolved(style.getPropertyValue('--pp-accent')));
    const line = new Color(resolved(style.getPropertyValue('--pp-ink-muted')));
    if (grid) {
      const colors = grid.geometry.getAttribute('color');
      for (let at = 0; at < colors.count; at++) colors.setXYZ(at, line.r, line.g, line.b);
      colors.needsUpdate = true;
      grid.material.opacity = 0.16;
    }
    for (const piece of pieces) {
      // Без цвета пластика деталь серая: тёмная на светлой теме, светлая на тёмной.
      piece.material.color.set((piece.userData.color as string | null) ?? (document.documentElement.dataset.theme === 'dark' ? '#c3c8d0' : '#7d8590'));
      if (piece === selected) piece.material.color.lerp(accent, 0.55);
      piece.material.emissive.copy(accent);
      piece.material.emissiveIntensity = piece === selected ? 0.35 : 0;
    }
    draw();
  }

  /** Тема задаёт цвет любой записью CSS, three понимает только rgb. */
  function resolved(value: string): string {
    const context = document.createElement('canvas').getContext('2d');
    if (!context || !value.trim()) return '#888';
    context.fillStyle = value.trim();
    context.fillRect(0, 0, 1, 1);
    const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
    return `rgb(${r}, ${g}, ${b})`;
  }

  function select(piece: Piece | null): void {
    selected = piece;
    if (piece && explode === 0) gizmo.attach(piece);
    else gizmo.detach();
    paint();
    if (!piece) return onselect(null);
    const { x, y, z } = sizeOf(piece);
    onselect({ key: piece.name, size: [x, y, z] });
  }

  function placed(piece: Piece): void {
    homes.set(piece, piece.position.clone());
    const { position: p, rotation: r } = piece;
    onplace(piece.name, {
      position: [Math.round(p.x * 10), Math.round(p.y * 10), Math.round(p.z * 10)],
      rotation: [Math.round(r.x / TENTH_DEGREE), Math.round(r.y / TENTH_DEGREE), Math.round(r.z / TENTH_DEGREE)],
    });
  }

  gizmo.addEventListener('dragging-changed', ({ value }) => {
    orbit.enabled = !value;
    // Записываем, когда деталь отпустили, а не на каждый миллиметр.
    if (!value && selected) placed(selected);
  });

  const ray = new Raycaster();
  let down: { x: number; y: number } | null = null;
  const press = ({ clientX: x, clientY: y }: PointerEvent) => (down = gizmo.dragging || gizmo.axis ? null : { x, y });
  function release({ clientX: x, clientY: y }: PointerEvent): void {
    if (!down || Math.hypot(x - down.x, y - down.y) > 6) return;
    const area = canvas.getBoundingClientRect();
    ray.setFromCamera(new Vector2(((x - area.left) / area.width) * 2 - 1, 1 - ((y - area.top) / area.height) * 2), camera);
    select((ray.intersectObjects(pieces, false)[0]?.object as Piece | undefined) ?? null);
  }
  canvas.addEventListener('pointerdown', press);
  canvas.addEventListener('pointerup', release);

  const resize = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = canvas;
    if (width === 0 || height === 0) return;
    renderer.setSize(width, height, false);
    const first = camera.aspect === 1;
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    if (first) look();
    draw();
  });
  resize.observe(canvas);

  const theme = new MutationObserver(paint);
  theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-palette', 'class', 'style'] });

  return {
    /** Заменяет состав; камера переезжает, только если просят. */
    show(next: ScenePiece[], refocus: boolean): void {
      const keep = selected?.name;
      gizmo.detach();
      for (const piece of pieces) {
        scene.remove(piece);
        piece.material.dispose();
      }
      homes.clear();
      const used = new Set(next.map((piece) => piece.source));
      for (const [source, made] of geometries) {
        if (used.has(source)) continue;
        made.dispose();
        geometries.delete(source);
      }
      pieces = next.map((data) => {
        const material = new MeshStandardMaterial({
          roughness: 0.48,
          metalness: 0.04,
          flatShading: true,
          ...(data.done ? {} : { transparent: true, opacity: 0.34, depthWrite: false }),
        });
        const piece: Piece = new Mesh(geometry(data), material);
        piece.name = data.key;
        piece.userData.color = data.color;
        piece.castShadow = data.done;
        piece.receiveShadow = data.done;
        return piece;
      });
      // Место есть у каждой: переставили одну — остальные не съезжают.
      const spots = arrange(
        pieces.map((piece) => {
          const { x, y } = sizeOf(piece);
          return [x, y];
        }),
      );
      pieces.forEach((piece, at) => {
        const place = next[at]?.place;
        piece.position.set(...(spots[at] ?? [0, 0]), sizeOf(piece).z / 2);
        if (place) {
          piece.position.fromArray(place.position.map((n) => n / 10));
          const [x, y, z] = place.rotation;
          piece.rotation.set(x * TENTH_DEGREE, y * TENTH_DEGREE, z * TENTH_DEGREE);
        }
        homes.set(piece, piece.position.clone());
        scene.add(piece);
      });
      for (const piece of pieces) piece.updateMatrixWorld();
      stage();
      if (refocus) look();
      spread();
      select(pieces.find((piece) => piece.name === keep) ?? null);
    },
    look,
    select(key: string | null): void {
      select(pieces.find((piece) => piece.name === key) ?? null);
    },
    mode(mode: 'translate' | 'rotate'): void {
      gizmo.setMode(mode);
      draw();
    },
    explode(value: number): void {
      explode = value;
      spread();
      if (selected) select(selected);
    },
    /** Поворот на четверть оборота вокруг оси стола. */
    turn(axis: 'x' | 'y' | 'z'): void {
      if (!selected) return;
      selected.rotateOnWorldAxis(new Vector3(axis === 'x' ? 1 : 0, axis === 'y' ? 1 : 0, axis === 'z' ? 1 : 0), Math.PI / 2);
      this.land();
    },
    /** Опускает деталь на стол. */
    land(): void {
      if (!selected) return;
      selected.updateMatrixWorld();
      selected.position.z -= new Box3().setFromObject(selected, true).min.z;
      placed(selected);
      draw();
    },
    dispose(): void {
      cancelAnimationFrame(frame);
      frame = -1;
      resize.disconnect();
      theme.disconnect();
      canvas.removeEventListener('pointerdown', press);
      canvas.removeEventListener('pointerup', release);
      gizmo.dispose();
      orbit.dispose();
      for (const piece of pieces) piece.material.dispose();
      for (const made of geometries.values()) made.dispose();
      grid?.dispose();
      floor.geometry.dispose();
      floor.material.dispose();
      environment.dispose();
      renderer.dispose();
      // Число контекстов WebGL ограничено, а фон темы берёт свой.
      renderer.forceContextLoss();
    },
  };
}
