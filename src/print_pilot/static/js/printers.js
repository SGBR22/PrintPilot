import { apiJson, jsonRequest, escapeHtml, safeColor, mutation } from './api.js';
/**
 * PrintPilot Fleet Hub & Hardware Maintenance Module v0.4.0
 * Dual Resource Gauges (Hours + Days), Breathing Status LED,
 * Live Fleet Analytics, Printer Add/Edit Wizard with Connection Test,
 * and Safe Printer Deletion with Confirmation Modal.
 */

import { showToast, openModalWithAnimation, closeModalWithAnimation, animateDelta } from './kokonut_ui.js';

export const TaskTypeNames = {
  'rails_lube': 'Смазка направляющих рельсов (MGN9/12)',
  'belt_tension': 'Проверка натяжения ремней XY (110 Гц)',
  'nozzle_check': 'Инспекция износа сопла и зазора',
  'filter_change': 'Замена угольного/HEPA фильтра',
  'silica_gel': 'Сушка/регенерация силикагеля (AMS)'
};

export const PrinterPresets = {
  'bambu_p1s': {
    name: 'Bambu Lab P1S',
    model: 'Bambu P1S',
    kinematics: 'CoreXY',
    nozzle_diameter: 0.4,
    nozzle_material: 'Stainless Steel',
    power_watts: 350,
    connection_type: 'bambu_local',
    port: 8883
  },
  'bambu_x1c': {
    name: 'Bambu Lab X1-Carbon',
    model: 'Bambu X1C AMS',
    kinematics: 'CoreXY',
    nozzle_diameter: 0.4,
    nozzle_material: 'Hardened Steel',
    power_watts: 350,
    connection_type: 'bambu_local',
    port: 8883
  },
  'bambu_a1': {
    name: 'Bambu Lab A1',
    model: 'Bambu A1 Combo',
    kinematics: 'Bed Slinger',
    nozzle_diameter: 0.4,
    nozzle_material: 'Stainless Steel',
    power_watts: 280,
    connection_type: 'bambu_local',
    port: 8883
  },
  'voron_24': {
    name: 'Voron 2.4 350mm',
    model: 'Voron 2.4 Custom',
    kinematics: 'CoreXY',
    nozzle_diameter: 0.4,
    nozzle_material: 'Hardened Steel',
    power_watts: 450,
    connection_type: 'moonraker',
    port: 7125
  },
  'ender3_v3': {
    name: 'Creality Ender-3 V3',
    model: 'Ender 3 V3 KE',
    kinematics: 'Bed Slinger',
    nozzle_diameter: 0.4,
    nozzle_material: 'Brass',
    power_watts: 300,
    connection_type: 'moonraker',
    port: 7125
  },
  'flyingbear_ghost': {
    name: 'Flying Bear Ghost 6',
    model: 'Ghost 6 Klipper',
    kinematics: 'CoreXY',
    nozzle_diameter: 0.4,
    nozzle_material: 'Brass',
    power_watts: 320,
    connection_type: 'moonraker',
    port: 7125
  },
  'prusa_mk4': {
    name: 'Original Prusa MK4',
    model: 'Prusa MK4 Nextruder',
    kinematics: 'Bed Slinger',
    nozzle_diameter: 0.4,
    nozzle_material: 'Brass',
    power_watts: 250,
    connection_type: 'octoprint',
    port: 80
  },
  'custom': {
    name: 'Пользовательский 3D-принтер',
    model: 'Custom DIY',
    kinematics: 'CoreXY',
    nozzle_diameter: 0.4,
    nozzle_material: 'Brass',
    power_watts: 350,
    connection_type: 'standalone',
    port: 7125
  }
};

let printerToDeleteId = null;
let newPrinterWizardStep = 1;

/**
 * Renders Fleet Analytics in the header of Fleet Hub
 */
export function renderFleetAnalytics(appState) {
  const printers = appState.printers || [];
  const tasks = appState.maintenance || [];

  const totalPrinters = printers.length;
  const onlineCount = printers.filter(p => p.is_online).length;
  const printingCount = printers.filter(p => p.is_online && p.current_state === 'printing').length;
  const totalHours = printers.reduce((acc, p) => acc + (parseFloat(p.total_print_hours) || 0), 0);

  // Maintenance health calculation
  const totalTasks = tasks.length || 1;
  const overdueCount = tasks.filter(t => t.status === 'OVERDUE').length;
  const soonCount = tasks.filter(t => t.status === 'SOON').length;
  const okCount = tasks.filter(t => t.status === 'OK').length;
  const healthPercent = Math.max(0, Math.min(100, Math.round((okCount / totalTasks) * 100)));

  // Update UI KPI counters
  animateDelta('fleet-stat-total-printers', totalPrinters);
  animateDelta('fleet-stat-online-printers', onlineCount);
  animateDelta('fleet-stat-printing-printers', printingCount);
  animateDelta('fleet-stat-total-hours', totalHours, ' ч', 1);
  animateDelta('fleet-stat-health-percent', healthPercent, '%');

  // Health progress bar in fleet header
  const healthBar = document.getElementById('fleet-health-bar');
  if (healthBar) {
    healthBar.style.width = `${healthPercent}%`;
    healthBar.className = `h-full rounded-full transition-all duration-500 ${
      healthPercent > 75 ? 'bg-emerald-500' : healthPercent > 40 ? 'bg-amber-500' : 'bg-rose-500'
    }`;
  }

  const overdueBadge = document.getElementById('fleet-overdue-tasks-badge');
  if (overdueBadge) {
    if (overdueCount > 0) {
      overdueBadge.textContent = `${overdueCount} критич. ТО`;
      overdueBadge.classList.remove('hidden');
    } else {
      overdueBadge.classList.add('hidden');
    }
  }
}

/**
 * Renders an individual 3D printer card with live telemetry & connection controls.
 */
export function renderPrinterCard(p, appState) {
  const rawConn = p.connection_type || (p.host ? 'moonraker' : 'standalone');
  const connType = rawConn === 'offline' ? 'standalone' : rawConn;
  const isBambu = connType === 'bambu_local' || connType === 'bambu' || connType === 'bambu_cloud' || /bambu|p1s|x1c/i.test(`${p.name} ${p.model || ''}`);
  const isConnectedType = connType !== 'standalone';
  const isOnline = !!p.is_online;
  const isPrinting = isOnline && (p.current_state === 'printing');
  const isSyncing = !isOnline && (p.current_state === 'syncing' || (connType === 'bambu_cloud' && p.cloud_user_id));

  // Status Badge with LED indicator & truthfulness source tag
  let statusBadgeHtml = '';
  if (isPrinting) {
    const progress = Math.round(p.print_progress || 0);
    const sourceTag = isBambu ? '[ТЕЛЕМЕТРИЯ P1S]' : '[СЕТЕВОЙ СТАНОК]';
    statusBadgeHtml = `
      <span class="flex items-center gap-1.5 px-2 py-0.5 rounded text-[11px] font-mono font-semibold bg-amber-500/10 text-amber-500 dark:text-amber-400 border border-amber-500/30 shadow-warning-glow" title="${sourceTag}">
        <span class="w-2 h-2 rounded-full bg-amber-400 animate-pulse"></span>
        ПЕЧАТЬ (${progress}%)
      </span>
    `;
  } else if (isOnline) {
    const label = isBambu ? 'Bambu P1S' : connType === 'moonraker' ? 'Klipper' : connType === 'octoprint' ? 'OctoPrint' : 'Online';
    const sourceTag = isBambu ? '[ТЕЛЕМЕТРИЯ P1S]' : '[СЕТЕВОЙ СТАНОК]';
    statusBadgeHtml = `
      <span class="flex items-center gap-1.5 px-2 py-0.5 rounded text-[11px] font-mono font-semibold bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 border border-emerald-500/30" title="${sourceTag}">
        <span class="w-2 h-2 rounded-full bg-emerald-500 animate-pulse"></span>
        ОНЛАЙН (${label})
      </span>
    `;
  } else if (isSyncing) {
    statusBadgeHtml = `
      <span class="flex items-center gap-1.5 px-2 py-0.5 rounded text-[11px] font-mono font-semibold bg-cyan-500/10 text-cyan-600 dark:text-cyan-400 border border-cyan-500/30" title="[Bambu Cloud MQTT] Соединение установлено, ожидание актуальной телеметрии">
        <span class="w-2 h-2 rounded-full bg-cyan-400 animate-pulse"></span>
        СИНХРОНИЗАЦИЯ (Bambu Cloud)
      </span>
    `;
  } else if (isConnectedType) {
    statusBadgeHtml = `
      <span class="flex items-center gap-1.5 px-2 py-0.5 rounded text-[11px] font-mono font-semibold bg-zinc-500/10 text-zinc-500 dark:text-zinc-400 border border-zinc-400/20" title="[РУЧНОЙ УЧЁТ] Станция не отвечает на сетевые запросы">
        <span class="w-2 h-2 rounded-full bg-zinc-400"></span>
        ОФЛАЙН [РУЧНОЙ УЧЁТ]
      </span>
    `;
  } else {
    statusBadgeHtml = `
      <span class="flex items-center gap-1.5 px-2 py-0.5 rounded text-[11px] font-mono text-zinc-500 dark:text-zinc-400 border border-zinc-400/20" title="[РУЧНОЙ УЧЁТ] Моточасы ведутся вручную">
        <span class="w-1.5 h-1.5 rounded-full bg-zinc-400"></span>
        АВТОНОМНЫЙ [РУЧНОЙ УЧЁТ]
      </span>
    `;
  }

  // Telemetry: Temperatures
  let telemetryHtml = '';
  if (isConnectedType) {
    const hasLiveTemps = isOnline && p.hotend_temp != null;
    const nozzleActual = hasLiveTemps ? Math.round(p.hotend_temp) : '—';
    const nozzleTarget = hasLiveTemps && p.target_hotend_temp != null ? Math.round(p.target_hotend_temp) : '—';
    const bedActual = hasLiveTemps && p.bed_temp != null ? Math.round(p.bed_temp) : '—';
    const bedTarget = hasLiveTemps && p.target_bed_temp != null ? Math.round(p.target_bed_temp) : '—';

    const isNozzleHot = hasLiveTemps && nozzleActual > 45;
    const isBedHot = hasLiveTemps && bedActual > 35;

    telemetryHtml = `
      <div class="telemetry-grid telemetry-fleet">
        <div class="telemetry-temperature ${isNozzleHot ? 'telemetry-hot' : ''}">
          <div class="telemetry-label"><i data-lucide="flame"></i><span>Сопло</span></div>
          <div class="telemetry-value">${nozzleActual}<span>°C</span><small>/ ${nozzleTarget}°C</small></div>
          <div class="telemetry-state">${isNozzleHot ? 'Рабочая температура' : isOnline ? 'Холодное' : 'Нет связи'}</div>
        </div>
        <div class="telemetry-temperature ${isBedHot ? 'telemetry-bed-hot' : ''}">
          <div class="telemetry-label"><i data-lucide="thermometer"></i><span>Стол</span></div>
          <div class="telemetry-value">${bedActual}<span>°C</span><small>/ ${bedTarget}°C</small></div>
          <div class="telemetry-state">${isBedHot ? 'Рабочая температура' : isOnline ? 'Холодный' : 'Нет связи'}</div>
        </div>
      </div>
    `;
  }

  // Active Printing Job Banner with progress bar & file name
  let printingBannerHtml = '';
  if (isPrinting) {
    const progress = Math.min(100, Math.max(0, Math.round(p.print_progress || 0)));
    const fileName = p.current_job_name || 'Название файла недоступно';
    printingBannerHtml = `
      <div class="hero-print-progress p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 my-2 space-y-1.5">
        <div class="flex items-center justify-between text-xs font-mono">
          <span class="text-amber-600 dark:text-amber-300 font-medium truncate max-w-[190px]" title="${escapeHtml(fileName)}">
            <i data-lucide="file-code" class="w-3 h-3 inline mr-1 text-amber-500"></i>${escapeHtml(fileName)}
          </span>
          <span class="text-amber-500 font-bold tabular-numbers">${progress}%</span>
        </div>
        <div class="h-1.5 w-full bg-zinc-200 dark:bg-zinc-800 rounded-full overflow-hidden">
          <div class="h-full bg-gradient-to-r from-amber-500 to-yellow-400 rounded-full liquid-shimmer transition-all duration-300"
               style="width: ${progress}%"></div>
        </div>
      </div>
    `;
  }

  // Confirmable print runs live with the existing AMS fleet controls.
  const pendingRunByKey = new Map();
  for (const run of (appState.amsPrintRunsByPrinter?.[String(p.id)] || []).filter(item => item.needs_confirmation)) {
    if (!pendingRunByKey.has(String(run.run_key))) pendingRunByKey.set(String(run.run_key), run);
  }
  const pendingRuns = [...pendingRunByKey.values()];
  const amsRunReviewHtml = pendingRuns.length ? `
    <section class="mt-2 border-t border-[var(--border-color)] pt-2" aria-label="Подтверждение расхода AMS">
      <h5 class="text-[11px] font-semibold text-[var(--text-main)]">Требуют подтверждения AMS (${pendingRuns.length})</h5>
      ${pendingRuns.map((run, runIndex) => {
        const runKey = escapeHtml(run.run_key);
        const allocations = Array.isArray(run.allocations) ? run.allocations : [];
        const available = appState.amsSyncByPrinter?.[String(p.id)]?.available_physical_spools || [];
        const status = ['completed', 'cancelled', 'failed'].includes(run.status) ? run.status : 'completed';
        const unknown = allocations.length
          ? `Измерение частичное: проверьте фактический расход${run.pending_reason ? ` (${run.pending_reason})` : ''}.`
          : `Расход не измерен. Укажите фактические значения или выберите «Без расхода»${run.pending_reason ? ` (${run.pending_reason})` : ''}.`;
        const row = (allocation, index) => {
          const physicalId = allocation.physical_spool_id ?? '';
          const rowSpoolOptions = renderAmsRunSpoolOptions(available, run, physicalId);
          const grams = allocation.grams_used == null || allocation.grams_used === '' || !Number.isFinite(Number(allocation.grams_used)) ? '' : Number(allocation.grams_used);
          return `<div class="mt-1 ams-run-allocation-row">
            <label class="block text-[10px] text-[var(--text-muted)]">Катушка расхода
              <select class="ams-run-row-spool mt-0.5 w-full min-w-0 rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]" aria-label="Физическая катушка для предложенного расхода"><option value="">Выберите катушку</option>${rowSpoolOptions}</select>
            </label>
            <label class="block text-[10px] text-[var(--text-muted)]">Фактический расход, г
            <input class="ams-run-grams mt-0.5 w-full min-w-0 rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]" type="number" min="0" step="0.1" inputmode="decimal" data-run-index="${runIndex}" data-allocation-index="${index}" value="${grams}" aria-label="Фактический расход катушки, граммы">
          </label></div>`;
        };
        const allocationRows = allocations.map(row).join('');
        const spoolOptions = renderAmsRunSpoolOptions(available, run);
        return `<article class="mt-2 min-w-0 rounded border border-[var(--border-color)] p-2" data-ams-run="${runKey}">
          <div class="text-xs font-medium text-[var(--text-main)] break-words">${escapeHtml(run.job_name || 'Задание без названия')}</div>
          <div class="text-[10px] text-[var(--text-muted)]">Статус: ${escapeHtml(status)}${run.finished_at ? ` · Завершено: ${escapeHtml(run.finished_at)}` : ''}</div>
          <p class="text-[10px] text-amber-700 dark:text-amber-300" role="status">${escapeHtml(unknown)}</p>
          <div class="ams-run-allocation-list">${allocationRows || '<p class="text-[10px] text-[var(--text-muted)]">Нет предложенных катушек.</p>'}</div>
          <div class="flex flex-wrap items-end gap-1 mt-1">
            <label class="min-w-0 flex-1 text-[10px] text-[var(--text-muted)]">Добавить физическую катушку
              <select class="ams-run-spool mt-0.5 w-full min-w-0 rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]" aria-label="Физическая катушка для расхода"><option value="">Выберите катушку</option>${spoolOptions}</select>
            </label>
            <button type="button" class="ams-run-add rounded border border-[var(--border-color)] px-2 py-1 text-xs text-[var(--text-main)] focus-visible:outline focus-visible:outline-2" data-run-index="${runIndex}">Добавить</button>
          </div>
          <label class="block mt-1 text-[10px] text-[var(--text-muted)]">Состояние печати
            <select class="ams-run-status mt-0.5 w-full rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]" aria-label="Состояние печати">${[['completed','Завершена'],['cancelled','Отменена'],['failed','Ошибка']].map(([value,label])=>`<option value="${value}" ${status===value?'selected':''}>${label}</option>`).join('')}</select>
          </label>
          <div class="ams-run-error text-xs text-rose-700 dark:text-rose-300" role="alert" aria-live="polite"></div>
          <div class="flex flex-wrap gap-2 mt-2">
            <button type="button" class="ams-run-confirm rounded bg-cyan-700 px-2 py-1 text-xs text-white focus-visible:outline focus-visible:outline-2" data-action="confirm" data-run-index="${runIndex}">Подтвердить расход</button>
            <button type="button" class="ams-run-confirm rounded border border-[var(--border-color)] px-2 py-1 text-xs text-[var(--text-main)] focus-visible:outline focus-visible:outline-2" data-action="no_usage" data-run-index="${runIndex}">Без расхода</button>
          </div>
        </article>`;
      }).join('')}
    </section>` : '';

  // AMS Trays Parsing & Display
  let amsHtml = '';
  if (/bambu|ams|p1s|x1c|combo/i.test(`${p.name} ${p.model || ''}`) || p.ams_data) {
    let rawTrays = [];
    if (p.ams_data) {
      try {
        rawTrays = typeof p.ams_data === 'string' ? JSON.parse(p.ams_data) : p.ams_data;
      } catch (err) {
        rawTrays = [];
      }
    }

    if (Array.isArray(rawTrays) && rawTrays.length > 0) {
      // Map slots by index 0..3 (A1..A4) to guarantee all 4 slots always appear in order
      const slotMap = {};
      rawTrays.forEach(tray => {
        if (Number(tray.unit_id ?? 0) !== 0) return;
        let idx = -1;
        if (tray.tray_id != null && String(tray.tray_id).trim() !== '') {
          idx = parseInt(tray.tray_id, 10);
        } else if (tray.id != null) {
          idx = parseInt(tray.id, 10);
        }
        if (idx >= 0 && idx < 4) {
          slotMap[idx] = tray;
        }
      });

      const slots = [0, 1, 2, 3].map(idx => {
        const slotName = `A${idx + 1}`;
        const found = slotMap[idx] || rawTrays.find(t => (t.slot_name || t.slot_label) === slotName);
        if (found) return found;
        return {
          id: idx,
          tray_id: String(idx),
          slot_name: slotName,
          slot_label: slotName,
          material: '',
          tray_type: '',
          tray_color: '#71717a',
          remain: null,
          state: 'empty',
          is_active: false
        };
      });

      slots.push(...rawTrays.filter(tray => Number(tray.unit_id ?? 0) > 0));
      const allSpools = appState.spools || [];
      const traysGrid = slots.map(tray => {
        const slotName = escapeHtml(tray.slot_name || tray.slot_label || `A${(tray.id || 0) + 1}`);
        const isEmpty = tray.state === 'empty' || (!tray.state && !tray.material && !tray.tray_type && tray.remain == null);
        const colorHex = safeColor(tray.tray_color);
        const trayType = isEmpty ? '—' : escapeHtml(tray.tray_type || tray.material || '—');
        const remainPercent = tray.remain_percent ?? tray.remain;
        const remainText = isEmpty ? 'Пусто' : Number.isFinite(remainPercent) && remainPercent >= 0 ? `${remainPercent}%` : '—';
        const isActive = !!tray.is_active;

        const trayIdStr = String(tray.tray_id ?? tray.id ?? 0);
        const sync = appState.amsSyncByPrinter?.[p.id];
        const assignedId = sync?.bindings?.[`${Number(tray.unit_id ?? 0)}:${Number(trayIdStr)}`]
          || tray.assigned_spool_id || tray.matched_spool_id;
        let matchedSpool = assignedId ? allSpools.find(s => s.id === assignedId) : null;
        if (!matchedSpool && slotName) {
          matchedSpool = allSpools.find(s => s.location && s.location.toLowerCase().includes(slotName.toLowerCase()));
        }
        const spoolLabel = matchedSpool ? `${matchedSpool.brand} ${matchedSpool.material}` : null;
        const pending = !isEmpty && sync?.pending?.find(item =>
          Number(item.unit_id) === Number(tray.unit_id ?? 0) && Number(item.tray_id) === Number(trayIdStr));

        return `
          <div ${pending || Number(tray.unit_id ?? 0) !== 0 ? '' : `onclick="window.openAmsAssignModal(${Number(p.id)}, '${Number(trayIdStr)}', this.querySelector('[data-ams-slot]').textContent, ${matchedSpool ? Number(matchedSpool.id) : 'null'})"`}
               class="ams-slot-card p-1.5 text-center relative rounded-lg border cursor-pointer hover:border-cyan-500 transition-colors ${
            isActive ? 'border-emerald-500/50 bg-emerald-500/5 shadow-sm' : (isEmpty ? 'border-dashed border-[var(--border-color)] bg-[var(--bg-surface)]' : 'border-[var(--border-color)] bg-[var(--bg-surface)]')
          }" title="Нажмите для привязки катушки склада к слоту ${slotName}">
            ${isActive ? '<span class="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-emerald-400 animate-ping"></span>' : ''}
            <div class="w-3 h-3 rounded-full mx-auto mb-1 border ${isEmpty ? 'border-zinc-500/40 bg-zinc-700/50' : 'border-black/20'}" style="${isEmpty ? '' : `background-color: ${colorHex}`}"></div>
            <div data-ams-slot class="text-[10px] font-mono font-bold text-[var(--text-main)]">${slotName}</div>
            <div class="text-[9px] text-[var(--text-muted)] font-mono truncate" title="${escapeHtml(tray.tray_sub_brands || trayType)}">${trayType}</div>
            <div class="text-[8px] font-mono ${isActive ? 'text-emerald-500 font-bold' : (isEmpty ? 'text-zinc-500' : 'text-zinc-400')}">${remainText}</div>
            ${pending ? `
              <button type="button" class="text-[10px] text-cyan-600 dark:text-cyan-400" onclick="window.openAmsPendingNewModal(${Number(p.id)}, ${Number(pending.id)})">Добавить в хранилище</button>
              <button type="button" class="text-[10px] text-cyan-600 dark:text-cyan-400" onclick="window.openAmsPendingExistingModal(${Number(p.id)}, ${Number(pending.id)})">Привязать существующую</button>
            ` : spoolLabel ? `
              <div class="mt-0.5 text-[8px] font-mono text-cyan-600 dark:text-cyan-400 truncate border-t border-[var(--border-color)]/50 pt-0.5" title="Привязана: ${escapeHtml(spoolLabel)}">
                ${escapeHtml(spoolLabel)}
              </div>
            ` : `
              <div class="mt-0.5 text-[7px] font-mono text-zinc-400 truncate opacity-70 hover:opacity-100">
                + склад
              </div>
            `}
          </div>
        `;
      }).join('');

      amsHtml = `
        <div class="py-2 border-t border-[var(--border-color)]">
          <div class="flex items-center justify-between text-[11px] font-mono text-[var(--text-muted)] mb-1.5">
            <span class="flex items-center gap-1 font-semibold">
              <i data-lucide="layers" class="w-3 h-3 text-cyan-500"></i>
              Bambu AMS (Телеметрия)
            </span>
            <span class="text-[10px] text-zinc-400 font-mono">4 лотка</span>
          </div>
          <div class="studio-ams-grid grid grid-cols-4 gap-1.5">
            ${traysGrid}
          </div>
          ${amsRunReviewHtml}
        </div>
      `;
    } else {
      const emptySlots = ['A1', 'A2', 'A3', 'A4'].map((slotName, idx) => `
        <div onclick="window.openAmsAssignModal(${p.id}, '${idx}', '${slotName}', null)"
             class="ams-slot-card p-1.5 text-center relative rounded-lg border border-dashed border-[var(--border-color)] bg-[var(--bg-surface)] cursor-pointer hover:border-cyan-500 transition-colors"
             title="Нажмите для привязки катушки склада к слоту ${slotName}">
          <div class="w-3 h-3 rounded-full mx-auto mb-1 border border-zinc-500/40 bg-zinc-700/50"></div>
          <div class="text-[10px] font-mono font-bold text-[var(--text-muted)]">${slotName}</div>
          <div class="text-[9px] text-zinc-500 font-mono truncate">Ожидание</div>
          <div class="text-[8px] font-mono text-zinc-500">—</div>
          <div class="mt-0.5 text-[7px] font-mono text-zinc-400 truncate opacity-70">+ склад</div>
        </div>
      `).join('');

      amsHtml = `
        <div class="py-2 border-t border-[var(--border-color)]">
          <div class="flex items-center justify-between text-[11px] font-mono text-[var(--text-muted)] mb-1.5">
            <span class="flex items-center gap-1 font-semibold">
              <i data-lucide="layers" class="w-3 h-3 text-cyan-500"></i>
              Bambu AMS (Ожидание)
            </span>
            <span class="text-[10px] text-zinc-400 font-mono">4 слота</span>
          </div>
          <div class="studio-ams-grid grid grid-cols-4 gap-1.5">
            ${emptySlots}
          </div>
          ${amsRunReviewHtml}
        </div>
      `;
    }
  }

  return `
    <div class="spotlight-card studio-printer-card fleet-printer-card p-4 shadow-card-lift flex flex-col justify-between" data-printer-id="${p.id}">
      <div>
        <!-- Card Header: Title & Online Status -->
        <div class="flex items-start justify-between gap-2 mb-2">
          <div class="min-w-0">
            <h4 class="text-sm font-semibold text-[var(--text-main)] truncate">${escapeHtml(p.name)}</h4>
            <div class="text-[11px] text-[var(--text-muted)] font-mono truncate">${escapeHtml(p.model || p.kinematics)} • ${escapeHtml(p.kinematics)}</div>
          </div>
          <div class="shrink-0">
            ${statusBadgeHtml}
          </div>
        </div>

        <!-- Telemetry Temperatures -->
        ${telemetryHtml}

        <!-- Active Print Progress -->
        ${printingBannerHtml}

        <!-- Hardware Specs -->
        <div class="space-y-1.5 py-2 border-t border-[var(--border-color)] text-xs">
          <div class="flex justify-between items-center">
            <span class="text-[var(--text-muted)]">Наработка:</span>
            <span class="font-mono font-bold text-[var(--text-main)] tabular-numbers">${p.total_print_hours} ч</span>
          </div>
          <div class="flex justify-between items-center">
            <span class="text-[var(--text-muted)]">Сопло:</span>
            <span class="font-mono text-cyan-600 dark:text-cyan-400">${p.nozzle_diameter}mm (${escapeHtml(p.nozzle_material || 'Steel')})</span>
          </div>
          ${p.ip_address ? `
            <div class="flex justify-between items-center text-[11px] text-[var(--text-muted)] font-mono">
              <span>Хост:</span>
              <span class="text-[var(--text-main)] truncate max-w-[170px]">${escapeHtml(p.ip_address)}:${p.port || 7125}</span>
            </div>
          ` : ''}
        </div>

        <!-- Live Bambu / Multi-material AMS Trays -->
        ${amsHtml}

        ${((appState.maintenance || []).filter(m => m.printer_id === p.id && m.status === 'OVERDUE')).length > 0 ? `
          <div class="mt-2 p-1.5 rounded-md bg-rose-500/10 border border-rose-500/30 text-rose-500 text-[11px] font-mono flex items-center justify-between">
            <span class="truncate flex items-center gap-1">
              <i data-lucide="alert-triangle" class="w-3 h-3 shrink-0"></i>
              ТО: ${escapeHtml(((appState.maintenance || []).find(m => m.printer_id === p.id && m.status === 'OVERDUE')).title || 'Просрочено')}
            </span>
            <button onclick="window.handleMaintClick('${((appState.maintenance || []).find(m => m.printer_id === p.id && m.status === 'OVERDUE')).id}')" class="px-1.5 py-0.5 rounded bg-rose-500 text-white text-[10px] hover:bg-rose-600 transition-colors">
              Сброс
            </button>
          </div>
        ` : ''}
      </div>

      <!-- Action Footer: Configure Connection, Edit, Sync, and Delete -->
      <div class="flex items-center gap-2 pt-3 border-t border-[var(--border-color)] mt-2">
        <button onclick="window.openPrinterDetails('${p.id}')"
                class="btn-spring flex items-center justify-center p-1.5 rounded-lg text-xs font-medium bg-[var(--bg-surface)] hover:bg-[var(--bg-card-hover)] border border-[var(--border-color)] text-[var(--text-main)] hover:text-cyan-500 transition-colors"
                title="Детали: карта стола, температуры, AMS, камера" aria-label="Детали принтера">
          <i data-lucide="activity" class="w-3.5 h-3.5"></i>
        </button>

        <button onclick="window.configurePrinterConnectionModal('${p.id}')"
                class="btn-spring flex-1 flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium bg-[var(--bg-surface)] hover:bg-[var(--bg-card-hover)] border border-[var(--border-color)] text-[var(--text-main)] transition-colors"
                title="Настроить подключение Moonraker / OctoPrint">
          <i data-lucide="settings" class="w-3.5 h-3.5 text-cyan-500"></i>
          <span>Настроить IP</span>
        </button>

        <button onclick="window.openEditPrinterModal('${p.id}')"
                class="btn-spring flex items-center justify-center p-1.5 rounded-lg text-xs font-medium bg-[var(--bg-surface)] hover:bg-[var(--bg-card-hover)] border border-[var(--border-color)] text-[var(--text-main)] hover:text-cyan-500 transition-colors"
                title="Редактировать параметры станка и наработку (моточасы)">
          <i data-lucide="edit-3" class="w-3.5 h-3.5"></i>
        </button>
        
        <button id="btn-sync-printer-${p.id}"
                onclick="window.syncPrinterTelemetry('${p.id}')"
                class="btn-spring flex items-center justify-center p-1.5 rounded-lg text-xs font-medium bg-[var(--bg-surface)] hover:bg-[var(--bg-card-hover)] border border-[var(--border-color)] text-[var(--text-main)] hover:text-emerald-500 transition-colors"
                title="Синхронизировать телеметрию">
          <i data-lucide="refresh-cw" class="w-3.5 h-3.5"></i>
        </button>

        <button onclick="window.openDeletePrinterModal('${p.id}')"
                class="btn-spring flex items-center justify-center p-1.5 rounded-lg text-xs font-medium bg-rose-500/10 hover:bg-rose-500/20 border border-rose-500/30 text-rose-500 transition-colors"
                title="Удалить принтер из парка">
          <i data-lucide="trash-2" class="w-3.5 h-3.5"></i>
        </button>
      </div>

    </div>
  `;
}

export function bindAmsPrintRunControls(root, appState, onUpdate) {
  root?.querySelectorAll('.ams-run-add').forEach(button => {
    button.addEventListener('click', () => addAmsPrintRunAllocation(button, appState));
  });
  root?.querySelectorAll('.ams-run-confirm').forEach(button => {
    button.addEventListener('click', () => confirmAmsPrintRun(button, appState, onUpdate));
  });
}

if (typeof document !== 'undefined' && document.addEventListener && !document.__amsPrintRunControlsBound) {
  document.__amsPrintRunControlsBound = true;
  document.addEventListener('click', event => {
    const addButton = event.target?.closest?.('.ams-run-add');
    if (addButton) addAmsPrintRunAllocation(addButton, window.__APP_STATE__);
    const confirmButton = event.target?.closest?.('.ams-run-confirm');
    if (confirmButton) confirmAmsPrintRun(confirmButton, window.__APP_STATE__, window.refreshPrinterData);
  });
}

/**
 * Renders the fleet of 3D printers with runtime metrics.
 */
export function renderAmsPendingPanel(appState) {
  const container = document.getElementById('ams-pending-panel');
  if (!container) return;

  const pending = Object.entries(appState.amsSyncByPrinter || {}).flatMap(([printerId, sync]) => {
    const printer = (appState.printers || []).find(p => String(p.id) === String(printerId));
    return (sync?.pending || []).map(item => ({ ...item, printerId, printerName: printer?.name || `Принтер #${printerId}` }));
  });

  container.classList.toggle('hidden', pending.length === 0);
  if (!pending.length) {
    container.innerHTML = '';
    return;
  }

  container.innerHTML = `
    <div class="flex items-center justify-between gap-3 mb-3">
      <div class="flex items-center gap-2.5 min-w-0">
        <div class="w-8 h-8 rounded-lg bg-amber-500/10 text-amber-500 flex items-center justify-center shrink-0">
          <i data-lucide="scan-line" class="w-4 h-4"></i>
        </div>
        <div class="min-w-0">
          <h3 class="text-sm font-semibold text-[var(--text-main)]">Катушки AMS требуют подтверждения</h3>
          <p class="text-[11px] text-[var(--text-muted)]">Подтвердите обнаруженные материалы или вернитесь к отложенным записям</p>
        </div>
      </div>
      <span class="text-[11px] font-mono px-2 py-0.5 rounded-full bg-amber-500/10 text-amber-600 dark:text-amber-400 border border-amber-500/30 shrink-0">${pending.length}</span>
    </div>
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-2.5">
      ${pending.map(item => `
        <div class="p-3 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-color)] flex flex-col sm:flex-row sm:items-center gap-3">
          <div class="flex items-center gap-2.5 min-w-0 flex-1">
            <span class="w-7 h-7 rounded-full border border-black/20 shrink-0" style="background-color: ${safeColor(item.color_hex)}"></span>
            <div class="min-w-0">
              <div class="text-xs font-semibold text-[var(--text-main)] truncate">${escapeHtml(item.printerName)} · ${escapeHtml(item.slot_label)}</div>
              <div class="text-[11px] font-mono text-[var(--text-muted)] truncate">${escapeHtml(item.sub_brand || 'Бренд не указан')} · ${escapeHtml(item.material || 'Материал не указан')}</div>
              ${item.status === 'later' ? '<div class="text-[10px] font-semibold text-amber-700 dark:text-amber-300" role="status">Отложено · можно подтвердить сейчас</div>' : '<div class="text-[10px] text-[var(--text-muted)]" role="status">Требует подтверждения</div>'}
            </div>
          </div>
          <div class="flex items-center gap-1.5 flex-wrap sm:justify-end">
            ${item.rfid_issue === 'untagged_binding_conflict' ? '<span class="text-[10px] text-amber-700 dark:text-amber-300" role="status">В слоте уже учтена катушка. Выберите ранее использованную или отложите.</span>' : `<button type="button" onclick="window.openAmsPendingNewModal('${escapeHtml(item.printerId)}', '${escapeHtml(item.id)}')" class="btn-spring px-2.5 py-1.5 rounded-lg text-[11px] font-semibold bg-cyan-600 hover:bg-cyan-500 text-white">Новая катушка</button>`}
            <button type="button" onclick="window.openAmsPendingExistingModal('${escapeHtml(item.printerId)}', '${escapeHtml(item.id)}')" class="btn-spring px-2.5 py-1.5 rounded-lg text-[11px] font-medium bg-[var(--bg-card)] border border-[var(--border-color)] text-[var(--text-main)] hover:border-cyan-500">Ранее использованная</button>
            <button type="button" onclick="window.deferAmsPending('${escapeHtml(item.printerId)}', '${escapeHtml(item.id)}')" class="btn-spring px-2.5 py-1.5 rounded-lg text-[11px] text-[var(--text-muted)] hover:text-[var(--text-main)]">Позже</button>
          </div>
        </div>
      `).join('')}
    </div>
  `;
  if (window.lucide) window.lucide.createIcons();
}

export function renderPrintersFleet(appState) {
  const container = document.getElementById('printers-fleet-grid');
  if (!container) return;

  renderAmsPendingPanel(appState);
  renderFleetAnalytics(appState);

  const printers = appState.printers || [];
  if (printers.length === 0) {
    container.innerHTML = `
      <div class="col-span-full p-8 text-center border border-dashed border-[var(--border-color)] rounded-2xl bg-[var(--bg-surface)]">
        <div class="w-12 h-12 mx-auto rounded-2xl bg-emerald-500/10 text-emerald-500 flex items-center justify-center mb-3">
          <i data-lucide="cpu" class="w-6 h-6"></i>
        </div>
        <h3 class="text-sm font-semibold text-[var(--text-main)]">Парк станков пуст</h3>
        <p class="text-xs text-[var(--text-muted)] mt-1 max-w-sm mx-auto">Добавьте первый 3D-принтер для мониторинга моточасов, телеметрии Klipper/OctoPrint и регламентного ТО.</p>
        <button onclick="window.openAddPrinterModal()" class="mt-4 btn-spring px-4 py-2 rounded-xl text-xs font-bold bg-emerald-600 hover:bg-emerald-500 text-white shadow-sm inline-flex items-center gap-1.5">
          <i data-lucide="plus" class="w-4 h-4"></i>
          <span>Добавить принтер</span>
        </button>
      </div>
    `;
    if (window.lucide) window.lucide.createIcons();
    return;
  }

  container.innerHTML = printers.map(p => {
    return renderPrinterCard(p, appState);
  }).join('');

  if (window.lucide) window.lucide.createIcons();
}

/**
 * Renders Maintenance tasks with dual gauges (Hours + Days).
 */
export function renderMaintenanceGrid(appState) {
  const container = document.getElementById('maintenance-tasks-grid');
  if (!container) return;

  const now = Date.now();
  const priorityWeight = { 'OVERDUE': 1, 'SOON': 2, 'OK': 3 };

  const sortedTasks = [...(appState.maintenance || [])].sort((a, b) => {
    const pA = priorityWeight[a.status] || 3;
    const pB = priorityWeight[b.status] || 3;
    return pA - pB;
  });

  if (sortedTasks.length === 0) {
    container.innerHTML = `
      <div class="col-span-full p-6 text-center border border-dashed border-[var(--border-color)] rounded-2xl bg-[var(--bg-surface)]">
        <div class="w-10 h-10 mx-auto rounded-xl bg-amber-500/10 text-amber-500 flex items-center justify-center mb-2">
          <i data-lucide="wrench" class="w-5 h-5"></i>
        </div>
        <h3 class="text-xs font-semibold text-[var(--text-main)]">Нет активных задач регламентного ТО</h3>
        <p class="text-xs text-[var(--text-muted)] mt-1">Задачи ТО формируются для принтеров парка автоматически.</p>
      </div>
    `;
    if (window.lucide) window.lucide.createIcons();
    return;
  }

  container.innerHTML = sortedTasks.map(m => {
    const printer = (appState.printers || []).find(p => p.id === m.printer_id);
    const printerName = printer ? printer.name : `Принтер #${m.printer_id}`;
    const currentHours = printer ? printer.total_print_hours : 0;

    // 1. Hours Resource Gauge
    const intervalHours = m.interval_hours;
    const hoursElapsed = Math.max(0, currentHours - (m.last_performed_hours || 0));
    const hoursRatio = intervalHours ? Math.min(1.0, hoursElapsed / intervalHours) : 0;
    const hoursPercent = Math.round(hoursRatio * 100);

    // 2. Calendar Days Resource Gauge
    const intervalDays = m.interval_days;
    const lastDate = m.last_performed_date ? new Date(m.last_performed_date).getTime() : now;
    const daysElapsed = Math.max(0, Math.round((now - lastDate) / (1000 * 60 * 60 * 24)));
    const daysRatio = intervalDays ? Math.min(1.0, daysElapsed / intervalDays) : 0;
    const daysPercent = Math.round(daysRatio * 100);

    // Status styling, Breathing LED & Border Beam
    const isOverdue = m.status === 'OVERDUE' || hoursRatio >= 1.0 || daysRatio >= 1.0;
    const isSoon = m.status === 'SOON' || hoursRatio >= 0.8 || daysRatio >= 0.8;

    let cardExtraClasses = '';
    let statusBadge = '';
    let statusText = '';
    let statusLed = '';

    if (isOverdue) {
      cardExtraClasses = 'card-overdue-alert border-beam-card-overdue';
      statusBadge = 'bg-rose-500/10 text-rose-500 border-rose-500/40 shadow-danger-glow';
      statusText = 'OVERDUE';
      statusLed = '<span class="w-2 h-2 rounded-full bg-rose-500 status-led-pulse"></span>';
    } else if (isSoon) {
      statusBadge = 'bg-amber-500/10 text-amber-500 border-amber-500/40';
      statusText = 'SOON';
      statusLed = '<span class="w-2 h-2 rounded-full bg-amber-400"></span>';
    } else {
      statusBadge = 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 border-emerald-500/30';
      statusText = 'OK';
      statusLed = '<span class="w-1.5 h-1.5 rounded-full bg-emerald-500"></span>';
    }

    const taskTitle = TaskTypeNames[m.task_type] || m.task_type;

    return `
      <div class="spotlight-card p-4 shadow-card-lift flex flex-col justify-between ${cardExtraClasses}">
        <div>
          <!-- Header -->
          <div class="flex items-start justify-between gap-2 mb-3">
            <div class="min-w-0">
              <span class="text-xs font-mono text-[var(--accent-primary)] font-semibold">${escapeHtml(printerName)}</span>
              <h4 class="text-xs font-semibold text-[var(--text-main)] mt-0.5">${escapeHtml(taskTitle)}</h4>
            </div>
            <div class="flex items-center gap-1.5 px-2 py-0.5 rounded text-xs font-mono font-bold border ${statusBadge} shrink-0">
              ${statusLed}
              <span>${statusText}</span>
            </div>
          </div>

          <!-- Dual Gauges -->
          <div class="space-y-3 py-2 border-t border-[var(--border-color)]">
            <!-- 1. Hours Gauge -->
            <div ${intervalHours ? '' : 'hidden'}>
              <div class="flex justify-between items-center text-xs mb-1">
                <span class="text-[var(--text-muted)] flex items-center gap-1">
                  <i data-lucide="clock" class="w-3.5 h-3.5 text-cyan-500"></i>
                  Моточасы:
                </span>
                <span class="font-mono tabular-numbers text-[var(--text-main)] text-xs">
                  <strong>${hoursElapsed.toFixed(1)}</strong> / ${intervalHours} ч (${hoursPercent}%)
                </span>
              </div>
              <div class="h-1.5 w-full bg-zinc-200 dark:bg-zinc-800 rounded-full overflow-hidden">
                <div class="h-full rounded-full transition-all duration-300 liquid-shimmer ${
                  hoursPercent >= 100 ? 'bg-rose-500' : hoursPercent >= 80 ? 'bg-amber-500' : 'bg-cyan-500'
                }" style="width: ${Math.min(100, hoursPercent)}%"></div>
              </div>
            </div>

            <!-- 2. Days Gauge -->
            <div ${intervalDays ? '' : 'hidden'}>
              <div class="flex justify-between items-center text-xs mb-1">
                <span class="text-[var(--text-muted)] flex items-center gap-1">
                  <i data-lucide="calendar" class="w-3.5 h-3.5 text-amber-500"></i>
                  Календарные дни:
                </span>
                <span class="font-mono tabular-numbers text-[var(--text-main)] text-xs">
                  <strong>${daysElapsed}</strong> / ${intervalDays} дн (${daysPercent}%)
                </span>
              </div>
              <div class="h-1.5 w-full bg-zinc-200 dark:bg-zinc-800 rounded-full overflow-hidden">
                <div class="h-full rounded-full transition-all duration-300 liquid-shimmer ${
                  daysPercent >= 100 ? 'bg-rose-500' : daysPercent >= 80 ? 'bg-amber-500' : 'bg-emerald-500'
                }" style="width: ${Math.min(100, daysPercent)}%"></div>
              </div>
            </div>
          </div>
        </div>

        <!-- Action Row: Edit Intervals + 1-Click Done Action -->
        <div class="pt-3 border-t border-[var(--border-color)] mt-2 flex items-center justify-between">
          <button onclick="window.openEditMaintenanceModal('${m.id}')"
                  class="btn-spring px-2.5 py-1.5 rounded-lg text-xs font-medium bg-[var(--bg-surface)] hover:bg-[var(--bg-card-hover)] border border-[var(--border-color)] text-[var(--text-muted)] hover:text-[var(--text-main)] flex items-center gap-1.5"
                  title="Изменить регламентные интервалы часов и дней">
            <i data-lucide="sliders" class="w-3.5 h-3.5 text-amber-500"></i>
            <span>Интервалы</span>
          </button>

          <button onclick="window.handleMaintClick('${m.id}')"
                  class="btn-spring px-3 py-1.5 rounded-lg text-xs font-semibold bg-emerald-600 hover:bg-emerald-500 text-white flex items-center gap-1.5 shadow-sm">
            <i data-lucide="check" class="w-3.5 h-3.5"></i>
            <span>Выполнено</span>
          </button>
        </div>
      </div>
    `;
  }).join('');

  if (window.lucide) window.lucide.createIcons();
}

/**
 * Executes 1-click completion of maintenance task
 */
export async function executeCompleteMaintenance(taskId, appState, onUpdate) {
  return mutation('maintenance-'+taskId, async () => {
    const task = appState.maintenance.find(t => String(t.id) === String(taskId));
    if (!task) return;
    try {
      const saved = await apiJson('/api/v1/maintenance/'+taskId+'/complete', {method:'POST'});
      Object.assign(task, saved);
      showToast('Обслуживание записано', 'Дата и наработка сохранены в истории.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Не удалось сохранить ТО', error.message, 'error'); }
  });
}

export function handleMaintClick(taskId) {
  const appState = window.__APP_STATE__;
  if (!appState) return;
  executeCompleteMaintenance(taskId, appState, window.refreshAllUI);
}

/**
 * Opens Add Printer Wizard Modal
 */
export function openAddPrinterModal() {
  goToPrinterWizardStep(1);
  handlePrinterPresetChange('bambu_x1c');
  openModalWithAnimation('modal-add-printer');
}

/**
 * Handles preset change in Add Printer Wizard
 */
export function handlePrinterPresetChange(presetKey) {
  const p = PrinterPresets[presetKey] || PrinterPresets['custom'];
  const nameInput = document.getElementById('wizard-printer-name');
  const modelInput = document.getElementById('wizard-printer-model');
  const kinematicsInput = document.getElementById('wizard-printer-kinematics');
  const nozzleInput = document.getElementById('wizard-printer-nozzle');
  const connSelect = document.getElementById('wizard-printer-conn-type');
  const portInput = document.getElementById('wizard-printer-port');

  if (nameInput) nameInput.value = p.name;
  if (modelInput) modelInput.value = p.model;
  if (kinematicsInput) kinematicsInput.value = p.kinematics;
  if (nozzleInput) nozzleInput.value = p.nozzle_diameter;
  if (connSelect) {
    connSelect.value = p.connection_type;
    toggleWizardConnFields(p.connection_type);
  }
  if (portInput) portInput.value = p.port;
}

/**
 * Step navigation router for Add Printer Wizard
 */
export function nextPrinterWizardStep() {
  const currentStepEl = document.getElementById(`printer-wizard-step-${newPrinterWizardStep}`);
  if (currentStepEl) {
    const inputs = currentStepEl.querySelectorAll('input, select');
    for (const input of inputs) {
      if (input.checkValidity && !input.checkValidity()) {
        if (input.reportValidity) input.reportValidity();
        return;
      }
    }
  }
  if (newPrinterWizardStep < 3) {
    goToPrinterWizardStep(newPrinterWizardStep + 1);
  }
}

export function prevPrinterWizardStep() {
  if (newPrinterWizardStep > 1) {
    goToPrinterWizardStep(newPrinterWizardStep - 1);
  }
}

/**
 * Controls step navigation in Add Printer Wizard
 */
export function goToPrinterWizardStep(step) {
  newPrinterWizardStep = Math.max(1, Math.min(3, parseInt(step, 10) || 1));
  const step1 = document.getElementById('printer-wizard-step-1');
  const step2 = document.getElementById('printer-wizard-step-2');
  const step3 = document.getElementById('printer-wizard-step-3');
  const prevBtn = document.getElementById('printer-wizard-prev-btn');
  const nextBtn = document.getElementById('printer-wizard-next-btn');
  const submitBtn = document.getElementById('printer-wizard-submit-btn');
  const stepIndicator = document.getElementById('printer-wizard-step-indicator');

  if (step1) step1.classList.toggle('hidden', newPrinterWizardStep !== 1);
  if (step2) step2.classList.toggle('hidden', newPrinterWizardStep !== 2);
  if (step3) step3.classList.toggle('hidden', newPrinterWizardStep !== 3);

  if (prevBtn) prevBtn.classList.toggle('hidden', newPrinterWizardStep === 1);
  if (nextBtn) nextBtn.classList.toggle('hidden', newPrinterWizardStep === 3);
  if (submitBtn) submitBtn.classList.toggle('hidden', newPrinterWizardStep !== 3);

  if (stepIndicator) stepIndicator.textContent = `Шаг ${newPrinterWizardStep} из 3`;

  // Update summary on step 3
  if (newPrinterWizardStep === 3) {
    const name = document.getElementById('wizard-printer-name')?.value || '3D Printer';
    const model = document.getElementById('wizard-printer-model')?.value || '';
    const kinematics = document.getElementById('wizard-printer-kinematics')?.value || 'CoreXY';
    const conn = document.getElementById('wizard-printer-conn-type')?.value || 'standalone';
    const host = document.getElementById('wizard-printer-host')?.value || 'Автономный';
    const nozzle = document.getElementById('wizard-printer-nozzle')?.value || '0.4';
    const hours = document.getElementById('wizard-printer-hours')?.value || '0.0';

    const sumName = document.getElementById('wizard-sum-name');
    const sumModel = document.getElementById('wizard-sum-model');
    const sumConn = document.getElementById('wizard-sum-conn');
    const sumNozzle = document.getElementById('wizard-sum-nozzle');
    const sumHours = document.getElementById('wizard-sum-hours');

    if (sumName) sumName.textContent = name;
    if (sumModel) sumModel.textContent = `${model} (${kinematics})`;
    if (sumConn) sumConn.textContent = conn === 'standalone' ? 'АВТОНОМНЫЙ' : `${conn.toUpperCase()} (${host})`;
    if (sumNozzle) sumNozzle.textContent = `${nozzle} мм`;
    if (sumHours) sumHours.textContent = `${hours} ч`;
  }
}

export function handleWizardConnTypeChange(connType) {
  const hostGroup = document.getElementById('wizard-conn-host-group');
  if (hostGroup) {
    hostGroup.classList.toggle('hidden', connType === 'standalone');
  }
}

function toggleWizardConnFields(connType) {
  handleWizardConnTypeChange(connType);
}

/**
 * Saves new printer from wizard via POST /api/v1/printers
 */
export async function handleSaveNewPrinter(e, appState, onUpdate) {
  if (e && e.preventDefault) e.preventDefault();

  const name = document.getElementById('wizard-printer-name').value.trim();
  const model = document.getElementById('wizard-printer-model').value.trim();
  const kinematics = document.getElementById('wizard-printer-kinematics').value;
  const nozzle = parseFloat(document.getElementById('wizard-printer-nozzle').value) || 0.4;
  const hours = parseFloat(document.getElementById('wizard-printer-hours')?.value) || 0.0;
  const connType = document.getElementById('wizard-printer-conn-type').value;
  const host = document.getElementById('wizard-printer-host')?.value.trim() || '';
  const port = parseInt(document.getElementById('wizard-printer-port')?.value, 10) || 7125;
  const apiKey = document.getElementById('wizard-printer-api-key')?.value.trim() || '';

  const newPrinterData = {
    name: name,
    model: model,
    kinematics: kinematics,
    nozzle_diameter: nozzle,
    total_print_hours: hours,
    connection_type: connType,
    ip_address: host,
    host: host,
    port: port,
    api_key: apiKey,
    is_online: connType !== 'standalone' && host.length > 0,
    current_state: 'idle'
  };

  return mutation('create-printer', async () => {
    try {
      const saved = await apiJson('/api/v1/printers', jsonRequest('POST', newPrinterData));
      appState.printers.push(saved);
      closeModalWithAnimation('modal-add-printer');
      showToast('Принтер добавлен', saved.name, 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Принтер не сохранён', error.message, 'error'); }
  });
}

/**
 * Opens Safe Delete Printer Confirmation Modal
 */
export function openDeletePrinterModal(printerId, appState) {
  const p = (appState?.printers || window.__APP_STATE__?.printers || []).find(item => String(item.id) === String(printerId));
  if (!p) return;

  printerToDeleteId = printerId;
  const nameEl = document.getElementById('delete-printer-confirm-name');
  if (nameEl) nameEl.textContent = p.name;

  openModalWithAnimation('modal-delete-printer');
}

async function apiErrorMessage(response) {
  try {
    const body = await response.json();
    if (typeof body.detail === 'string') return body.detail;
  } catch (error) {
    // Fall through to the HTTP status when the server did not return JSON.
  }
  return `HTTP ${response.status}`;
}

/**
 * Confirms and executes printer deletion via DELETE /api/v1/printers/{id}
 */
export async function confirmDeletePrinter(appState, onUpdate) {
  if (!printerToDeleteId) return;

  const id = printerToDeleteId;
  const p = (appState.printers || []).find(item => String(item.id) === String(id));
  const printerName = p ? p.name : `Принтер #${id}`;

  if (!appState.isMockMode) {
    try {
      const res = await fetch(`/api/v1/printers/${id}`, { method: 'DELETE' });
      if (!res.ok) {
        showToast('Не удалось удалить принтер', await apiErrorMessage(res), 'error');
        return;
      }
    } catch (err) {
      showToast('Не удалось удалить принтер', err.message || 'Сервер недоступен.', 'error');
      return;
    }
  }

  // Remove from local appState
  appState.printers = (appState.printers || []).filter(item => String(item.id) !== String(id));
  appState.maintenance = (appState.maintenance || []).filter(item => String(item.printer_id) !== String(id));

  printerToDeleteId = null;
  closeModalWithAnimation('modal-delete-printer');
  showToast('Принтер удален', `${printerName} удален из парка станков`, 'info');
  if (onUpdate) onUpdate();
}

/**
 * Configures printer IP connection modal
 */
export function configurePrinterConnectionModal(printerId, appState) {
  const p = (appState?.printers || window.__APP_STATE__?.printers || []).find(item => String(item.id) === String(printerId));
  if (!p) return;

  document.getElementById('conn-printer-id').value = p.id;
  document.getElementById('conn-printer-name-title').textContent = `${p.name} (${p.model || p.kinematics})`;
  
  const connType = p.connection_type || (p.host ? 'moonraker' : 'standalone');
  const connSelect = document.getElementById('conn-printer-type');
  if (connSelect) connSelect.value = connType;

  const hostInput = document.getElementById('conn-printer-host');
  if (hostInput) hostInput.value = p.host || p.ip_address || '';

  const portInput = document.getElementById('conn-printer-port');
  const isBambu = connType === 'bambu_local' || connType === 'bambu';
  if (portInput) portInput.value = p.port || (isBambu ? 8883 : connType === 'octoprint' ? 80 : 7125);

  const keyInput = document.getElementById('conn-printer-api-key');
  if (keyInput) { keyInput.value = ''; keyInput.placeholder = isBambu ? '8-значный Access Code (оставьте пустым для сохранения)' : 'Оставьте пустым, чтобы сохранить текущий ключ'; }

  const serialInput = document.getElementById('conn-printer-serial');
  if (serialInput) serialInput.value = p.serial_number || '';

  const hoursInput = document.getElementById('conn-printer-hours');
  if (hoursInput) hoursInput.defaultValue = hoursInput.value = p.total_print_hours ?? '';

  const isCloud = connType === 'bambu_cloud';
  const isLocalBambu = connType === 'bambu_local' || connType === 'bambu';

  const cloudUidInput = document.getElementById('conn-cloud-user-id');
  if (cloudUidInput) cloudUidInput.value = p.cloud_user_id || '';

  const cloudRegionSelect = document.getElementById('conn-cloud-region');
  if (cloudRegionSelect) cloudRegionSelect.value = p.cloud_region || 'global';

  const cloudTokenInput = document.getElementById('conn-cloud-token');
  if (cloudTokenInput) {
    cloudTokenInput.value = isCloud ? (p.api_key || '') : '';
  }

  const cloudAuthStatus = document.getElementById('conn-cloud-auth-status');
  if (cloudAuthStatus) {
    if (isCloud && p.cloud_user_id) {
      cloudAuthStatus.textContent = `UID: ${p.cloud_user_id}`;
    } else {
      cloudAuthStatus.textContent = '';
    }
  }

  handleConnTypeChange(connType);

  if (isCloud) {
    fetchCloudStatus(p.id);
  } else {
    setBambuCloudState('not_configured');
  }

  const testResult = document.getElementById('conn-test-result');
  if (testResult) {
    testResult.className = 'hidden';
    testResult.innerHTML = '';
  }

  openModalWithAnimation('modal-printer-connection');
}

export function handleConnTypeChange(connType) {
  const hostGroup = document.getElementById('conn-host-group');
  const apiKeyGroup = document.getElementById('conn-api-key-group');
  const serialGroup = document.getElementById('conn-serial-group');
  const keyLabel = document.getElementById('conn-key-label');
  const keyInput = document.getElementById('conn-printer-api-key');
  const portInput = document.getElementById('conn-printer-port');
  const testBtn = document.getElementById('conn-btn-test');
  const bambuGuidance = document.getElementById('conn-bambu-guidance');
  const cloudSection = document.getElementById('conn-cloud-section');

  const isCloud = connType === 'bambu_cloud';
  const isLocalBambu = connType === 'bambu_local' || connType === 'bambu';

  if (cloudSection) cloudSection.classList.toggle('hidden', !isCloud);
  if (bambuGuidance) bambuGuidance.classList.toggle('hidden', !isLocalBambu);

  if (connType === 'standalone') {
    if (hostGroup) hostGroup.classList.add('hidden');
    if (apiKeyGroup) apiKeyGroup.classList.add('hidden');
    if (serialGroup) serialGroup.classList.add('hidden');
    if (testBtn) testBtn.classList.add('hidden');
  } else if (isCloud) {
    if (hostGroup) hostGroup.classList.add('hidden');
    if (apiKeyGroup) apiKeyGroup.classList.add('hidden');
    if (serialGroup) serialGroup.classList.remove('hidden');
    if (testBtn) testBtn.classList.remove('hidden');
  } else {
    if (hostGroup) hostGroup.classList.remove('hidden');
    if (apiKeyGroup) apiKeyGroup.classList.remove('hidden');
    if (testBtn) testBtn.classList.remove('hidden');
    if (serialGroup) {
      serialGroup.classList.toggle('hidden', !isLocalBambu);
    }

    if (keyLabel) {
      keyLabel.textContent = isLocalBambu
        ? 'Код доступа Access Code (8 символов с экрана P1S)'
        : 'API-ключ / Токен доступа';
    }
    if (keyInput && !keyInput.value) {
      keyInput.placeholder = isLocalBambu
        ? '8-значный Access Code принтера'
        : 'Токен доступа или API-ключ';
    }

    if (portInput) {
      if (isLocalBambu) {
        portInput.value = 8883;
      } else if (connType === 'octoprint') {
        portInput.value = 80;
      } else if (!portInput.value || portInput.value === '8883') {
        portInput.value = 7125;
      }
    }
  }
}

/**
 * Detects Bambu Studio local profiles from appdata
/**
 * Updates visual status badge and description for Bambu Cloud
 */
export function setBambuCloudState(state, info = {}) {
  const badge = document.getElementById('conn-cloud-status-badge');
  const text = document.getElementById('conn-cloud-status-text');
  const desc = document.getElementById('conn-cloud-status-desc');
  const btnText = document.getElementById('conn-btn-cloud-login-text');
  if (!badge) return;

  const baseBadge = 'px-2.5 py-0.5 rounded-full text-[11px] font-mono font-semibold flex items-center gap-1.5 border ';

  switch (state) {
    case 'authorizing':
      badge.className = baseBadge + 'bg-amber-500/10 text-amber-500 border-amber-500/30';
      badge.innerHTML = '<span class="w-2 h-2 rounded-full bg-amber-400 animate-spin"></span><span>Авторизация...</span>';
      if (desc) desc.textContent = 'Проверка учетных данных Bambu Cloud и получение сессионного токена...';
      if (btnText) btnText.textContent = 'Авторизация...';
      break;

    case 'syncing':
      badge.className = baseBadge + 'bg-cyan-500/10 text-cyan-500 border-cyan-500/30';
      badge.innerHTML = '<span class="w-2 h-2 rounded-full bg-cyan-400 animate-pulse"></span><span>Синхронизация...</span>';
      if (desc) desc.textContent = 'Подключение к брокеру us.mqtt.bambulab.com:8883 и запрос телеметрии...';
      if (btnText) btnText.textContent = 'Синхронизация...';
      break;

    case 'connected':
      badge.className = baseBadge + 'bg-emerald-500/10 text-emerald-500 dark:text-emerald-400 border-emerald-500/30';
      badge.innerHTML = '<span class="w-2 h-2 rounded-full bg-emerald-400"></span><span>Подключено</span>';
      if (desc) {
        const devStatus = info.device_online ? '🟢 В сети' : '⚪ Офлайн';
        const accountStr = info.username || info.email || (info.cloud_user_id ? `UID: ${info.cloud_user_id}` : 'Bambu Cloud');
        const snStr = info.serial_number ? `SN: ${info.serial_number}` : '';
        let diagText = '';
        if (info.diagnostics && info.diagnostics.last_connack) {
          const d = info.diagnostics;
          const connStatus = d.last_connack?.status || 'OK';
          const msgCount = d.messages_count || 0;
          diagText = ` [MQTT: ${connStatus}, сообщений: ${msgCount}]`;
        }
        desc.textContent = `Аккаунт: ${accountStr}. Станок ${snStr} — ${devStatus}. Фоновая телеметрия и поток AMS активны.${diagText}`;
      }
      if (btnText) btnText.textContent = 'Обновить подключение';
      break;

    case 'auth_required':
      badge.className = baseBadge + 'bg-rose-500/10 text-rose-500 border-rose-500/30';
      badge.innerHTML = '<span class="w-2 h-2 rounded-full bg-rose-400"></span><span>Требуется повторный вход</span>';
      if (desc) desc.textContent = 'Срок действия сессии Bambu Cloud истек (401). Введите пароль для возобновления синхронизации.';
      if (btnText) btnText.textContent = 'Войти повторно';
      break;

    case 'not_configured':
    default:
      badge.className = baseBadge + 'bg-slate-500/10 text-slate-400 border-slate-500/20';
      badge.innerHTML = '<span class="w-2 h-2 rounded-full bg-slate-400"></span><span>Не подключено</span>';
      if (desc) desc.textContent = 'Официальный протокол Bambu Cloud (TLS 8883). Внешний браузерный OAuth не предоставляется производителем; авторизация выполняется напрямую через защищенный API облака Bambu Lab с автопривязкой станка.';
      if (btnText) btnText.textContent = 'Войти и подключить станок';
      break;
  }
}

/**
 * Fetches current Bambu Cloud connection status from backend
 */
export async function fetchCloudStatus(printerId) {
  try {
    const res = await apiJson(`/api/v1/printers/${printerId}/bambu/cloud/status`);
    setBambuCloudState(res.status, res);
  } catch (err) {
    setBambuCloudState('not_configured');
  }
}

/**
 * Detects Bambu Studio local profiles from appdata
 */
export async function detectLocalBambuStudio() {
  try {
    const res = await apiJson('/api/v1/bambu/cloud/detect-local', { method: 'GET' });
    if (!res.found) {
      showToast('Bambu Studio', 'Локальные профили Bambu Studio не найдены в AppData', 'info');
      return;
    }

    let detectedUid = '';
    let detectedSn = '';

    if (res.account_ids && res.account_ids.length > 0) {
      detectedUid = res.account_ids[0];
      const uidInput = document.getElementById('conn-cloud-user-id');
      if (uidInput) uidInput.value = detectedUid;
    }

    if (res.printers && res.printers.length > 0) {
      const p = res.printers[0];
      detectedSn = p.serial_number;
      const serialInput = document.getElementById('conn-printer-serial');
      if (serialInput) serialInput.value = detectedSn;

      const keyInput = document.getElementById('conn-printer-api-key');
      if (keyInput && p.access_code) keyInput.value = p.access_code;
    }

    const hint = document.getElementById('conn-cloud-account-hint');
    if (hint && detectedUid) {
      hint.textContent = `Обнаружен UID: ${detectedUid}`;
    }

    showToast(
      'Bambu Studio обнаружен',
      `Аккаунт UID: ${detectedUid || '—'}, Станок SN: ${detectedSn || '01P00C572100028'}`,
      'success'
    );
  } catch (err) {
    showToast('Ошибка поиска', err.message, 'error');
  }
}

/**
 * Submits Bambu Cloud login and automatically binds printer in single atomic operation
 */
export async function submitCloudLoginAndBind(appState, onUpdate) {
  const id = document.getElementById('conn-printer-id')?.value;
  const email = document.getElementById('conn-cloud-email')?.value.trim();
  const password = document.getElementById('conn-cloud-password')?.value.trim();
  const code = document.getElementById('conn-cloud-2fa-code')?.value.trim();
  const region = document.getElementById('conn-cloud-region')?.value || 'global';
  const targetSerial = document.getElementById('conn-printer-serial')?.value.trim() || '';
  const btn = document.getElementById('conn-btn-cloud-login-bind');

  if (!email || (!password && !code)) {
    showToast('Вход Bambu Cloud', 'Введите email и пароль (или код подтверждения)', 'warning');
    return;
  }

  setBambuCloudState('authorizing');
  if (btn) btn.disabled = true;

  try {
    const payload = {
      account: email,
      password: password,
      region: region,
      target_serial: targetSerial,
    };
    if (code) payload.code = code;

    const res = await apiJson(`/api/v1/printers/${id}/bambu/cloud/login-and-bind`, jsonRequest('POST', payload));

    if (res.requires_code) {
      setBambuCloudState('authorizing');
      const row2fa = document.getElementById('conn-cloud-2fa-row');
      if (row2fa) {
        row2fa.classList.remove('hidden');
        document.getElementById('conn-cloud-2fa-code')?.focus();
      }
      showToast('Код безопасности', 'Bambu Lab отправил проверочный код на email. Введите его и нажмите «Подтвердить».', 'info');
      return;
    }

    if (!res.success) {
      throw new Error(res.error || 'Ошибка авторизации Bambu Cloud');
    }

    setBambuCloudState('syncing');

    // Populate hidden inputs for persistence
    const tokenInput = document.getElementById('conn-cloud-token');
    if (tokenInput && res.printer?.api_key) tokenInput.value = res.printer.api_key;
    const uidInput = document.getElementById('conn-cloud-user-id');
    if (uidInput && res.user_id) uidInput.value = res.user_id;
    const serialInput = document.getElementById('conn-printer-serial');
    if (serialInput && res.device?.serial_number) serialInput.value = res.device.serial_number;

    const row2fa = document.getElementById('conn-cloud-2fa-row');
    if (row2fa) row2fa.classList.add('hidden');

    // Update printer in appState
    if (appState && Array.isArray(appState.printers)) {
      const target = appState.printers.find(p => String(p.id) === String(id));
      if (target && res.printer) Object.assign(target, res.printer);
    }

    setBambuCloudState('connected', {
      username: res.username,
      email: res.email,
      user_id: res.user_id,
      serial_number: res.device?.serial_number || targetSerial,
      device_online: res.device?.online ?? true,
    });

    showToast(
      'Bambu Cloud подключен',
      `Станок ${res.device?.name || 'P1S'} привязан к аккаунту ${res.username || email}. Потоковая телеметрия запущена.`,
      'success'
    );

    if (onUpdate) await onUpdate();

    setTimeout(() => {
      closeModalWithAnimation('modal-printer-connection');
    }, 1200);

  } catch (err) {
    setBambuCloudState('not_configured');
    showToast('Ошибка подключения', err.message, 'error');
  } finally {
    if (btn) btn.disabled = false;
  }
}

// Backward-compatibility alias
export const submitCloudLogin = submitCloudLoginAndBind;

/**
 * Connects Bambu Cloud manually using direct token input
 */
export async function submitManualCloudConnect(appState, onUpdate) {
  const id = document.getElementById('conn-printer-id')?.value;
  const token = document.getElementById('conn-cloud-token')?.value.trim();
  const accountId = document.getElementById('conn-cloud-user-id')?.value.trim();
  const serial = document.getElementById('conn-printer-serial')?.value.trim() || '';
  const region = document.getElementById('conn-cloud-region')?.value || 'global';

  if (!token || !accountId || !serial) {
    showToast('Параметры Bambu Cloud', 'Укажите токен, ID аккаунта (UID) и серийный номер станка', 'warning');
    return;
  }

  setBambuCloudState('syncing');
  try {
    const payload = { token, account_id: accountId, serial_number: serial, region };
    const saved = await apiJson(`/api/v1/printers/${id}/bambu/cloud/connect`, jsonRequest('POST', payload));
    if (appState && Array.isArray(appState.printers)) {
      const target = appState.printers.find(p => String(p.id) === String(id));
      if (target && saved.printer) Object.assign(target, saved.printer);
    }
    setBambuCloudState('connected', {
      cloud_user_id: accountId,
      serial_number: serial,
      device_online: saved.device_info?.online ?? true,
    });
    showToast('Облако подключено', 'Bambu Cloud синхронизирует станок.', 'success');
    if (onUpdate) await onUpdate();
    setTimeout(() => {
      closeModalWithAnimation('modal-printer-connection');
    }, 1000);
  } catch (err) {
    setBambuCloudState('not_configured');
    showToast('Ошибка подключения', err.message, 'error');
  }
}

/**
 * Loads devices bound to the Bambu account
 */
export async function loadCloudDevices(token, region) {
  try {
    const res = await apiJson('/api/v1/bambu/cloud/devices', jsonRequest('POST', { token, region }));
    if (!res.success) throw new Error(res.error || 'Не удалось загрузить устройства');

    const devices = res.devices || [];
    const grp = document.getElementById('conn-cloud-devices-group');
    const sel = document.getElementById('conn-cloud-devices-select');
    if (!grp || !sel) return;

    if (devices.length > 0) {
      grp.classList.remove('hidden');
      sel.innerHTML = '<option value="">-- Выберите принтер --</option>' +
        devices.map(d => `<option value="${escapeHtml(d.serial_number)}">${escapeHtml(d.name)} (${escapeHtml(d.model)}) — ${d.online ? '🟢 Онлайн' : '⚪ Офлайн'}</option>`).join('');

      const currSerial = document.getElementById('conn-printer-serial')?.value;
      if (currSerial && devices.some(d => d.serial_number === currSerial)) {
        sel.value = currSerial;
      } else if (devices.length === 1) {
        sel.value = devices[0].serial_number;
        handleCloudDeviceSelect(devices[0].serial_number);
      }
    } else {
      showToast('Устройства Bambu', 'В вашем аккаунте нет привязанных 3D-принтеров', 'info');
    }
  } catch (err) {
    console.warn('loadCloudDevices error:', err.message);
  }
}

export function handleCloudDeviceSelect(serial) {
  if (!serial) return;
  const serialInput = document.getElementById('conn-printer-serial');
  if (serialInput) serialInput.value = serial;
}

/**
 * Real-time connection tester
 */
export async function testPrinterConnection(appState) {
  const id = document.getElementById('conn-printer-id').value;
  const type = document.getElementById('conn-printer-type').value;
  const isCloud = type === 'bambu_cloud';
  const key = isCloud
    ? (document.getElementById('conn-cloud-token')?.value.trim() || document.getElementById('conn-printer-api-key')?.value.trim())
    : document.getElementById('conn-printer-api-key').value.trim();
  const serial = document.getElementById('conn-printer-serial')?.value.trim();
  const host = isCloud ? '' : document.getElementById('conn-printer-host').value.trim();
  const defaultPort = (type === 'bambu_local' || type === 'bambu') ? 8883 : (type === 'octoprint' ? 80 : 7125);
  const port = Number(document.getElementById('conn-printer-port').value) || defaultPort;
  const region = document.getElementById('conn-cloud-region')?.value || 'global';
  const accountId = document.getElementById('conn-cloud-user-id')?.value.trim();

  const payload = {
    connection_type: type === 'standalone' ? 'offline' : type,
    ip_address: host,
    port: port
  };
  if (key) payload.api_key = key;
  if (serial) payload.serial_number = serial;
  if (region) payload.cloud_region = region;
  if (accountId) payload.cloud_user_id = accountId;

  const box = document.getElementById('conn-test-result');
  const button = document.getElementById('conn-btn-test');
  button.disabled = true;
  box.classList.remove('hidden');
  box.className = 'p-3 rounded-xl text-xs font-mono bg-cyan-500/10 border border-cyan-500/30 text-cyan-600 dark:text-cyan-400';
  box.textContent = isCloud ? 'Опрашиваем Bambu Cloud API и статус устройства...' : 'Опрашиваем принтер по локальной сети...';
  try {
    const result = await apiJson('/api/v1/printers/'+id+'/test-connection', jsonRequest('POST', payload));
    if (!result.connected) throw new Error(result.detail || 'Принтер недоступен');
    box.className = 'p-3 rounded-xl text-xs font-mono bg-emerald-500/10 border border-emerald-500/30 text-emerald-600 dark:text-emerald-400';
    box.textContent = result.detail || 'Подключение успешно установлено. Телеметрия отвечает.';
    showToast('Принтер отвечает', result.detail || payload.ip_address, 'success');
  } catch (error) {
    box.className = 'p-3 rounded-xl text-xs font-mono bg-rose-500/10 border border-rose-500/30 text-rose-500';
    box.textContent = 'Не удалось подключиться: ' + error.message;
    showToast('Ошибка подключения', error.message, 'error');
  } finally {
    button.disabled = false;
  }
}

/**
 * Saves printer connection configuration
 */
export async function savePrinterConnection(e, appState, onUpdate) {
  e?.preventDefault();
  const id = document.getElementById('conn-printer-id').value;
  const type = document.getElementById('conn-printer-type').value;
  const isCloud = type === 'bambu_cloud';
  const key = isCloud
    ? (document.getElementById('conn-cloud-token')?.value.trim() || document.getElementById('conn-printer-api-key')?.value.trim())
    : document.getElementById('conn-printer-api-key').value.trim();
  const serial = document.getElementById('conn-printer-serial')?.value.trim();
  const hoursInput = document.getElementById('conn-printer-hours');
  const hoursChanged = hoursInput && hoursInput.value !== '' && hoursInput.value !== hoursInput.defaultValue;
  const defaultPort = (type === 'bambu_local' || type === 'bambu') ? 8883 : (type === 'octoprint' ? 80 : 7125);
  const region = document.getElementById('conn-cloud-region')?.value || 'global';
  const accountId = document.getElementById('conn-cloud-user-id')?.value.trim();

  return mutation('connection-'+id, async () => {
    try {
      if (isCloud) {
        if (!key || !accountId || !serial) {
          throw new Error('Для Bambu Cloud необходимы: токен, ID аккаунта и серийный номер');
        }
        const cloudPayload = {
          token: key,
          account_id: accountId,
          serial_number: serial,
          region: region
        };
        const saved = await apiJson(`/api/v1/printers/${id}/bambu/cloud/connect`, jsonRequest('POST', cloudPayload));
        const target = appState.printers.find(p => String(p.id) === String(id));
        if (target && saved.printer) Object.assign(target, saved.printer);
        
        if (hoursChanged) {
          await apiJson('/api/v1/printers/'+id, jsonRequest('PATCH', { total_print_hours: Number(hoursInput.value) }));
        }

        closeModalWithAnimation('modal-printer-connection');
        showToast('Облако подключено', 'Bambu Cloud синхронизирует станок.', 'success');
        if (onUpdate) await onUpdate();
        return;
      }

      const patch = {
        connection_type: type === 'standalone' ? 'offline' : type,
        ip_address: type === 'standalone' ? '' : document.getElementById('conn-printer-host').value.trim(),
        port: Number(document.getElementById('conn-printer-port').value) || defaultPort
      };
      if (key) patch.api_key = key; // Blank input preserves server secret
      if (serial !== undefined) patch.serial_number = serial;
      if (hoursChanged) {
        patch.total_print_hours = Number(hoursInput.value);
      }

      const saved = await apiJson('/api/v1/printers/'+id, jsonRequest('PATCH', patch));
      const target = appState.printers.find(p => String(p.id) === String(id));
      if (target) Object.assign(target, saved);

      // If Bambu connection, activate live background connection
      if (saved.connection_type === 'bambu_local' || saved.connection_type === 'bambu') {
        try {
          await apiJson(`/api/v1/printers/${id}/bambu/connect`, jsonRequest('POST', {}));
        } catch (bambuErr) {
          console.warn('Bambu live connect trigger note:', bambuErr.message);
        }
      }

      closeModalWithAnimation('modal-printer-connection');
      showToast('Настройки сохранены', 'Телеметрия станка обновляется.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) {
      showToast('Подключение не сохранено', error.message, 'error');
    }
  });
}

/**
 * Synchronizes printer telemetry via POST /api/v1/printers/{id}/sync
 */
export async function syncPrinterTelemetry(printerId, appState, onUpdate) {
  const printer = (appState.printers || []).find(p => String(p.id) === String(printerId));
  const syncBtn = document.getElementById(`btn-sync-printer-${printerId}`);

  if (syncBtn) {
    syncBtn.classList.add('animate-spin', 'text-cyan-500');
  }

  try {
    const res = await fetch(`/api/v1/printers/${printerId}/sync`, {
      method: 'POST'
    });

    if (!res.ok) {
      let detail = `HTTP ${res.status}`;
      try {
        const body = await res.json();
        if (typeof body.detail === 'string') detail = body.detail;
      } catch (error) {}
      showToast('Ошибка телеметрии', `${printer?.name || 'Принтер'}: ${detail}`, 'error');
      return;
    }
    const data = await res.json();
    if (printer) Object.assign(printer, data);
    showToast('Синхронизировано', `${printer?.name || 'Принтер'}: телеметрия обновлена`, 'success');
    if (onUpdate) onUpdate();
  } catch (err) {
    showToast('Ошибка телеметрии', `${printer?.name || 'Принтер'}: сервер недоступен. Данные не обновлены.`, 'error');
  } finally {
    if (syncBtn) {
      setTimeout(() => {
        syncBtn.classList.remove('animate-spin', 'text-cyan-500');
      }, 500);
    }
  }
}

/**
 * Opens Edit Printer Modal (Name, Model, Nozzle, Total Hours)
 */
export function openEditPrinterModal(printerId, appState) {
  const state = appState || window.__APP_STATE__;
  const p = (state?.printers || []).find(item => String(item.id) === String(printerId));
  if (!p) return;

  const idInput = document.getElementById('edit-printer-id');
  const nameInput = document.getElementById('edit-printer-name');
  const modelInput = document.getElementById('edit-printer-model');
  const nozzleInput = document.getElementById('edit-printer-nozzle');
  const hoursInput = document.getElementById('edit-printer-hours');

  if (idInput) idInput.value = p.id;
  if (nameInput) nameInput.value = p.name;
  if (modelInput) modelInput.value = p.model || '';
  if (nozzleInput) nozzleInput.value = p.nozzle_diameter || 0.4;
  if (hoursInput) hoursInput.defaultValue = hoursInput.value = p.total_print_hours ?? 0;

  openModalWithAnimation('modal-edit-printer');
}

/**
 * Saves edited printer parameters via PATCH /api/v1/printers/{id}
 */
export async function handleSaveEditPrinter(e, appState, onUpdate) {
  if (e && e.preventDefault) e.preventDefault();

  const id = document.getElementById('edit-printer-id')?.value;
  const p = (appState?.printers || window.__APP_STATE__?.printers || []).find(item => String(item.id) === String(id));
  if (!p) return;

  const name = document.getElementById('edit-printer-name')?.value.trim();
  const model = document.getElementById('edit-printer-model')?.value.trim();
  const nozzle = parseFloat(document.getElementById('edit-printer-nozzle')?.value) || 0.4;
  const hoursInput = document.getElementById('edit-printer-hours');

  const patchData = {
    name: name,
    model: model,
    nozzle_diameter: nozzle
  };
  if (hoursInput && hoursInput.value !== '' && hoursInput.value !== hoursInput.defaultValue) {
    patchData.total_print_hours = Number(hoursInput.value);
  }

  return mutation('printer-'+id, async () => {
    try {
      const saved = await apiJson('/api/v1/printers/'+id, jsonRequest('PATCH', patchData));
      Object.assign(p, saved);
      closeModalWithAnimation('modal-edit-printer');
      showToast('Изменения сохранены', 'Данные обновлены на сервере.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Изменения не сохранены', error.message, 'error'); }
  });
}

/**
 * Opens Edit Maintenance Interval Modal (Hours, Days, Last Performed)
 */
export function openEditMaintenanceModal(taskId, appState) {
  const state = appState || window.__APP_STATE__;
  const m = (state?.maintenance || []).find(item => String(item.id) === String(taskId));
  if (!m) return;

  const printer = (state?.printers || []).find(p => p.id === m.printer_id);
  const taskTitle = TaskTypeNames[m.task_type] || m.task_type;

  const idInput = document.getElementById('edit-maint-id');
  const titleDisplay = document.getElementById('edit-maint-title-display');
  const hoursInput = document.getElementById('edit-maint-interval-hours');
  const daysInput = document.getElementById('edit-maint-interval-days');
  const lastHoursInput = document.getElementById('edit-maint-last-hours');

  if (idInput) idInput.value = m.id;
  if (titleDisplay) titleDisplay.textContent = `${taskTitle} — ${printer?.name || 'Принтер'}`;
  if (hoursInput) hoursInput.value = m.interval_hours ?? '';
  if (daysInput) daysInput.value = m.interval_days ?? '';
  if (lastHoursInput) lastHoursInput.value = m.last_performed_hours != null ? m.last_performed_hours : 0.0;

  openModalWithAnimation('modal-edit-maint');
}

/**
 * Saves edited maintenance intervals via PATCH /api/v1/maintenance/{task_id}
 */
export async function handleSaveEditMaintenance(e, appState, onUpdate) {
  if (e && e.preventDefault) e.preventDefault();

  const id = document.getElementById('edit-maint-id')?.value;
  const m = (appState?.maintenance || window.__APP_STATE__?.maintenance || []).find(item => String(item.id) === String(id));
  if (!m) return;

  const intervalHours = document.getElementById('edit-maint-interval-hours').value === '' ? null : Number(document.getElementById('edit-maint-interval-hours').value);
  const intervalDays = document.getElementById('edit-maint-interval-days').value === '' ? null : Number(document.getElementById('edit-maint-interval-days').value);
  const lastHours = parseFloat(document.getElementById('edit-maint-last-hours')?.value) || 0.0;

  const patchData = {
    interval_hours: intervalHours,
    interval_days: intervalDays,
    last_performed_hours: lastHours
  };

  return mutation('task-'+id, async () => {
    try {
      const saved = await apiJson('/api/v1/maintenance/'+id, jsonRequest('PATCH', patchData));
      Object.assign(m, saved);
      closeModalWithAnimation('modal-edit-maint');
      showToast('Изменения сохранены', 'Данные обновлены на сервере.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Изменения не сохранены', error.message, 'error'); }
  });
}

/**
 * Opens modal for explicit linking of a warehouse spool to an AMS slot
 */
export function openAmsAssignModal(printerId, trayId, slotLabel, currentSpoolId) {
  const pIdInput = document.getElementById('ams-assign-printer-id');
  const tIdInput = document.getElementById('ams-assign-tray-id');
  const titleEl = document.getElementById('ams-assign-slot-title');
  const select = document.getElementById('ams-assign-spool-select');

  if (pIdInput) pIdInput.value = printerId;
  if (tIdInput) tIdInput.value = trayId;
  if (titleEl) titleEl.textContent = `Слот AMS ${slotLabel}`;

  if (select) {
    select.innerHTML = '<option value="">— Не привязывать (отвязать катушку) —</option>';
    const spools = window.__APP_STATE__ ? (window.__APP_STATE__.spools || []) : [];
    spools.forEach(s => {
      const opt = document.createElement('option');
      opt.value = s.id;
      opt.textContent = `#${s.id} ${s.brand} ${s.material} (${s.color_name || s.color_hex}) — ${s.weight_remaining}г`;
      if (currentSpoolId && String(s.id) === String(currentSpoolId)) {
        opt.selected = true;
      }
      select.appendChild(opt);
    });
  }

  openModalWithAnimation('modal-ams-assign');
}

/**
 * Submits explicit spool assignment for an AMS slot
 */
export async function confirmAmsSpoolAssignment(e, appState, onUpdate) {
  if (e && e.preventDefault) e.preventDefault();
  const printerId = document.getElementById('ams-assign-printer-id')?.value;
  const trayId = document.getElementById('ams-assign-tray-id')?.value;
  const rawSpoolId = document.getElementById('ams-assign-spool-select')?.value;
  const spoolId = rawSpoolId ? Number(rawSpoolId) : null;

  if (!printerId) return;

  try {
    const res = await apiJson(`/api/v1/printers/${printerId}/bambu/ams/assign-spool`, jsonRequest('POST', {
      tray_id: trayId,
      spool_id: spoolId
    }));
    closeModalWithAnimation('modal-ams-assign');
    showToast(
      spoolId ? 'Катушка привязана' : 'Слот отвязан',
      spoolId ? `Катушка #${spoolId} закреплена за слотом ${res.slot_label}` : `Слот ${res.slot_label} свободен`,
      'success'
    );
    if (onUpdate) await onUpdate();
  } catch (err) {
    showToast('Ошибка привязки', err.message, 'error');
  }
}

export async function syncBambuAmsPending(appState, onUpdate) {
  const bambuPrinters = (appState.printers || []).filter(p =>
    ['bambu_local', 'bambu', 'bambu_cloud'].includes(String(p.connection_type || '').toLowerCase())
  );
  if (!bambuPrinters.length) {
    appState.amsSyncByPrinter = {};
    renderAmsPendingPanel(appState);
    return;
  }

  const results = await Promise.all(bambuPrinters.map(async printer => {
    let data = appState.amsSyncByPrinter?.[String(printer.id)] || { pending: [], available_physical_spools: [] };
    let runs = appState.amsPrintRunsByPrinter?.[String(printer.id)] || [];
    try {
      data = await apiJson(`/api/v1/printers/${printer.id}/bambu/ams/sync`);
    } catch (error) {
      console.warn(`AMS sync unavailable for printer ${printer.id}:`, error.message);
    }
    try {
      const runData = await apiJson(`/api/v1/printers/${printer.id}/bambu/ams/print-runs`);
      runs = Array.isArray(runData.runs) ? runData.runs : [];
    } catch (error) {
      console.warn(`AMS print-run review unavailable for printer ${printer.id}:`, error.message);
    }
    return [String(printer.id), data, runs];
  }));
  appState.amsSyncByPrinter = Object.fromEntries(results.map(([id, data]) => [id, data]));
  appState.amsPrintRunsByPrinter = Object.fromEntries(results.map(([id, , runs]) => [id, runs]));
  renderAmsPendingPanel(appState);
  if (onUpdate) onUpdate();
}

export function addAmsPrintRunAllocation(button, appState) {
  const card = button?.closest('[data-ams-run]');
  const select = card?.querySelector('.ams-run-spool');
  const selectedId = select?.value;
  if (!selectedId) return;
  const state = appState || window.__APP_STATE__;
  const printerId = card.closest('[data-printer-id]')?.dataset.printerId;
  const spool = state.amsSyncByPrinter?.[String(printerId)]?.available_physical_spools?.find(item => String(item.id) === String(selectedId));
  if (!spool) return;
  const list = card.querySelector('.ams-run-allocation-list');
  const row = document.createElement('div');
  row.className = 'mt-1 ams-run-allocation-row';
  const spoolLabel = document.createElement('label');
  spoolLabel.className = 'block text-[10px] text-[var(--text-muted)]';
  spoolLabel.textContent = 'Катушка расхода';
  const rowSelect = select.cloneNode(true);
  rowSelect.className = 'ams-run-row-spool mt-0.5 w-full min-w-0 rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]';
  rowSelect.setAttribute('aria-label', 'Физическая катушка для расхода');
  rowSelect.value = selectedId;
  spoolLabel.append(rowSelect);
  const gramsLabel = document.createElement('label');
  gramsLabel.className = 'block text-[10px] text-[var(--text-muted)]';
  gramsLabel.textContent = 'Фактический расход, г';
  const input = document.createElement('input');
  input.className = 'ams-run-grams mt-0.5 w-full min-w-0 rounded border border-[var(--border-color)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-main)]';
  input.type = 'number'; input.min = '0'; input.step = '0.1'; input.inputMode = 'decimal';
  input.setAttribute('aria-label', 'Фактический расход катушки, граммы');
  gramsLabel.append(input); row.append(spoolLabel, gramsLabel);
  if (!list.querySelectorAll('.ams-run-grams').length) list.innerHTML = '';
  list.append(row); select.value = ''; input.focus();
}

export async function confirmAmsPrintRun(button, appState, onUpdate) {
  const card = button?.closest('[data-ams-run]');
  const state = appState || window.__APP_STATE__;
  const printerId = card?.closest('[data-printer-id]')?.dataset.printerId;
  const errorElement = card?.querySelector('.ams-run-error');
  if (!card || !printerId) return;
  const action = button.dataset.action;
  const status = card.querySelector('.ams-run-status')?.value || 'completed';
  const allocations = action === 'no_usage' ? [] : buildAmsPrintRunConfirmationAllocations([...card.querySelectorAll('.ams-run-allocation-row')]);
  if (action === 'confirm' && (!allocations.length || allocations.some(item => !Number.isInteger(item.spool_id) || !Number.isInteger(item.physical_spool_id) || !Number.isFinite(item.grams_used) || item.grams_used <= 0 || ((item.unit_id == null) !== (item.tray_id == null))))) {
    if (errorElement) errorElement.textContent = 'Укажите физическую катушку и фактический расход больше 0 г. Для нулевого расхода выберите «Без расхода».';
    return;
  }
  if (errorElement) errorElement.textContent = '';
  const confirmButtons = [...card.querySelectorAll('.ams-run-confirm')];
  try {
    const payload = await apiJson(`/api/v1/printers/${printerId}/bambu/ams/print-runs/${encodeURIComponent(card.dataset.amsRun)}/confirm`, jsonRequest('POST', { action, allocations, status }));
    const runs = state.amsPrintRunsByPrinter?.[String(printerId)] || [];
    state.amsPrintRunsByPrinter[String(printerId)] = runs.filter(run => String(run.run_key) !== card.dataset.amsRun);
    card.remove?.();
    showToast('Расход AMS подтверждён', action === 'no_usage' ? 'Зафиксировано отсутствие расхода.' : 'Фактический расход записан.', 'success');
    if (onUpdate) await onUpdate();
    else await syncBambuAmsPending(state);
    return payload;
  } catch (error) {
    if (errorElement) errorElement.textContent = `Не удалось подтвердить расход: ${error.message}`;
    showToast('Не удалось подтвердить расход AMS', error.message, 'error');
    confirmButtons.forEach(control => control.focus?.());
  }
}

function renderAmsRunSpoolOptions(physicalSpools, run, selectedPhysicalId = '') {
  return physicalSpools.map(spool => {
    const identity = getAmsRunHistoricalBinding(run, spool.id);
    const selected = String(spool.id) === String(selectedPhysicalId) ? 'selected' : '';
    const label = `${spool.brand || ''} ${spool.material || ''} · ${spool.color_name || spool.color_hex || ''} · ${Math.round(spool.remaining_weight || 0)} г`;
    return `<option value="${escapeHtml(spool.id)}" data-spool-id="${escapeHtml(identity?.spool_id ?? spool.spool_id ?? '')}" data-unit-id="${escapeHtml(identity?.unit_id ?? '')}" data-tray-id="${escapeHtml(identity?.tray_id ?? '')}" ${selected}>${escapeHtml(label)}</option>`;
  }).join('');
}

export function getAmsRunHistoricalBinding(run, physicalSpoolId) {
  const snapshots = run?.snapshots || {};
  const entries = [
    ...(Array.isArray(snapshots.start) ? snapshots.start : []),
    ...(Array.isArray(snapshots.finish) ? snapshots.finish : []),
    ...(Array.isArray(run?.allocations) ? run.allocations : [])
  ];
  const matches = entries.filter(entry => entry &&
    String(entry.physical_spool_id) === String(physicalSpoolId) &&
    ['spool_id', 'physical_spool_id', 'unit_id', 'tray_id'].every(field => entry[field] != null && Number.isInteger(Number(entry[field]))));
  const unique = new Map(matches.map(entry => [[entry.spool_id, entry.physical_spool_id, entry.unit_id, entry.tray_id].join(':'), entry]));
  return unique.size === 1 ? [...unique.values()][0] : null;
}

export function buildAmsPrintRunConfirmationAllocations(rows) {
  return rows.map(row => {
    const input = row.querySelector('.ams-run-grams');
    const spoolSelect = row.querySelector('.ams-run-row-spool');
    const selected = spoolSelect?.selectedOptions?.[0];
    const identity = selected?.dataset || {};
    const unitId = identity.unitId;
    const trayId = identity.trayId;
    return {
      spool_id: Number(identity.spoolId),
      physical_spool_id: Number(spoolSelect?.value),
      ...(unitId !== '' && trayId !== '' ? { unit_id: Number(unitId), tray_id: Number(trayId) } : {}),
      grams_used: input?.value === '' ? NaN : Number(input?.value)
    };
  });
}

function getAmsPending(appState, printerId, pendingId) {
  return (appState.amsSyncByPrinter?.[String(printerId)]?.pending || [])
    .find(item => String(item.id) === String(pendingId));
}

export function openAmsPendingNewModal(printerId, pendingId, appState) {
  const state = appState || window.__APP_STATE__;
  const item = getAmsPending(state, printerId, pendingId);
  if (!item) return;
  document.getElementById('ams-new-printer-id').value = printerId;
  document.getElementById('ams-new-pending-id').value = pendingId;
  document.getElementById('ams-new-slot-title').textContent = `Слот AMS ${item.slot_label}`;
  document.getElementById('ams-new-brand').value = item.sub_brand || '';
  document.getElementById('ams-new-material').value = item.material || '';
  document.getElementById('ams-new-color-name').value = item.color_hex || '';
  document.getElementById('ams-new-color-hex').value = safeColor(item.color_hex);
  const netto = Number(item.weight_netto) > 0 ? Number(item.weight_netto) : 1000;
  const isRfid = Boolean(item.tag_uid || item.rfid_issue);
  const measured = item.source_unit !== 'percent' && Number.isFinite(Number(item.remain)) && item.remain !== null
    ? Number(item.remain)
    : !isRfid && Number.isFinite(Number(item.remain_percent)) && item.remain_percent !== null
      ? netto * Number(item.remain_percent) / 100
      : isRfid ? netto : '';
  document.getElementById('ams-new-weight-netto').value = netto;
  document.getElementById('ams-new-weight-remaining').value = measured === '' ? '' : Math.round(measured * 100) / 100;
  const remainingLabel = document.getElementById('ams-new-weight-remaining-label');
  const weightNote = document.getElementById('ams-new-weight-note');
  if (remainingLabel) remainingLabel.textContent = isRfid ? 'Стартовый учётный остаток, г' : 'Текущий остаток, г';
  if (weightNote) {
    const percent = Number.isFinite(Number(item.remain_percent)) && item.remain_percent !== null
      ? ` AMS сообщает ${Math.round(Number(item.remain_percent))}%, но это не измерение массы.`
      : '';
    weightNote.textContent = isRfid
      ? `Для RFID-катушки без достоверного остатка используется учётный старт ${netto} г.${percent} Если знаете фактический остаток, укажите его вручную.`
      : '';
    weightNote.classList.toggle('hidden', !isRfid);
  }
  openModalWithAnimation('modal-ams-pending-new');
}

export function openAmsPendingExistingModal(printerId, pendingId, appState) {
  const state = appState || window.__APP_STATE__;
  const item = getAmsPending(state, printerId, pendingId);
  if (!item) return;
  document.getElementById('ams-existing-printer-id').value = printerId;
  document.getElementById('ams-existing-pending-id').value = pendingId;
  document.getElementById('ams-existing-slot-title').textContent = `Слот AMS ${item.slot_label} · ${item.material || 'Материал'}`;
  const select = document.getElementById('ams-existing-spool-select');
  const physicalSpools = state.amsSyncByPrinter?.[String(printerId)]?.available_physical_spools || [];
  const physicalCatalogIds = new Set(physicalSpools.map(spool => String(spool.spool_id)));
  const legacySpools = (state.spools || []).filter(spool => !spool.is_archived && !physicalCatalogIds.has(String(spool.id)));
  const physicalOptions = physicalSpools.map(spool => `<option value="physical:${escapeHtml(spool.id)}">${escapeHtml(spool.brand)} ${escapeHtml(spool.material)} · ${escapeHtml(spool.color_name || spool.color_hex)} — ${Math.round(spool.remaining_weight || 0)} / ${Math.round(spool.initial_weight || 0)} г${spool.rfid_uid ? ` · RFID ${escapeHtml(spool.rfid_uid)}` : ''} · физический экземпляр #${escapeHtml(spool.id)}</option>`).join('');
  const legacyOptions = legacySpools.map(spool => `<option value="catalog:${escapeHtml(spool.id)}">${escapeHtml(spool.brand)} ${escapeHtml(spool.material)} · ${escapeHtml(spool.color_name || spool.color_hex)} — ${Math.round(spool.weight_remaining ?? spool.weight_netto ?? 0)} г · каталожная запись без физического экземпляра #${escapeHtml(spool.id)}</option>`).join('');
  select.innerHTML = '<option value="">Выберите точную запись катушки</option>' +
    (physicalOptions || legacyOptions ? `${physicalOptions}${legacyOptions}` : '<option value="" disabled>Нет доступных катушек</option>');
  openModalWithAnimation('modal-ams-pending-existing');
}

async function resolveAmsPending(appState, printerId, pendingId, payload, onUpdate) {
  return mutation(`ams-pending-${printerId}-${pendingId}`, async () => {
    try {
      await apiJson(`/api/v1/printers/${printerId}/bambu/ams/pending/${pendingId}`, jsonRequest('POST', payload));
      const sync = appState.amsSyncByPrinter?.[String(printerId)];
      if (sync) sync.pending = (sync.pending || []).filter(item => String(item.id) !== String(pendingId));
      closeModalWithAnimation('modal-ams-pending-new');
      closeModalWithAnimation('modal-ams-pending-existing');
      renderAmsPendingPanel(appState);
      showToast(payload.action === 'later' ? 'Действие отложено' : 'Катушка AMS зарегистрирована', 'Данные физического учёта обновлены.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) {
      showToast('Не удалось обработать катушку AMS', error.message, 'error');
    }
  });
}

export function deferAmsPending(printerId, pendingId, appState, onUpdate) {
  return resolveAmsPending(appState || window.__APP_STATE__, printerId, pendingId, { action: 'later' }, onUpdate);
}

export function submitAmsPendingNew(e, appState, onUpdate) {
  e?.preventDefault();
  const printerId = document.getElementById('ams-new-printer-id').value;
  const pendingId = document.getElementById('ams-new-pending-id').value;
  return resolveAmsPending(appState, printerId, pendingId, {
    action: 'new',
    gross_weight: Number(document.getElementById('ams-new-weight-remaining').value),
    attributes: {
      brand: document.getElementById('ams-new-brand').value.trim(),
      material: document.getElementById('ams-new-material').value.trim(),
      color_name: document.getElementById('ams-new-color-name').value.trim(),
      color_hex: document.getElementById('ams-new-color-hex').value,
      weight_netto: Number(document.getElementById('ams-new-weight-netto').value)
    }
  }, onUpdate);
}

export function submitAmsPendingExisting(e, appState, onUpdate) {
  e?.preventDefault();
  const printerId = document.getElementById('ams-existing-printer-id').value;
  const pendingId = document.getElementById('ams-existing-pending-id').value;
  const selected = document.getElementById('ams-existing-spool-select').value;
  if (!selected) {
    showToast('Выберите катушку', 'Выберите физический экземпляр или явно помеченную каталожную запись.', 'warning');
    return;
  }
  const payload = selected.startsWith('catalog:')
    ? { action: 'existing', spool_id: Number(selected.slice('catalog:'.length)) }
    : { action: 'existing', physical_spool_id: Number(selected.slice('physical:'.length)) };
  return resolveAmsPending(appState || window.__APP_STATE__, printerId, pendingId, payload, onUpdate);
}
