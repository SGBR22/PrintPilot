// Status bar: database state, telemetry freshness, theme, density. Markup lives in
// index.html; this module only updates it. Telemetry text comes from `last_seen`/`is_online`
// supplied by the backend (no own timers) and never shows stale "live" numbers.
import { fleetFreshness } from '../core/format.js';
import { setIcon } from '../core/dom.js';

const DB_STATES = new Set(['checking', 'ok', 'partial', 'offline']);

export function createStatusBar(root = document) {
  const q = selector => root.querySelector(selector);
  const dbButton = q('#backend-status-badge');
  const dbText = q('#backend-status-db');
  const telemetry = q('#pp-status-telemetry');
  const telemetryText = q('#pp-status-telemetry-text');
  const themeButton = q('#theme-toggle-btn');
  const themeText = q('#theme-toggle-text');
  const themeIcon = q('#theme-toggle-icon');
  const densityButton = q('#pp-density-btn');
  const densityText = q('#pp-density-text');

  return {
    /** @param {{state: 'checking'|'ok'|'partial'|'offline', text: string, title?: string, label?: string}} db */
    setDb({ state, text, title, label }) {
      if (dbButton) {
        dbButton.dataset.state = DB_STATES.has(state) ? state : 'checking';
        if (title) dbButton.title = title;
        if (label) dbButton.setAttribute('aria-label', label);
      }
      if (dbText) dbText.textContent = text;
    },
    setTelemetry(printers, now = Date.now()) {
      const summary = fleetFreshness(printers, now);
      if (telemetry) telemetry.dataset.state = summary.state;
      if (telemetryText) telemetryText.textContent = summary.text;
      return summary;
    },
    setTheme(theme) {
      const dark = theme === 'dark';
      setIcon(themeIcon, dark ? 'sun' : 'moon');
      if (themeText) themeText.textContent = dark ? 'Светлая тема' : 'Тёмная тема';
      themeButton?.setAttribute('aria-label', dark ? 'Включить светлую тему' : 'Включить тёмную тему');
    },
    setDensity(density) {
      const compact = density === 'compact';
      if (densityText) densityText.textContent = compact ? 'Плотно' : 'Обычно';
      densityButton?.setAttribute('aria-pressed', String(compact));
    },
  };
}
