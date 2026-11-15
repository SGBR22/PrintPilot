// Test DOM for frontend modules: happy-dom (dev dependency, never shipped with the app)
// plus stubs for browser APIs that happy-dom does not implement.
import { Window } from 'happy-dom';

const GLOBALS = [
  'window', 'document', 'navigator', 'localStorage', 'sessionStorage', 'HTMLElement', 'Element',
  'Node', 'Event', 'CustomEvent', 'KeyboardEvent', 'MouseEvent', 'MutationObserver',
  'requestAnimationFrame', 'cancelAnimationFrame', 'getComputedStyle', 'matchMedia',
];

/**
 * Installs a fresh DOM into globalThis and returns a handle with a `dispose()` method.
 * @param {{html?: string, url?: string, reducedMotion?: boolean}} [options]
 */
export function setupDom({ html = '<!DOCTYPE html><html><body></body></html>', url = 'http://127.0.0.1:8765/', reducedMotion = false } = {}) {
  const win = new Window({ url });
  win.document.write(html);
  const saved = new Map(GLOBALS.map(name => [name, Object.getOwnPropertyDescriptor(globalThis, name)]));

  const calls = { animate: [], viewTransitions: 0 };
  win.Element.prototype.animate = function animate(keyframes, options) {
    calls.animate.push({ element: this, keyframes, options });
    const finished = Promise.resolve();
    return { finished, cancel() {}, finish() {}, onfinish: null };
  };
  win.document.startViewTransition = update => {
    calls.viewTransitions++;
    const done = Promise.resolve(update ? update() : undefined);
    return { finished: done, ready: done, updateCallbackDone: done, skipTransition() {} };
  };
  win.matchMedia = query => ({
    media: query,
    matches: /prefers-reduced-motion/.test(query) ? reducedMotion : false,
    addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {},
  });

  for (const name of GLOBALS) {
    const value = win[name];
    if (value === undefined) continue;
    Object.defineProperty(globalThis, name, {
      value: typeof value === 'function' && !/^[A-Z]/.test(name) ? value.bind(win) : value,
      configurable: true, writable: true,
    });
  }
  globalThis.window = win;

  return {
    window: win,
    document: win.document,
    calls,
    dispose() {
      win.happyDOM?.close?.();
      for (const [name, descriptor] of saved) {
        if (descriptor) Object.defineProperty(globalThis, name, descriptor);
        else delete globalThis[name];
      }
    },
  };
}
