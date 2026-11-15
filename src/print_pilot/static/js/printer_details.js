import { apiJson, escapeHtml, safeColor } from './api.js';
import { openModalWithAnimation } from './kokonut_ui.js';

/**
 * Printer details window: bed mesh, temperature history, AMS and camera.
 * Every tab shows real data only; when a printer cannot provide a source the
 * tab says why instead of drawing a placeholder (AGENTS.md §1.4).
 */

const TABS = [
  { id: 'overview', label: 'Обзор', icon: 'gauge', bambuOnly: true },
  { id: 'mesh', label: 'Карта стола', icon: 'grid-3x3' },
  { id: 'temps', label: 'Температуры', icon: 'thermometer' },
  { id: 'ams', label: 'AMS', icon: 'layers' },
  { id: 'camera', label: 'Камера', icon: 'camera' },
  { id: 'raw', label: 'Все данные', icon: 'database', bambuOnly: true },
];

const state = { printerId: null, tab: 'overview', timer: null, token: 0, rawQuery: '' };

const isBambuPrinter = printer => /bambu/i.test(printer?.connection_type || '') || /bambu|p1s|x1c|p1p|a1/i.test(`${printer?.name} ${printer?.model}`);
const tabsFor = printer => TABS.filter(t => !t.bambuOnly || isBambuPrinter(printer));

const $ = id => document.getElementById(id);

function stopTimer() {
  if (state.timer) clearInterval(state.timer);
  state.timer = null;
}

export function closePrinterDetails() {
  stopTimer();
  state.printerId = null;
  state.token += 1;
}

export function openPrinterDetails(printerId, appState) {
  const printer = (appState.printers || []).find(p => String(p.id) === String(printerId));
  if (!printer) return;
  state.printerId = printer.id;
  $('printer-details-title').textContent = printer.name;
  $('printer-details-subtitle').textContent = printer.model || printer.kinematics || '';
  openModalWithAnimation('modal-printer-details');
  const available = tabsFor(printer).map(t => t.id);
  if (!available.includes(state.tab)) state.tab = available[0];
  selectPrinterDetailsTab(state.tab, appState);
}

function currentPrinter(appState) {
  return ((appState || window.__APP_STATE__ || {}).printers || []).find(p => String(p.id) === String(state.printerId));
}

function renderTabs(printer) {
  $('printer-details-tabs').innerHTML = tabsFor(printer).map(t => `
    <button type="button" role="tab" id="pd-tab-${t.id}" aria-selected="${t.id === state.tab}"
            onclick="window.selectPrinterDetailsTab('${t.id}')"
            class="px-3 py-1.5 rounded-lg text-xs font-medium border ${t.id === state.tab ? 'bg-cyan-500/15 text-cyan-600 dark:text-cyan-400 border-cyan-500/40' : 'border-[var(--border-color)] bg-[var(--bg-surface)] text-[var(--text-muted)] hover:text-[var(--text-main)]'}">
      <i data-lucide="${t.icon}" class="w-3.5 h-3.5 inline-block align-[-2px] mr-1"></i>${t.label}
    </button>`).join('');
  window.lucide?.createIcons?.();
}

export function selectPrinterDetailsTab(tab, appState) {
  stopTimer();
  state.tab = tab;
  state.token += 1;
  const printer = currentPrinter(appState);
  renderTabs(printer);
  const body = $('printer-details-body');
  body.innerHTML = '<p class="text-xs text-[var(--text-muted)] font-mono">Загрузка…</p>';
  const token = state.token;
  const render = { overview: loadOverview, mesh: loadMesh, temps: loadTemps, ams: loadAms, camera: loadCamera, raw: loadRaw }[tab];
  render(body, printer, token).catch(error => {
    if (token === state.token) body.innerHTML = notice(error.message || 'Ошибка загрузки', true);
  });
}

function notice(text, isError = false) {
  const tone = isError ? 'border-rose-500/30 bg-rose-500/10 text-rose-500' : 'border-[var(--border-color)] bg-[var(--bg-surface)] text-[var(--text-muted)]';
  return `<div class="p-4 rounded-xl border text-xs ${tone}">${escapeHtml(text)}</div>`;
}

const fmt = (value, digits = 3) => (value == null ? '—' : Number(value).toFixed(digits));

// ---------------------------------------------------------------- bed mesh
function meshColor(value, min, max) {
  // Blue = low, green = mid, red = high, relative to the mesh's own range.
  const span = Math.max(max - min, 1e-6);
  const ratio = (value - min) / span;
  const hue = 220 - ratio * 220;
  return `hsl(${hue.toFixed(0)} 65% 38%)`;
}

async function loadMesh(body, printer, token) {
  const data = await apiJson(`/api/v1/printers/${state.printerId}/bed-mesh`);
  if (token !== state.token) return;
  if (!data.available) {
    body.innerHTML = notice(data.reason || 'Карта стола недоступна');
    return;
  }
  const { matrix, stats } = data;
  // Klipper lists rows from the front (Y min); show the back at the top like a top-down view.
  const rows = [...matrix].reverse();
  const cells = rows.map(row => `<tr>${row.map(v => `
    <td style="background:${meshColor(v, stats.min, stats.max)};color:#fff;padding:6px 8px;text-align:center;font-size:11px;min-width:54px"
        title="${fmt(v)} мм">${fmt(v, 3)}</td>`).join('')}</tr>`).join('');
  const rangeTone = stats.range > 0.3 ? 'text-rose-500' : stats.range > 0.15 ? 'text-amber-500' : 'text-emerald-500';
  body.innerHTML = `
    <div class="flex flex-wrap items-center gap-x-4 gap-y-1 mb-3 text-xs font-mono text-[var(--text-muted)]">
      <span>[ТЕЛЕМЕТРИЯ KLIPPER]</span>
      <span>Профиль: <b class="text-[var(--text-main)]">${escapeHtml(data.profile || '—')}</b></span>
      <span>Сетка: <b class="text-[var(--text-main)]">${matrix[0].length}×${matrix.length}</b></span>
    </div>
    <div class="overflow-x-auto"><table role="img" aria-label="Карта высот стола, вид сверху" style="border-collapse:collapse;margin:0 auto">${cells}</table></div>
    <div class="flex items-center justify-between mt-1 text-[10px] text-[var(--text-muted)] font-mono"><span>← X min</span><span>↑ задняя сторона (Y max)</span><span>X max →</span></div>
    <div class="grid grid-cols-4 gap-2 mt-4 text-xs">
      ${[['Мин', stats.min], ['Макс', stats.max], ['Среднее', stats.mean], ['Разброс', stats.range]].map(([label, v], i) => `
        <div class="p-2 rounded-lg border border-[var(--border-color)] bg-[var(--bg-surface)]">
          <div class="text-[var(--text-muted)]">${label}</div>
          <div class="font-mono font-bold ${i === 3 ? rangeTone : 'text-[var(--text-main)]'}">${fmt(v)} мм</div>
        </div>`).join('')}
    </div>
    <p class="mt-3 text-[11px] text-[var(--text-muted)]">Цвет показывает высоту относительно крайних значений карты: синий — ниже, красный — выше. Разброс до 0,15 мм — ровный стол.</p>`;
}

// ---------------------------------------------------------- temperatures
function polyline(points, color, dashed = false) {
  if (points.length < 2) return '';
  return `<polyline fill="none" stroke="${color}" stroke-width="2" ${dashed ? 'stroke-dasharray="4 4" opacity="0.6"' : ''} points="${points.map(p => p.join(',')).join(' ')}"/>`;
}

function renderTempChart(samples) {
  const W = 640, H = 240, L = 40, R = 10, T = 10, B = 24;
  const times = samples.map(s => Date.parse(s.t));
  const t0 = times[0], t1 = times[times.length - 1];
  const values = samples.flatMap(s => [s.hotend, s.hotend_target, s.bed, s.bed_target]).filter(v => v != null);
  const top = Math.max(60, Math.ceil(Math.max(...values) / 20) * 20);
  const x = t => L + ((t - t0) / Math.max(t1 - t0, 1)) * (W - L - R);
  const y = v => T + (1 - v / top) * (H - T - B);
  const series = key => samples
    .map((s, i) => (s[key] == null ? null : [x(times[i]).toFixed(1), y(s[key]).toFixed(1)]))
    .filter(Boolean);
  const grid = [0, 0.25, 0.5, 0.75, 1].map(f => {
    const v = Math.round(top * f);
    return `<line x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}" stroke="currentColor" opacity="0.12"/><text x="${L - 6}" y="${y(v) + 4}" text-anchor="end" font-size="10" fill="currentColor" opacity="0.6">${v}°</text>`;
  }).join('');
  const clock = ms => new Date(ms).toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' });
  return `
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-label="График температур сопла и стола" class="w-full text-[var(--text-main)]" style="max-height:280px">
      ${grid}
      <text x="${L}" y="${H - 6}" font-size="10" fill="currentColor" opacity="0.6">${clock(t0)}</text>
      <text x="${W - R}" y="${H - 6}" text-anchor="end" font-size="10" fill="currentColor" opacity="0.6">${clock(t1)}</text>
      ${polyline(series('hotend_target'), '#f59e0b', true)}${polyline(series('bed_target'), '#06b6d4', true)}
      ${polyline(series('hotend'), '#f59e0b')}${polyline(series('bed'), '#06b6d4')}
    </svg>
    <div class="flex gap-4 mt-2 text-[11px] font-mono text-[var(--text-muted)]">
      <span><span style="color:#f59e0b">━</span> Сопло</span><span><span style="color:#06b6d4">━</span> Стол</span><span>╌ целевая</span>
    </div>`;
}

async function refreshTemps(body, token) {
  const data = await apiJson(`/api/v1/printers/${state.printerId}/temperature-history`);
  if (token !== state.token) return;
  if (data.samples.length < 2) {
    body.innerHTML = notice('Данных пока мало. История копится при каждой синхронизации телеметрии (кнопка обновления на карточке принтера) и сбрасывается при перезапуске.');
    return;
  }
  const last = data.samples[data.samples.length - 1];
  body.innerHTML = `
    <div class="flex flex-wrap gap-x-4 mb-3 text-xs font-mono text-[var(--text-muted)]">
      <span>[ТЕЛЕМЕТРИЯ]</span>
      <span>Сопло: <b class="text-[var(--text-main)]">${fmt(last.hotend, 1)}°C</b></span>
      <span>Стол: <b class="text-[var(--text-main)]">${fmt(last.bed, 1)}°C</b></span>
      <span>Точек: ${data.samples.length}</span>
    </div>
    ${renderTempChart(data.samples)}
    <p class="mt-2 text-[11px] text-[var(--text-muted)]">${escapeHtml(data.note)}</p>`;
}

async function loadTemps(body, printer, token) {
  await refreshTemps(body, token);
  state.timer = setInterval(() => refreshTemps(body, token).catch(() => {}), 5000);
}

// -------------------------------------------------------------------- AMS
async function loadAms(body, printer, token) {
  const isBambu = /bambu/i.test(printer?.connection_type || '') || /bambu|p1s|x1c/i.test(`${printer?.name} ${printer?.model}`);
  if (!isBambu) {
    body.innerHTML = notice('AMS есть только у принтеров Bambu Lab.');
    return;
  }
  const data = await apiJson(`/api/v1/printers/${state.printerId}/bambu/ams`);
  if (token !== state.token) return;
  const trays = data.trays || [];
  if (!data.is_online || !trays.length) {
    body.innerHTML = notice(data.is_online ? 'Принтер не сообщил состояние AMS.' : 'Нет связи с принтером. Состояние AMS неизвестно.');
    return;
  }
  body.innerHTML = `
    <div class="mb-3 text-xs font-mono text-[var(--text-muted)]">[ТЕЛЕМЕТРИЯ P1S]</div>
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
      ${trays.map(t => {
        const empty = t.state === 'empty';
        const remain = t.remain_percent;
        return `
        <div class="p-3 rounded-xl border ${t.is_active ? 'border-cyan-500/60' : 'border-[var(--border-color)]'} bg-[var(--bg-surface)] text-xs">
          <div class="flex items-center justify-between mb-2">
            <b class="font-mono text-[var(--text-main)]">${escapeHtml(t.slot_label)}</b>
            ${t.is_active ? '<span class="text-[10px] text-cyan-500 font-mono">АКТИВЕН</span>' : ''}
          </div>
          <div style="height:22px;border-radius:6px;border:1px solid var(--border-color);background:${empty ? 'transparent' : safeColor(t.color_hex)}"></div>
          <div class="mt-2 font-mono text-[var(--text-main)]">${empty ? 'Пусто' : escapeHtml(t.material || '—')}</div>
          <div class="text-[var(--text-muted)] truncate">${escapeHtml(t.sub_brand || '')}</div>
          ${empty ? '' : `<div class="mt-1 font-mono text-[var(--text-muted)]">Остаток: ${remain == null ? '—' : remain + '%'}</div>`}
          ${t.matched_spool_brand ? `<div class="mt-1 text-[10px] text-emerald-500 truncate">Склад: ${escapeHtml(t.matched_spool_brand)} ${escapeHtml(t.matched_spool_material || '')}</div>` : ''}
        </div>`;
      }).join('')}
    </div>`;
}

// ----------------------------------------------------------------- camera
async function loadCamera(body, printer, token) {
  const info = await apiJson(`/api/v1/printers/${state.printerId}/camera`);
  if (token !== state.token) return;
  if (!info.available) {
    body.innerHTML = notice(info.reason || 'Камера недоступна');
    return;
  }
  body.innerHTML = `
    <div class="mb-2 text-xs font-mono text-[var(--text-muted)]">[MOONRAKER WEBCAM] · снимок обновляется каждые 3 с</div>
    <img id="printer-camera-frame" alt="Снимок с камеры принтера" class="w-full rounded-xl border border-[var(--border-color)] bg-black" style="min-height:200px;object-fit:contain">
    <p id="printer-camera-error" class="hidden mt-2 text-xs text-rose-500"></p>`;
  const frame = $('printer-camera-frame');
  const error = $('printer-camera-error');
  frame.onload = () => error.classList.add('hidden');
  frame.onerror = () => {
    error.textContent = 'Камера не отвечает или не настроена в Moonraker.';
    error.classList.remove('hidden');
  };
  const refresh = () => { frame.src = `/api/v1/printers/${state.printerId}/camera/snapshot?ts=${Date.now()}`; };
  refresh();
  state.timer = setInterval(refresh, 3000);
}

// --------------------------------------------------------------- overview
const MODULE_NAMES = {
  ota: 'Основная прошивка (OTA)', esp32: 'Wi-Fi модуль (ESP32)', mc: 'Материнская плата (MC)',
  th: 'Голова инструмента (TH)', 'ams/0': 'AMS 1', 'ams/1': 'AMS 2', 'ams/2': 'AMS 3', 'ams/3': 'AMS 4',
};

const TONES = {
  ok: 'text-emerald-500', warn: 'text-amber-500', bad: 'text-rose-500', muted: 'text-[var(--text-muted)]',
};

function formatMinutes(minutes) {
  if (minutes == null) return '—';
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? `${h} ч ${String(m).padStart(2, '0')} мин` : `${m} мин`;
}

function clockIn(minutes) {
  return new Date(Date.now() + minutes * 60000).toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' });
}

function card(title, inner, extra = '') {
  return `<section class="p-3 rounded-xl border border-[var(--border-color)] bg-[var(--bg-surface)] ${extra}">
    <h4 class="mb-2 text-[11px] uppercase tracking-wide font-mono text-[var(--text-muted)]">${title}</h4>${inner}</section>`;
}

function fact(label, value, tone = '') {
  return `<div class="flex items-baseline justify-between gap-3 py-0.5 text-xs">
    <span class="text-[var(--text-muted)]">${label}</span>
    <b class="font-mono text-right ${tone || 'text-[var(--text-main)]'}">${value}</b></div>`;
}

function ringGauge({ label, value, target, max, color, unavailable }) {
  const R = 38, C = 2 * Math.PI * R;
  const ratio = value == null ? 0 : Math.max(0, Math.min(1, value / max));
  const targetAngle = target ? (Math.min(target, max) / max) * 360 - 90 : null;
  const tick = targetAngle == null ? '' : (() => {
    const rad = targetAngle * Math.PI / 180;
    return `<line x1="${50 + (R - 6) * Math.cos(rad)}" y1="${50 + (R - 6) * Math.sin(rad)}" x2="${50 + (R + 6) * Math.cos(rad)}" y2="${50 + (R + 6) * Math.sin(rad)}" stroke="currentColor" stroke-width="2.5"/>`;
  })();
  const centre = unavailable ? '—' : value == null ? '—' : `${value.toFixed(1)}°`;
  return `
    <div class="flex flex-col items-center text-[var(--text-main)]">
      <svg viewBox="0 0 100 100" class="w-28 h-28" role="img" aria-label="${escapeHtml(label)}: ${unavailable ? 'нет датчика' : centre}">
        <circle cx="50" cy="50" r="${R}" fill="none" stroke="currentColor" stroke-opacity="0.12" stroke-width="8"/>
        <circle cx="50" cy="50" r="${R}" fill="none" stroke="${color}" stroke-width="8" stroke-linecap="round"
                stroke-dasharray="${(C * ratio).toFixed(1)} ${C.toFixed(1)}" transform="rotate(-90 50 50)"/>
        ${tick}
        <text x="50" y="52" text-anchor="middle" font-size="15" font-weight="700" fill="currentColor" font-family="monospace">${centre}</text>
        <text x="50" y="66" text-anchor="middle" font-size="8" fill="currentColor" opacity="0.6">${unavailable ? 'нет датчика' : target ? `цель ${target.toFixed(0)}°` : 'нагрев выкл'}</text>
      </svg>
      <span class="text-xs text-[var(--text-muted)]">${escapeHtml(label)}</span>
    </div>`;
}

function bar(label, percent, color = '#06b6d4') {
  return `<div class="text-xs">
    <div class="flex justify-between mb-1"><span class="text-[var(--text-muted)]">${label}</span><b class="font-mono text-[var(--text-main)]">${percent == null ? '—' : percent + '%'}</b></div>
    <div style="height:6px;border-radius:3px;background:var(--border-color)"><div style="height:6px;border-radius:3px;width:${percent || 0}%;background:${color}"></div></div>
  </div>`;
}

function wifiBars(quality) {
  const level = quality == null ? 0 : Math.ceil(quality / 25);
  return `<span aria-hidden="true" style="display:inline-flex;align-items:flex-end;gap:2px;height:14px">${[1, 2, 3, 4].map(i =>
    `<i style="width:4px;height:${3 + i * 3}px;border-radius:1px;background:${i <= level ? '#10b981' : 'var(--border-color)'}"></i>`).join('')}</span>`;
}

function trayCard(tray) {
  const empty = tray.state === 'empty';
  const colors = tray.colors?.length > 1 ? tray.colors : [tray.color_hex];
  const swatch = colors.length > 1
    ? `linear-gradient(90deg, ${colors.map(safeColor).join(', ')})`
    : safeColor(colors[0]);
  const remain = tray.remain_percent;
  const remainTone = remain == null ? '#8b8b95' : remain < 15 ? '#f43f5e' : remain < 35 ? '#f59e0b' : '#10b981';
  const range = tray.nozzle_temp_min && tray.nozzle_temp_max ? `${tray.nozzle_temp_min}–${tray.nozzle_temp_max}°` : '—';
  return `
    <div class="p-3 rounded-xl border ${tray.is_active ? 'border-cyan-500/60' : 'border-[var(--border-color)]'} bg-[var(--bg-surface)] text-xs">
      <div class="flex items-center justify-between mb-2">
        <b class="font-mono text-[var(--text-main)]">${escapeHtml(tray.label)}</b>
        ${tray.is_active ? '<span class="text-[10px] text-cyan-500 font-mono">АКТИВЕН</span>' : ''}
      </div>
      <div style="height:20px;border-radius:6px;border:1px solid var(--border-color);background:${empty ? 'transparent' : swatch}"></div>
      ${empty ? '<div class="mt-2 text-[var(--text-muted)]">Пусто</div>' : `
        <div class="mt-2 font-mono text-[var(--text-main)]">${escapeHtml(tray.sub_brand || tray.material || '—')}${tray.rfid ? ' <span class="text-emerald-500" title="Метка RFID Bambu">● RFID</span>' : ''}</div>
        <div class="mt-2" style="height:6px;border-radius:3px;background:var(--border-color)"><div style="height:6px;border-radius:3px;width:${remain || 0}%;background:${remainTone}"></div></div>
        <div class="mt-1 flex justify-between font-mono text-[var(--text-muted)]"><span>${remain == null ? '—' : remain + '%'}</span><span>${tray.remaining_g_estimate == null ? '' : '≈' + tray.remaining_g_estimate + ' г'}</span></div>
        <div class="mt-1 text-[var(--text-muted)]">Сопло ${range}${tray.k_factor == null ? '' : ` · K ${tray.k_factor}`}</div>
        ${tray.length_m ? `<div class="text-[var(--text-muted)]">Длина нити ${tray.length_m} м</div>` : ''}`}
    </div>`;
}

function renderOverview(d) {
  if (!d.available) return notice(d.reason || 'Нет телеметрии');
  const s = d.state, j = d.job, t = d.temperatures, hw = d.hardware, net = d.network;
  const stateTone = s.gcode_state === 'RUNNING' ? 'text-emerald-500' : s.gcode_state === 'FAILED' ? 'text-rose-500' : s.gcode_state === 'PAUSE' ? 'text-amber-500' : 'text-[var(--text-main)]';
  const active = ['RUNNING', 'PREPARE', 'PAUSE'].includes(s.gcode_state);
  const errors = [
    ...(s.error ? [{ code: s.error.code, severity: 'Ошибка печати' }] : []),
    ...d.hms,
  ];

  const header = `
    <div class="p-4 rounded-xl border border-[var(--border-color)] bg-[var(--bg-surface)]">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div class="text-lg font-bold ${stateTone}">${escapeHtml(s.label || '—')}${s.stage_label && s.stage_code > 0 ? ` <span class="text-xs font-normal text-[var(--text-muted)]">· ${escapeHtml(s.stage_label)}</span>` : ''}</div>
          <div class="text-xs text-[var(--text-muted)] font-mono truncate max-w-[34rem]">${active || j.name ? escapeHtml(j.name || '—') : 'Нет активного задания'}</div>
        </div>
        <div class="text-right text-xs font-mono text-[var(--text-muted)]">
          <div>${escapeHtml(d.device.model || 'Bambu Lab')} · FW ${escapeHtml(d.device.firmware || '—')}</div>
          <div class="${d.connected ? 'text-emerald-500' : 'text-rose-500'}">${d.connected ? '● на связи' : '○ нет связи'}</div>
        </div>
      </div>
      ${active ? `
        <div class="mt-3" style="height:8px;border-radius:4px;background:var(--border-color)"><div style="height:8px;border-radius:4px;width:${j.progress || 0}%;background:#06b6d4"></div></div>
        <div class="mt-2 grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
          ${[['Прогресс', j.progress == null ? '—' : j.progress + '%'],
            ['Слой', j.layer != null && j.total_layers ? `${j.layer} / ${j.total_layers}` : '—'],
            ['Осталось', formatMinutes(j.remaining_minutes)],
            ['Закончит в', j.remaining_minutes ? clockIn(j.remaining_minutes) : '—']].map(([l, v]) => `
            <div><div class="text-[var(--text-muted)]">${l}</div><div class="font-mono font-bold text-[var(--text-main)]">${v}</div></div>`).join('')}
        </div>` : ''}
    </div>`;

  const temps = card('Температуры', `
    <div class="flex flex-wrap justify-around gap-2">
      ${ringGauge({ label: 'Сопло', value: t.nozzle.current, target: t.nozzle.target, max: 300, color: '#f59e0b' })}
      ${ringGauge({ label: 'Стол', value: t.bed.current, target: t.bed.target, max: 120, color: '#06b6d4' })}
      ${ringGauge({ label: 'Камера', value: t.chamber.current, target: null, max: 80, color: '#a78bfa', unavailable: !t.chamber.available })}
    </div>`, 'md:col-span-2');

  const fans = card('Вентиляторы', `<div class="space-y-3">
    ${bar('Обдув модели', d.fans.part)}${bar('Доп. обдув (Aux)', d.fans.aux)}${bar('Вытяжка камеры', d.fans.chamber)}${bar('Радиатор хотэнда', d.fans.heatbreak, '#f59e0b')}</div>`);

  const speed = card('Режим печати', `
    ${fact('Профиль', escapeHtml(j.speed_label || '—'))}
    ${fact('Множитель скорости', j.speed_percent == null ? '—' : j.speed_percent + '%')}
    ${fact('Идентификатор задачи', escapeHtml(String(j.task_id || '—')))}
    ${fact('Источник задания', escapeHtml(s.print_type || '—'))}
    ${fact('Код стадии', s.stage_code == null ? '—' : s.stage_code)}`);

  const hardware = card('Железо', `
    ${fact('Сопло', `${hw.nozzle_diameter ?? '—'} мм`)}
    ${fact('Материал сопла', escapeHtml(hw.nozzle_type_label || '—'))}
    ${fact('Фактор K (Pressure Advance)', hw.k_factor ?? '—')}
    ${fact('Подсветка', hw.light_on == null ? '—' : hw.light_on ? 'вкл' : 'выкл')}
    ${fact('SD-карта', hw.sdcard == null ? '—' : hw.sdcard ? 'установлена' : 'нет', hw.sdcard === false ? TONES.bad : '')}
    ${fact('Камера', !d.camera.available ? 'нет' : `${d.camera.recording ? 'запись вкл' : 'запись выкл'}${d.camera.timelapse ? ' · таймлапс' : ''}`)}`);

  const network = card('Сеть', `
    ${fact('Wi-Fi', `${wifiBars(net.wifi_quality)} <span class="ml-1">${net.wifi_dbm == null ? '—' : net.wifi_dbm + ' дБм'}</span>`)}
    ${fact('Качество сигнала', net.wifi_quality == null ? '—' : net.wifi_quality + '%')}
    ${fact('IP-адрес', escapeHtml(net.ip || '—'))}
    ${fact('Маска', escapeHtml(net.mask || '—'))}
    ${fact('Подключение', d.flags.wired_network == null ? '—' : d.flags.wired_network ? 'кабель' : 'Wi-Fi')}`);

  const flagsList = [['homed_x', 'Home X'], ['homed_y', 'Home Y'], ['homed_z', 'Home Z'], ['auto_recovery', 'Автовосстановление'],
    ['ams_auto_switch', 'Автосмена в AMS'], ['sound', 'Звуки'], ['voltage_220v', 'Питание 220 В']];
  const flags = card('Состояние и опции', `<div class="flex flex-wrap gap-1.5">${flagsList.filter(([k]) => k in d.flags).map(([k, l]) =>
    `<span class="px-2 py-0.5 rounded-md border text-[11px] font-mono ${d.flags[k] ? 'border-emerald-500/40 text-emerald-500' : 'border-[var(--border-color)] text-[var(--text-muted)]'}">${d.flags[k] ? '✓' : '✗'} ${l}</span>`).join('')}</div>`);

  const health = card('Ошибки и HMS', errors.length ? errors.map(e => `
    <div class="flex justify-between text-xs py-0.5"><b class="font-mono text-rose-500">${escapeHtml(e.code)}</b><span class="text-[var(--text-muted)]">${escapeHtml(e.severity || '')}</span></div>`).join('')
    : '<p class="text-xs text-emerald-500">Активных ошибок нет</p>');

  let amsHtml = '';
  if (d.ams.available) {
    amsHtml = d.ams.units.map(u => `
      <div class="md:col-span-2">
        <div class="flex flex-wrap items-center gap-x-4 gap-y-1 mb-2 text-xs font-mono text-[var(--text-muted)]">
          <b class="text-[var(--text-main)]">AMS ${u.id + 1}</b>
          <span>Влажность: <b class="text-[var(--text-main)]">${u.humidity_percent == null ? '—' : u.humidity_percent + '%'}</b>${u.humidity_level == null ? '' : ` (уровень ${u.humidity_level}/5)`}</span>
          <span>Температура: <b class="text-[var(--text-main)]">${u.temperature == null ? '—' : u.temperature + '°C'}</b></span>
          ${u.dry_minutes ? `<span>Сушка: ${formatMinutes(u.dry_minutes)}</span>` : ''}
          <span>Активный слот: <b class="text-[var(--text-main)]">${escapeHtml(d.ams.active_label || 'нет')}</b></span>
        </div>
        <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">${u.trays.map(trayCard).join('')}</div>
      </div>`).join('');
  }
  const external = d.external_spool ? `<div class="md:col-span-2"><div class="grid grid-cols-2 sm:grid-cols-4 gap-3">${trayCard(d.external_spool)}</div></div>` : '';

  const modules = d.firmware.modules.filter(m => m.sw_ver);
  const firmware = card('Прошивки и модули', modules.length ? `
    <div class="overflow-x-auto"><table class="w-full text-xs font-mono">
      <thead class="text-left text-[var(--text-muted)]"><tr><th class="pr-3 font-normal">Модуль</th><th class="pr-3 font-normal">Железо</th><th class="pr-3 font-normal">Прошивка</th><th class="font-normal">Серийный №</th></tr></thead>
      <tbody>${modules.map(m => `<tr class="border-t border-[var(--border-color)]">
        <td class="pr-3 py-1 text-[var(--text-main)]">${escapeHtml(MODULE_NAMES[m.name] || m.name)}</td>
        <td class="pr-3">${escapeHtml(m.hw_ver || '—')}</td><td class="pr-3 text-[var(--text-main)]">${escapeHtml(m.sw_ver)}</td><td>${escapeHtml(m.serial || '—')}</td></tr>`).join('')}</tbody>
    </table></div>
    <div class="mt-2 text-[11px] text-[var(--text-muted)]">Статус обновления: ${escapeHtml(d.firmware.update_status || '—')}</div>`
    : '<p class="text-xs text-[var(--text-muted)]">Принтер ещё не ответил на запрос версий.</p>', 'md:col-span-2');

  return `
    <div class="mb-3 text-xs font-mono text-[var(--text-muted)]">[${escapeHtml(d.source)}] · обновляется каждые 4 с</div>
    ${header}
    <div class="grid md:grid-cols-2 gap-3 mt-3">
      ${temps}${fans}${speed}${hardware}${network}${flags}${health}${amsHtml}${external}${firmware}
    </div>`;
}

async function refreshOverview(body, token) {
  const data = await apiJson(`/api/v1/printers/${state.printerId}/bambu/dashboard`);
  if (token !== state.token) return;
  body.innerHTML = renderOverview(data);
  window.lucide?.createIcons?.();
}

async function loadOverview(body, printer, token) {
  await refreshOverview(body, token);
  state.timer = setInterval(() => refreshOverview(body, token).catch(() => {}), 4000);
}

// --------------------------------------------------------------- raw data
function formatRawValue(value) {
  if (value === null) return 'null';
  if (Array.isArray(value)) return value.length ? JSON.stringify(value) : '[]';
  return String(value);
}

function renderRawRows(fields, query) {
  const needle = query.trim().toLowerCase();
  const rows = Object.entries(fields).filter(([k, v]) => !needle || k.toLowerCase().includes(needle) || formatRawValue(v).toLowerCase().includes(needle));
  const html = rows.map(([k, v]) => `
    <tr class="border-t border-[var(--border-color)]"><td class="pr-4 py-1 text-[var(--text-muted)] break-all">${escapeHtml(k)}</td>
    <td class="py-1 text-[var(--text-main)] break-all">${escapeHtml(formatRawValue(v))}</td></tr>`).join('');
  return { html: html || '<tr><td colspan="2" class="py-3 text-[var(--text-muted)]">Ничего не найдено</td></tr>', shown: rows.length };
}

async function loadRaw(body, printer, token) {
  const data = await apiJson(`/api/v1/printers/${state.printerId}/bambu/raw`);
  if (token !== state.token) return;
  if (!data.count) {
    body.innerHTML = notice('Принтер ещё не прислал данные.');
    return;
  }
  body.innerHTML = `
    <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
      <span class="text-xs font-mono text-[var(--text-muted)]">[СЫРОЙ MQTT] · полей: <b id="pd-raw-total" class="text-[var(--text-main)]">${data.count}</b> · показано: <b id="pd-raw-shown" class="text-[var(--text-main)]"></b></span>
      <input id="pd-raw-search" type="search" value="${escapeHtml(state.rawQuery)}" placeholder="Фильтр по ключу или значению" aria-label="Фильтр полей"
             class="px-3 py-1.5 rounded-lg text-xs font-mono border border-[var(--border-color)] bg-[var(--bg-surface)] text-[var(--text-main)] w-64 max-w-full">
    </div>
    <div style="max-height:55vh;overflow:auto" class="rounded-xl border border-[var(--border-color)] px-3">
      <table class="w-full text-[11px] font-mono"><tbody id="pd-raw-body"></tbody></table>
    </div>
    <p class="mt-2 text-[11px] text-[var(--text-muted)]">Поля со словами token, password, access_code, ssid скрыты. Значения вентиляторов приходят в шкале 0–15, IP — как 32-битное число.</p>`;
  let fields = data.fields;
  const paint = () => {
    const { html, shown } = renderRawRows(fields, state.rawQuery);
    $('pd-raw-body').innerHTML = html;
    $('pd-raw-shown').textContent = shown;
  };
  $('pd-raw-search').addEventListener('input', event => { state.rawQuery = event.target.value; paint(); });
  paint();
  state.timer = setInterval(async () => {
    try {
      const fresh = await apiJson(`/api/v1/printers/${state.printerId}/bambu/raw`);
      if (token !== state.token) return;
      fields = fresh.fields;
      $('pd-raw-total').textContent = fresh.count;
      paint();
    } catch { /* keep the last good table */ }
  }, 5000);
}
