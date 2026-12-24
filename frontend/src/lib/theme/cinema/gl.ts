/**
 * Полноэкранный фрагментный шейдер для кинематографичных палитр.
 *
 * Без фокуса окна кадр замирает, при уменьшенном движении рисуется один раз.
 * Интерфейс важнее сцены: если окно теряет плавность, разрешение сцены
 * снижается, а на минимуме она замирает до следующего фокуса.
 */
import type { EffectQuality } from '$lib/api/types';
import { isSlow } from '$lib/theme/lite.svelte';
import { prefersReducedMotion } from '$lib/ui/motion';

const FPS = { auto: 30, eco: 20, max: 60 } as const;
const MIN_SCALE = 0.3;
const WIPE_W = 240;
const WIPE_H = 150;

const HEAD = `#version 300 es
precision highp float;precision highp int;
out vec4 o;
uniform float T,dark,busy,prog,hour;uniform vec2 R,M;uniform vec3 hit;uniform sampler2D t0,t1,wipe;
float h11(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h21(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
vec2 h22(vec2 p){vec3 q=fract(vec3(p.xyx)*vec3(.1031,.1030,.0973));q+=dot(q,q.yzx+33.33);return fract((q.xx+q.yz)*q.zy);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h21(i),h21(i+vec2(1,0)),f.x),mix(h21(i+vec2(0,1)),h21(i+1.),f.x),f.y);}
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<5;i++){s+=a*vn(p);p=mat2(1.6,1.2,-1.2,1.6)*p+3.7;a*=.5;}return s;}
vec3 aces(vec3 c){return clamp(c*(2.51*c+.03)/(c*(2.43*c+.59)+.14),0.,1.);}
`;

export interface Scene {
  frag: string;
  scale: number;
  /** Картинки t0 и t1. */
  textures?: readonly string[];
  /** Ролики t0 и t1: один файл с разным началом, секунды. */
  video?: { url: string; starts: readonly number[] };
  /** След курсора: протёртое стекло, мокрая кисть, вмятина на ткани. */
  wipe?: boolean | { width: number; fade: number };
  /** Живой слой t1: рисуется на холсте несколько раз в секунду. */
  paint?: { width: number; height: number; draw: (ctx: CanvasRenderingContext2D, time: number) => void };
  /** Ниже этой чёткости сцена не опускается, а замирает. */
  minScale?: number;
}

export interface Inputs {
  dark: () => boolean;
  busy: () => boolean;
  motion: () => boolean;
  cursor: () => boolean;
  speed: () => number;
  quality: () => EffectQuality;
  /** Ход печати от 0 до 1; -1 — ничего не печатается. */
  progress?: () => number;
  /** Первый кадр с картинкой готов. */
  ready?: () => void;
  /** Когда сцене двигаться; без ответа — пока окно в фокусе. */
  awake?: () => boolean;
}

/** Запускает сцену и возвращает функцию остановки. */
export function runScene(canvas: HTMLCanvasElement, scene: Scene, inputs: Inputs): () => void {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'high-performance' });
  if (!gl) return () => {}; // без WebGL остаётся фон палитры

  const program = gl.createProgram();
  const shaders = (
    [
      [
        gl.VERTEX_SHADER,
        '#version 300 es\nvoid main(){gl_Position=vec4(vec2(gl_VertexID==1?3:-1,gl_VertexID==2?3:-1),0,1);}',
      ],
      [gl.FRAGMENT_SHADER, HEAD + scene.frag],
    ] as const
  ).map(([type, source]) => {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
    return shader;
  });
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.error('Сцена палитры не собралась', gl.getShaderInfoLog(shaders[1]!));
    return () => {};
  }
  gl.useProgram(program);
  const at = (name: string) => gl.getUniformLocation(program, name);
  const u = { T: at('T'), R: at('R'), M: at('M'), dark: at('dark'), busy: at('busy'), prog: at('prog'), hour: at('hour'), hit: at('hit') };

  let stopped = false;
  const quality = inputs.quality();
  const minScale = scene.minScale ?? MIN_SCALE;
  let scale = Math.max(minScale, scene.scale * (quality === 'eco' ? 0.6 : 1));
  let usual = 16;
  let best = Infinity;
  let raf = 0;
  let last = 0;
  let previous = 0;
  let slow = 0;
  let time = 40;
  const pointer = { x: 0.6, y: 0.5 };
  const target = { ...pointer };
  let busy = inputs.busy() ? 1 : 0;
  let progress = inputs.progress?.() ?? -1;
  const hit = { x: 0, y: 0, at: -99 };

  function texture(unit: number): WebGLTexture {
    const tex = gl!.createTexture();
    gl!.activeTexture(gl!.TEXTURE0 + unit);
    gl!.bindTexture(gl!.TEXTURE_2D, tex);
    gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, 1, 1, 0, gl!.RGBA, gl!.UNSIGNED_BYTE, new Uint8Array(4));
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_WRAP_S, gl!.MIRRORED_REPEAT);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_WRAP_T, gl!.CLAMP_TO_EDGE);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_MIN_FILTER, gl!.LINEAR);
    return tex;
  }

  let waiting = scene.textures?.length ?? 0;
  scene.textures?.forEach((url, unit) => {
    gl.uniform1i(at(`t${unit}`), unit);
    texture(unit);
    const image = new Image();
    image.onload = () => {
      if (stopped) return;
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
      gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      waiting -= 1;
      draw();
      if (waiting === 0) inputs.ready?.();
    };
    image.src = url;
  });

  const videos = (scene.video?.starts ?? []).map((start, unit) => {
    gl.uniform1i(at(`t${unit}`), unit);
    texture(unit);
    const video = document.createElement('video');
    video.muted = true;
    video.loop = true;
    video.playsInline = true;
    video.src = scene.video!.url;
    video.currentTime = start;
    video.onloadeddata = () => {
      if (!stopped) draw();
    };
    return video;
  });

  const layer = scene.paint ? document.createElement('canvas').getContext('2d') : null;
  let painted = -1;
  if (layer && scene.paint) {
    layer.canvas.width = scene.paint.width;
    layer.canvas.height = scene.paint.height;
    gl.uniform1i(at('t1'), 1);
    texture(1);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  }

  const brush = typeof scene.wipe === 'object' ? scene.wipe : { width: 13, fade: 0.012 };
  const wipe = scene.wipe ? document.createElement('canvas').getContext('2d') : null;
  let trace: { x: number; y: number } | null = null;
  if (wipe) {
    wipe.canvas.width = WIPE_W;
    wipe.canvas.height = WIPE_H;
    wipe.fillRect(0, 0, WIPE_W, WIPE_H);
    wipe.lineCap = 'round';
    gl.uniform1i(at('wipe'), 2);
    texture(2);
  }

  function draw(): void {
    const w = Math.max(1, Math.round(window.innerWidth * scale));
    const h = Math.max(1, Math.round(window.innerHeight * scale));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      gl!.viewport(0, 0, w, h);
    }
    videos.forEach((video, unit) => {
      if (video.readyState < 2) return;
      gl!.activeTexture(gl!.TEXTURE0 + unit);
      gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, video);
    });
    if (layer && Math.abs(time - painted) > 0.12) {
      painted = time;
      scene.paint!.draw(layer, time);
      gl!.activeTexture(gl!.TEXTURE1);
      gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, layer.canvas);
      gl!.generateMipmap(gl!.TEXTURE_2D);
    }
    if (wipe) {
      gl!.activeTexture(gl!.TEXTURE2);
      gl!.texImage2D(gl!.TEXTURE_2D, 0, gl!.RGBA, gl!.RGBA, gl!.UNSIGNED_BYTE, wipe.canvas);
    }
    gl!.uniform1f(u.T, time);
    gl!.uniform2f(u.R, w, h);
    gl!.uniform2f(u.M, pointer.x, pointer.y);
    gl!.uniform1f(u.dark, inputs.dark() ? 1 : 0);
    gl!.uniform1f(u.busy, busy);
    gl!.uniform1f(u.prog, progress);
    const clock = new Date();
    gl!.uniform1f(u.hour, clock.getHours() + clock.getMinutes() / 60);
    gl!.uniform3f(u.hit, hit.x, hit.y, hit.at);
    gl!.drawArrays(gl!.TRIANGLES, 0, 3);
  }

  function tick(now: number): void {
    raf = requestAnimationFrame(tick);
    const frame = now - previous;
    previous = now;
    // Кадр дольше 400 мс — система придержала окно, это не нагрузка.
    if (frame < 400) {
      usual += (frame - usual) * 0.1;
      best = Math.min(best, usual);
      slow = isSlow(frame, best) ? slow + 1 : Math.max(0, slow - 0.25);
    }
    if (slow > 12 && quality !== 'max') {
      slow = 0;
      if (scale <= minScale) return pause();
      scale = Math.max(minScale, scale * 0.75);
    }
    const dt = now - last;
    if (dt < 1000 / FPS[quality] - 3) return;
    last = now;
    time += (Math.min(dt, 100) / 1000) * inputs.speed();
    pointer.x += (target.x - pointer.x) * 0.07;
    pointer.y += (target.y - pointer.y) * 0.07;
    busy += ((inputs.busy() ? 1 : 0) - busy) * 0.03;
    progress = inputs.progress?.() ?? -1;
    if (wipe) {
      wipe.fillStyle = `rgb(0 0 0 / ${brush.fade})`;
      wipe.fillRect(0, 0, WIPE_W, WIPE_H);
    }
    draw();
  }

  function pause(): void {
    cancelAnimationFrame(raf);
    raf = 0;
    for (const video of videos) video.pause();
  }

  function sync(): void {
    pause();
    slow = 0;
    previous = performance.now();
    if (!inputs.motion() || prefersReducedMotion() || !(inputs.awake?.() ?? document.hasFocus())) return draw();
    for (const video of videos) void video.play().catch(() => {});
    raf = requestAnimationFrame(tick);
  }

  function onMove(event: PointerEvent): void {
    if (!inputs.cursor()) return;
    target.x = event.clientX / window.innerWidth;
    target.y = event.clientY / window.innerHeight;
    if (!wipe || !raf) return;
    const to = { x: target.x * WIPE_W, y: target.y * WIPE_H };
    wipe.strokeStyle = 'rgb(255 255 255 / 0.5)';
    wipe.lineWidth = brush.width;
    wipe.beginPath();
    wipe.moveTo((trace ?? to).x, (trace ?? to).y);
    wipe.lineTo(to.x, to.y);
    wipe.stroke();
    trace = to;
  }

  function onDown(event: PointerEvent): void {
    if (!inputs.cursor()) return;
    hit.x = event.clientX / window.innerWidth;
    hit.y = event.clientY / window.innerHeight;
    hit.at = time;
  }

  // Смена темы и настройки движения приходит атрибутами корня.
  const watcher = new MutationObserver(sync);
  watcher.observe(document.documentElement, { attributeFilter: ['data-theme', 'data-motion'] });
  window.addEventListener('pointermove', onMove, { passive: true, capture: true });
  window.addEventListener('pointerdown', onDown, { passive: true, capture: true });
  window.addEventListener('focus', sync);
  window.addEventListener('blur', sync);
  window.addEventListener('resize', draw);
  sync();
  if (waiting === 0) inputs.ready?.();

  return () => {
    stopped = true;
    pause();
    for (const video of videos) video.removeAttribute('src');
    watcher.disconnect();
    window.removeEventListener('pointermove', onMove, { capture: true });
    window.removeEventListener('pointerdown', onDown, { capture: true });
    window.removeEventListener('focus', sync);
    window.removeEventListener('blur', sync);
    window.removeEventListener('resize', draw);
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  };
}
