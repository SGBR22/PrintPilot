// View Transitions wrapper with a graceful fallback (plan 4.5). The window runs on
// WebView2/Chromium, where the API exists; elsewhere the update simply runs immediately.
// With prefers-reduced-motion the cross-fade stays and movement is dropped in CSS.

const GUARD_MS = 150;

export function supportsViewTransitions(doc = document) {
  return typeof doc.startViewTransition === 'function';
}

/**
 * Runs `update` inside a view transition when available.
 * @param {() => void | Promise<void>} update DOM mutation (must be safe to run synchronously).
 * @param {{kind?: 'page'|'theme', origin?: {x: number, y: number}, doc?: Document}} [options]
 * @returns {Promise<void>} resolves when the DOM update is done (not when the animation ends).
 */
export function runTransition(update, { kind = 'page', origin, doc = document } = {}) {
  if (!supportsViewTransitions(doc)) {
    try {
      return Promise.resolve(update());
    } catch (error) {
      return Promise.reject(error);
    }
  }
  const root = doc.documentElement;
  root.dataset.vt = kind;
  if (origin) {
    root.style.setProperty('--pp-vt-x', `${Math.round(origin.x)}px`);
    root.style.setProperty('--pp-vt-y', `${Math.round(origin.y)}px`);
  }
  // The browser runs the callback on the next rendered frame. A background or minimised
  // window may not render for a while, so a guard timer applies the update anyway:
  // navigation must never depend on animation frames.
  let ran = false;
  let result;
  const run = () => {
    if (ran) return result;
    ran = true;
    clearTimeout(guard);
    result = update();
    return result;
  };
  const guard = setTimeout(() => {
    try {
      run();
    } catch (error) {
      console.error(error);
    }
  }, GUARD_MS);
  const transition = doc.startViewTransition(run);
  const cleanup = () => {
    if (root.dataset.vt === kind) delete root.dataset.vt;
    root.style.removeProperty('--pp-vt-x');
    root.style.removeProperty('--pp-vt-y');
  };
  // A newer transition (or a hidden document) skips this one: that rejects `ready` and
  // `finished`, which is expected and must not surface as an unhandled rejection.
  Promise.resolve(transition.ready).catch(() => {});
  Promise.resolve(transition.finished).then(cleanup, cleanup);
  return Promise.resolve(transition.updateCallbackDone);
}
