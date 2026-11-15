// Tiny DOM helpers. `h` builds elements with textContent only (no innerHTML), so any data
// that reaches the page through it is escaped by construction.

/**
 * @param {string} tag
 * @param {Record<string, any>} [attrs] `class`, `dataset`, `on<Event>` handlers, aria-* and plain attributes;
 *   `false`/`null`/`undefined` values are skipped, `true` sets an empty attribute.
 * @param {...(Node|string|null|undefined|false)} children
 */
export function h(tag, attrs = {}, ...children) {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value === false || value === null || value === undefined) continue;
    if (key === 'class') element.className = value;
    else if (key === 'dataset') Object.assign(element.dataset, value);
    else if (key === 'text') element.textContent = value;
    else if (/^on[A-Z]/.test(key)) element.addEventListener(key.slice(2).toLowerCase(), value);
    else element.setAttribute(key, value === true ? '' : String(value));
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    element.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return element;
}

const SVG_NS = 'http://www.w3.org/2000/svg';

/** Icon from the sprite (static/icons/sprite.svg); `name` is the symbol id without the `pp-` prefix. */
export function icon(name, size = '') {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', `pp-icon${size ? ` pp-icon-${size}` : ''}`);
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  const use = document.createElementNS(SVG_NS, 'use');
  use.setAttribute('href', `/static/icons/sprite.svg#pp-${name}`);
  svg.append(use);
  return svg;
}

/** Replaces the icon inside `host` (for toggles such as sun/moon). */
export function setIcon(host, name) {
  if (!host) return;
  const use = host.querySelector('use');
  if (use) use.setAttribute('href', `/static/icons/sprite.svg#pp-${name}`);
}

/** Event delegation: `delegate(root, 'click', '[data-action]', (event, element) => ...)`. */
export function delegate(root, type, selector, handler) {
  const listener = event => {
    const element = event.target instanceof Element ? event.target.closest(selector) : null;
    if (element && root.contains(element)) handler(event, element);
  };
  root.addEventListener(type, listener);
  return () => root.removeEventListener(type, listener);
}
