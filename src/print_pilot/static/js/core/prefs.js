// Per-viewer preferences in localStorage. Reads and writes never throw: storage can be
// blocked (private window, cleared site data) and the shell must still render.

export const PREF_KEYS = {
  theme: 'printpilot_theme',
  rail: 'printpilot_rail',
  density: 'printpilot_density',
};

export function getPref(key, fallback = null) {
  try {
    const value = window.localStorage.getItem(key);
    return value === null ? fallback : value;
  } catch (error) {
    return fallback;
  }
}

export function setPref(key, value) {
  try {
    window.localStorage.setItem(key, String(value));
    return true;
  } catch (error) {
    return false;
  }
}

export function prefersReducedMotion() {
  try {
    return !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  } catch (error) {
    return false;
  }
}

/** Applies theme to <html>; returns the effective theme ('light' | 'dark'). */
export function applyTheme(theme, root = document.documentElement) {
  const effective = theme === 'dark' ? 'dark' : 'light';
  root.classList.toggle('dark', effective === 'dark');
  return effective;
}

export function readTheme() {
  const saved = getPref(PREF_KEYS.theme);
  if (saved === 'dark' || saved === 'light') return saved;
  try {
    return window.matchMedia?.('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  } catch (error) {
    return 'light';
  }
}

export function applyDensity(density, root = document.documentElement) {
  const effective = density === 'compact' ? 'compact' : 'comfortable';
  if (effective === 'compact') root.setAttribute('data-density', 'compact');
  else root.removeAttribute('data-density');
  return effective;
}

export function readDensity() {
  return getPref(PREF_KEYS.density) === 'compact' ? 'compact' : 'comfortable';
}
