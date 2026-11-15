// Formatting helpers for the shell. Freshness is derived from `last_seen` / `is_online`
// that the backend already provides; the UI never starts its own staleness timer.

const NETWORK_CONNECTIONS = ['moonraker', 'octoprint', 'bambu_local', 'bambu', 'bambu_cloud'];

export function isNetworked(printer) {
  return NETWORK_CONNECTIONS.includes(String(printer?.connection_type || '').toLowerCase());
}

function hasZone(text) {
  return typeof text !== 'string' || /([zZ]|[+-]\d{2}:?\d{2})$/.test(text);
}

/** "3 с назад", "5 мин назад", "2 ч назад", "3 дн назад"; null when the time is unknown. */
export function formatAgo(value, now = Date.now()) {
  if (!value) return null;
  const stamp = value instanceof Date ? value.getTime() : Date.parse(hasZone(value) ? value : `${value}Z`);
  if (Number.isNaN(stamp)) return null;
  const seconds = Math.max(0, Math.round((now - stamp) / 1000));
  if (seconds < 60) return `${seconds} с назад`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)} мин назад`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} ч назад`;
  return `${Math.floor(seconds / 86400)} дн назад`;
}

/**
 * Freshness of one printer.
 * state: 'manual' (no network module, no telemetry indicator), 'online' or 'offline'.
 */
export function printerFreshness(printer, now = Date.now()) {
  if (!isNetworked(printer)) return { state: 'manual', label: 'Ручной учёт', ago: null };
  const ago = formatAgo(printer.last_seen, now);
  if (printer.is_online) return { state: 'online', label: ago ? `Онлайн · ${ago}` : 'Онлайн', ago };
  return { state: 'offline', label: ago ? `Офлайн · ${ago}` : 'Офлайн · нет связи', ago };
}

/** Summary for the status bar: one line of text over all printers. */
export function fleetFreshness(printers, now = Date.now()) {
  const list = Array.isArray(printers) ? printers : [];
  const networked = list.filter(isNetworked);
  if (!list.length) return { state: 'empty', text: 'Принтеры не добавлены', online: 0, offline: 0 };
  if (!networked.length) return { state: 'manual', text: 'Только ручной учёт', online: 0, offline: 0 };
  const online = networked.filter(printer => printer.is_online);
  const offline = networked.length - online.length;
  if (!online.length) {
    const newest = networked.map(printer => formatAgo(printer.last_seen, now)).find(Boolean);
    return { state: 'offline', text: newest ? `Нет связи · ответ ${newest}` : 'Нет связи', online: 0, offline };
  }
  const latest = online.map(printer => formatAgo(printer.last_seen, now)).find(Boolean);
  const text = `Онлайн ${online.length} из ${networked.length}${latest ? ` · ${latest}` : ''}`;
  return { state: offline ? 'partial' : 'online', text, online: online.length, offline };
}
