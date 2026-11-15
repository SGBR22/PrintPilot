import { apiJson, jsonRequest, escapeHtml, safeColor, mutation, currencySymbol } from './api.js';
/**
 * PrintPilot Spool Vault Module v0.4.0
 * Embedded Spool Analytics (Donut Chart & Stock Valuation),
 * 3-Step Spool Creation Wizard with Vendor/Material Presets & Color Chips,
 * SVG Spool Ring with spring turn, and reactive Preflight Check.
 */

import { showToast, openModalWithAnimation, closeModalWithAnimation, animateDelta } from './kokonut_ui.js';

export const MaterialStyles = {
  'PLA': { badge: 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 border-emerald-500/30', bar: 'fill-ok' },
  'PETG': { badge: 'bg-sky-500/10 text-sky-600 dark:text-sky-400 border-sky-500/30', bar: 'fill-ok' },
  'ABS': { badge: 'bg-amber-500/10 text-amber-600 dark:text-amber-400 border-amber-500/30', bar: 'fill-warn' },
  'ASA': { badge: 'bg-orange-500/10 text-orange-600 dark:text-orange-400 border-orange-500/30', bar: 'fill-warn' },
  'TPU': { badge: 'bg-violet-500/10 text-violet-600 dark:text-violet-400 border-violet-500/30', bar: 'fill-ok' },
  'PA-CF': { badge: 'bg-rose-500/10 text-rose-600 dark:text-rose-400 border-rose-500/30', bar: 'fill-warn' },
  'PC': { badge: 'bg-blue-500/10 text-blue-600 dark:text-blue-400 border-blue-500/30', bar: 'fill-warn' },
  'OTHER': { badge: 'bg-zinc-500/10 text-zinc-600 dark:text-zinc-400 border-zinc-400/20', bar: 'fill-ok' }
};

export const VendorPresets = {
  'bambu': {
    brand: 'Bambu Lab',
    materials: {
      'PLA': { nozzle_min: 210, nozzle_max: 230, bed: 55, dry_temp: 50, dry_hours: 6, tare: 250, price: 2300 },
      'PETG': { nozzle_min: 240, nozzle_max: 260, bed: 75, dry_temp: 65, dry_hours: 8, tare: 250, price: 2300 },
      'ABS': { nozzle_min: 250, nozzle_max: 270, bed: 100, dry_temp: 70, dry_hours: 8, tare: 250, price: 2400 },
      'TPU': { nozzle_min: 220, nozzle_max: 240, bed: 45, dry_temp: 55, dry_hours: 8, tare: 250, price: 3200 },
      'PA-CF': { nozzle_min: 280, nozzle_max: 300, bed: 100, dry_temp: 80, dry_hours: 12, tare: 250, price: 4500 }
    }
  },
  'esun': {
    brand: 'eSUN',
    materials: {
      'PLA': { nozzle_min: 205, nozzle_max: 225, bed: 60, dry_temp: 50, dry_hours: 4, tare: 140, price: 1850 },
      'PETG': { nozzle_min: 230, nozzle_max: 250, bed: 75, dry_temp: 65, dry_hours: 6, tare: 220, price: 1950 },
      'ABS': { nozzle_min: 240, nozzle_max: 260, bed: 100, dry_temp: 70, dry_hours: 6, tare: 220, price: 2100 },
      'TPU': { nozzle_min: 215, nozzle_max: 235, bed: 50, dry_temp: 55, dry_hours: 8, tare: 220, price: 2900 },
      'PA-CF': { nozzle_min: 260, nozzle_max: 290, bed: 90, dry_temp: 80, dry_hours: 10, tare: 220, price: 4200 }
    }
  },
  'fdplast': {
    brand: 'FDplast',
    materials: {
      'PLA': { nozzle_min: 190, nozzle_max: 215, bed: 55, dry_temp: 45, dry_hours: 4, tare: 220, price: 1200 },
      'PETG': { nozzle_min: 225, nozzle_max: 245, bed: 70, dry_temp: 60, dry_hours: 5, tare: 220, price: 1250 },
      'ABS': { nozzle_min: 230, nozzle_max: 250, bed: 95, dry_temp: 65, dry_hours: 5, tare: 220, price: 1250 },
      'TPU': { nozzle_min: 210, nozzle_max: 230, bed: 50, dry_temp: 50, dry_hours: 6, tare: 220, price: 2100 }
    }
  },
  'filamentarno': {
    brand: 'Filamentarno',
    materials: {
      'PLA': { nozzle_min: 200, nozzle_max: 220, bed: 60, dry_temp: 50, dry_hours: 4, tare: 220, price: 1900 },
      'PETG': { nozzle_min: 230, nozzle_max: 250, bed: 75, dry_temp: 65, dry_hours: 6, tare: 220, price: 1900 },
      'ABS': { nozzle_min: 240, nozzle_max: 260, bed: 100, dry_temp: 70, dry_hours: 6, tare: 220, price: 2200 },
      'PA-CF': { nozzle_min: 265, nozzle_max: 290, bed: 105, dry_temp: 85, dry_hours: 10, tare: 220, price: 4600 }
    }
  },
  'polymaker': {
    brand: 'Polymaker',
    materials: {
      'PLA': { nozzle_min: 200, nozzle_max: 225, bed: 50, dry_temp: 50, dry_hours: 6, tare: 140, price: 2400 },
      'PETG': { nozzle_min: 230, nozzle_max: 250, bed: 80, dry_temp: 65, dry_hours: 6, tare: 140, price: 2400 },
      'ABS': { nozzle_min: 245, nozzle_max: 265, bed: 100, dry_temp: 70, dry_hours: 6, tare: 140, price: 2600 },
      'PC': { nozzle_min: 260, nozzle_max: 280, bed: 105, dry_temp: 80, dry_hours: 8, tare: 140, price: 3400 }
    }
  }
};

export const ColorPalettePresets = [
  { name: 'Black (Черный)', hex: '#18181b' },
  { name: 'White (Белый)', hex: '#f8fafc' },
  { name: 'Cold Gray (Серый)', hex: '#64748b' },
  { name: 'Fire Red (Красный)', hex: '#ef4444' },
  { name: 'Sky Blue (Синий)', hex: '#0284c7' },
  { name: 'Emerald Green (Зеленый)', hex: '#10b981' },
  { name: 'Amber Yellow (Желтый)', hex: '#f59e0b' },
  { name: 'Orange (Оранжевый)', hex: '#f97316' },
  { name: 'Purple (Фиолетовый)', hex: '#8b5cf6' },
  { name: 'Teal Cyan (Бирюзовый)', hex: '#06b6d4' }
];

let spoolWizardStep = 1;
let spoolDonutChartInstance = null;

export function isColorDark(hex) {
  if (!hex) return false;
  const c = hex.replace('#', '');
  if (c.length < 6) return false;
  const r = parseInt(c.substr(0, 2), 16) / 255;
  const g = parseInt(c.substr(2, 2), 16) / 255;
  const b = parseInt(c.substr(4, 2), 16) / 255;
  const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return lum < 0.28;
}

/**
 * Renders the SVG Spool Ring markup:
 */
export function renderSpoolRingSVG(spool, percent) {
  const radius = 17;
  const circumference = 2 * Math.PI * radius; // ~106.81
  const offset = circumference * (1 - Math.max(0, Math.min(100, percent)) / 100);
  const color = safeColor(spool.color_hex) || '#10b981';
  const isDark = isColorDark(color);

  const darkGlowStyle = isDark
    ? 'style="filter: drop-shadow(0 0 3px rgba(255, 255, 255, 0.4));"'
    : '';
  const darkOutlineCircle = isDark
    ? `<circle cx="22" cy="22" r="${radius + 1.8}" fill="none" stroke="rgba(255, 255, 255, 0.55)" stroke-width="0.75" stroke-dasharray="2 2" />`
    : '';

  return `
    <svg viewBox="0 0 44 44" class="spool-ring-svg w-10 h-10 shrink-0" ${darkGlowStyle} aria-label="Катушка ${escapeHtml(spool.brand)} ${percent}%">
      ${darkOutlineCircle}
      <circle cx="22" cy="22" r="${radius}" fill="none" stroke="var(--border-color)" stroke-width="3.5" />
      <circle cx="22" cy="22" r="${radius}" fill="none"
              stroke="${color}" stroke-width="3.5"
              stroke-dasharray="${circumference.toFixed(1)}"
              stroke-dashoffset="${offset.toFixed(1)}"
              stroke-linecap="round"
              transform="rotate(-90 22 22)"
              class="transition-all duration-700 ease-out" />
      <circle cx="22" cy="22" r="9.5" fill="var(--bg-card)" stroke="${isDark ? 'rgba(255, 255, 255, 0.35)' : 'var(--border-color)'}" stroke-width="1.5" />
      <circle cx="22" cy="22" r="4.5" fill="var(--bg-base)" stroke="var(--border-subtle)" stroke-width="1" />
      <circle cx="22" cy="22" r="2.5" fill="${color}" ${isDark ? 'stroke="rgba(255, 255, 255, 0.75)" stroke-width="0.5"' : ''} opacity="0.95" />
    </svg>
  `;
}

export function renderSpoolObjectSVG(spool, percent) {
  const color = safeColor(spool.color_hex) || '#94a3b8';
  const id = String(spool.id).replace(/[^a-zA-Z0-9_-]/g, '');
  const label = `${spool.brand || ''} ${spool.material || ''}, остаток ${percent}%`;
  return `
    <svg class="spool-object" viewBox="0 0 240 196" role="img" aria-label="${escapeHtml(label)}">
      <defs>
        <linearGradient id="spool-flange-${id}" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="#ffffff" stop-opacity="0.28" />
          <stop offset="0.48" stop-color="#ffffff" stop-opacity="0.04" />
          <stop offset="1" stop-color="#000000" stop-opacity="0.24" />
        </linearGradient>
        <linearGradient id="spool-filament-${id}" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stop-color="#000000" stop-opacity="0.34" />
          <stop offset="0.22" stop-color="${color}" />
          <stop offset="0.62" stop-color="${color}" />
          <stop offset="1" stop-color="#000000" stop-opacity="0.4" />
        </linearGradient>
        <radialGradient id="spool-core-${id}">
          <stop offset="0" stop-color="var(--bg-base)" />
          <stop offset="0.76" stop-color="var(--bg-base)" />
          <stop offset="1" stop-color="#000000" stop-opacity="0.35" />
        </radialGradient>
      </defs>
      <ellipse class="spool-object-shadow" cx="120" cy="177" rx="83" ry="10" fill="#000" opacity="0.18" />
      <g class="spool-object-body">
        <path d="M47 45 Q47 25 120 25 Q193 25 193 45 L193 146 Q193 167 120 167 Q47 167 47 146Z" fill="${color}" opacity="0.24" />
        <path d="M61 51 H179 V141 H61Z" fill="url(#spool-filament-${id})" />
        <g class="spool-object-windings" fill="none" stroke="#fff" stroke-opacity="0.16" stroke-width="1">
          <path d="M62 60 H178 M62 68 H178 M62 76 H178 M62 84 H178 M62 92 H178 M62 100 H178 M62 108 H178 M62 116 H178 M62 124 H178 M62 132 H178" />
        </g>
        <ellipse cx="120" cy="145" rx="84" ry="38" fill="${color}" />
        <ellipse cx="120" cy="145" rx="84" ry="38" fill="url(#spool-flange-${id})" stroke="${color}" stroke-width="2" />
        <ellipse cx="120" cy="145" rx="48" ry="22" fill="none" stroke="#fff" stroke-opacity="0.14" />
        <ellipse cx="120" cy="145" rx="25" ry="12" fill="url(#spool-core-${id})" stroke="#fff" stroke-opacity="0.2" />
        <ellipse cx="120" cy="46" rx="84" ry="39" fill="${color}" />
        <ellipse cx="120" cy="46" rx="84" ry="39" fill="url(#spool-flange-${id})" stroke="${color}" stroke-width="2" />
        <ellipse cx="120" cy="46" rx="66" ry="30" fill="none" stroke="#fff" stroke-opacity="0.13" />
        <ellipse cx="120" cy="46" rx="48" ry="22" fill="none" stroke="#fff" stroke-opacity="0.16" />
        <ellipse cx="120" cy="46" rx="25" ry="12" fill="url(#spool-core-${id})" stroke="#fff" stroke-opacity="0.24" />
        <path d="M54 34 Q82 10 132 10" fill="none" stroke="#fff" stroke-opacity="0.28" stroke-width="2" stroke-linecap="round" />
      </g>
    </svg>
  `;
}

/**
 * Renders Embedded Spool Analytics Donut Chart & Valuation
 */
export function renderSpoolAnalytics(appState) {
  const spools = (appState.spools || []).filter(spool => !spool.is_archived);
  const totalCount = spools.length;
  const totalWeightGrams = spools.reduce((acc, s) => acc + (parseFloat(s.weight_remaining) || 0), 0);
  const totalWeightKg = (totalWeightGrams / 1000).toFixed(2);
  
  // Valuation calculation
  const totalValuation = spools.reduce((acc, s) => {
    const costKg = Number(s.cost_per_kg ?? 0);
    const remainingKg = (parseFloat(s.weight_remaining) || 0) / 1000;
    return acc + (costKg * remainingKg);
  }, 0);

  const lowStockCount = spools.filter(s => (parseFloat(s.weight_remaining) || 0) < 150).length;

  // Numerical updates with animateDelta
  animateDelta('vault-stat-total-spools', totalCount);
  animateDelta('vault-stat-total-weight', totalWeightKg, ' кг', 2);
  animateDelta('vault-stat-total-value', totalValuation, ' '+currencySymbol(), 0);
  animateDelta('vault-stat-low-stock', lowStockCount);

  const lowStockBadge = document.getElementById('vault-low-stock-alert-pill');
  if (lowStockBadge) {
    if (lowStockCount > 0) {
      lowStockBadge.textContent = `${lowStockCount} катушек <150г!`;
      lowStockBadge.classList.remove('hidden');
    } else {
      lowStockBadge.classList.add('hidden');
    }
  }

  // Render or update Material Distribution Donut Chart
  renderMaterialDonutChart(spools);
}

function renderMaterialDonutChart(spools) {
  const canvas = document.getElementById('chart-spool-materials');
  if (!canvas) return;

  const materialCounts = {};
  spools.forEach(s => {
    const mat = (s.material || 'OTHER').toUpperCase();
    materialCounts[mat] = (materialCounts[mat] || 0) + (parseFloat(s.weight_remaining) || 0);
  });

  const labels = Object.keys(materialCounts);
  const data = labels.map(l => Math.round(materialCounts[l]));

  const colorMap = {
    'PLA': '#10b981',
    'PETG': '#0284c7',
    'ABS': '#f59e0b',
    'ASA': '#ea580c',
    'TPU': '#8b5cf6',
    'PA-CF': '#ef4444',
    'PC': '#3b82f6',
    'OTHER': '#64748b'
  };
  const backgroundColors = labels.map(l => colorMap[l] || '#94a3b8');

  const isDark = document.documentElement.classList.contains('dark');
  const textColor = isDark ? '#94a3b8' : '#64748b';

  if (spoolDonutChartInstance) {
    spoolDonutChartInstance.data.labels = labels;
    spoolDonutChartInstance.data.datasets[0].data = data;
    spoolDonutChartInstance.data.datasets[0].backgroundColor = backgroundColors;
    spoolDonutChartInstance.data.datasets[0].borderColor = isDark ? '#121826' : '#ffffff';
    spoolDonutChartInstance.options.plugins.legend.labels.color = textColor;
    spoolDonutChartInstance.update();
    return;
  }

  if (typeof Chart === 'undefined') return;

  spoolDonutChartInstance = new Chart(canvas, {
    type: 'doughnut',
    data: {
      labels: labels,
      datasets: [{
        data: data,
        backgroundColor: backgroundColors,
        borderWidth: 2,
        borderColor: isDark ? '#121826' : '#ffffff'
      }]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      cutout: '72%',
      plugins: {
        legend: {
          position: 'right',
          labels: {
            color: textColor,
            font: { family: 'Inter', size: 11 },
            boxWidth: 12,
            padding: 8
          }
        },
        tooltip: {
          callbacks: {
            label: function(ctx) {
              const val = ctx.raw || 0;
              return ` ${ctx.label}: ${val} г (${(val/1000).toFixed(2)} кг)`;
            }
          }
        }
      }
    }
  });
}

/**
 * Toggles visibility of embedded spool analytics section
 */
export function toggleSpoolAnalytics() {
  const panel = document.getElementById('spool-analytics-panel');
  const toggleBtnText = document.getElementById('spool-analytics-toggle-text');
  const toggleBtnIcon = document.getElementById('spool-analytics-toggle-icon');
  if (!panel) return;

  const isHidden = panel.classList.contains('hidden');
  if (isHidden) {
    panel.classList.remove('hidden');
    if (toggleBtnText) toggleBtnText.textContent = 'Свернуть аналитику';
    if (toggleBtnIcon) toggleBtnIcon.setAttribute('data-lucide', 'chevron-up');
    localStorage.setItem('spool_analytics_expanded', 'true');
    if (window.__APP_STATE__) renderSpoolAnalytics(window.__APP_STATE__);
  } else {
    panel.classList.add('hidden');
    if (toggleBtnText) toggleBtnText.textContent = 'Показать аналитику';
    if (toggleBtnIcon) toggleBtnIcon.setAttribute('data-lucide', 'chevron-down');
    localStorage.setItem('spool_analytics_expanded', 'false');
  }
  if (window.lucide) window.lucide.createIcons();
}

let spoolsViewMode = (typeof localStorage !== 'undefined' ? localStorage.getItem('printpilot_spools_view') : null) || 'grid';

export function setSpoolsViewMode(mode) {
  spoolsViewMode = mode;
  if (typeof localStorage !== 'undefined') {
    localStorage.setItem('printpilot_spools_view', mode);
  }
  const gridBtn = typeof document !== 'undefined' ? document.getElementById('view-toggle-grid') : null;
  const tableBtn = typeof document !== 'undefined' ? document.getElementById('view-toggle-table') : null;
  if (gridBtn) gridBtn.classList.toggle('active', mode === 'grid');
  if (tableBtn) tableBtn.classList.toggle('active', mode === 'table');
  if (typeof window !== 'undefined' && window.__APP_STATE__) renderSpoolGrid(window.__APP_STATE__);
}
if (typeof window !== 'undefined') {
  window.setSpoolsViewMode = setSpoolsViewMode;
}

/**
 * Renders the Spool Vault in Grid or Table view mode with filtering.
 */
export function renderSpoolGrid(appState) {
  const gridContainer = document.getElementById('spools-grid');
  const tableContainer = document.getElementById('spools-table-container');
  const tableBody = document.getElementById('spools-table-body');
  const emptyState = document.getElementById('spools-empty-state');
  const sortSelect = document.getElementById('spool-sort-select');
  const sortType = sortSelect ? sortSelect.value : 'weight_asc';
  const statusFilterEl = document.getElementById('spool-status-filter');
  const statusFilter = statusFilterEl ? statusFilterEl.value : 'ALL';

  if (!gridContainer) return;

  const gridBtn = document.getElementById('view-toggle-grid');
  const tableBtn = document.getElementById('view-toggle-table');
  if (gridBtn) gridBtn.classList.toggle('active', spoolsViewMode === 'grid');
  if (tableBtn) tableBtn.classList.toggle('active', spoolsViewMode === 'table');

  renderSpoolAnalytics(appState);

  let list = (appState.spools || []).filter(spool =>
    Boolean(spool.is_archived) === Boolean(appState.showArchivedSpools)
  );

  // Filter by Material
  if (appState.materialFilter && appState.materialFilter !== 'ALL') {
    list = list.filter(s => (s.material || '').toUpperCase().includes(appState.materialFilter));
  }

  // Filter by Stock Status
  if (statusFilter === 'IN_STOCK') {
    list = list.filter(s => (s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000)) > 0);
  } else if (statusFilter === 'LOW_STOCK') {
    list = list.filter(s => {
      const rem = s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000);
      return rem > 0 && rem < 150;
    });
  } else if (statusFilter === 'EMPTY') {
    list = list.filter(s => (s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000)) <= 0);
  }

  // Filter by Search Query
  if (appState.searchQuery) {
    const q = appState.searchQuery.toLowerCase();
    list = list.filter(s => 
      (s.brand || '').toLowerCase().includes(q) ||
      (s.color_name || '').toLowerCase().includes(q) ||
      (s.material || '').toLowerCase().includes(q)
    );
  }

  // Sorting
  list.sort((a, b) => {
    const wA = a.weight_remaining !== undefined ? a.weight_remaining : (a.weight_netto || 1000);
    const wB = b.weight_remaining !== undefined ? b.weight_remaining : (b.weight_netto || 1000);

    if (sortType === 'weight_asc') return wA - wB;
    if (sortType === 'weight_desc') return wB - wA;
    if (sortType === 'brand') return (a.brand || '').localeCompare(b.brand || '');
    if (sortType === 'material') return (a.material || '').localeCompare(b.material || '');
    return 0;
  });

  if (list.length === 0) {
    gridContainer.innerHTML = '';
    gridContainer.classList.add('hidden');
    if (tableContainer) tableContainer.classList.add('hidden');
    if (emptyState) emptyState.classList.remove('hidden');
    const emptyDescription = emptyState?.querySelector('p');
    const emptyAction = emptyState?.querySelector('button');
    if (emptyDescription) {
      emptyDescription.textContent = appState.showArchivedSpools
        ? 'В архиве пока нет катушек.'
        : 'Попробуйте изменить критерии поиска или добавьте новую катушку.';
    }
    if (emptyAction) emptyAction.classList.toggle('hidden', Boolean(appState.showArchivedSpools));
    return;
  }

  if (emptyState) emptyState.classList.add('hidden');
  const emptyAction = emptyState?.querySelector('button');
  if (emptyAction) emptyAction.classList.remove('hidden');

  const curr = currencySymbol();

  // Render Table View
  if (spoolsViewMode === 'table') {
    gridContainer.classList.add('hidden');
    if (tableContainer) {
      tableContainer.classList.remove('hidden');
      if (tableBody) {
        tableBody.innerHTML = list.map(s => {
          const totalNetto = s.weight_netto || 1000;
          const remaining = s.weight_remaining !== undefined ? s.weight_remaining : totalNetto;
          const tare = s.spool_tare || 200;
          const grossCalc = Math.round(remaining + tare);
          const percent = Math.min(100, Math.max(0, Math.round((remaining / totalNetto) * 100)));
          const matStyle = MaterialStyles[s.material] || MaterialStyles['OTHER'];
          const isLow = remaining < 150 && remaining > 0;
          const isEmpty = remaining <= 0;

          let progressColorClass = 'bg-emerald-500';
          if (percent < 20) progressColorClass = 'bg-rose-500';
          else if (percent < 45) progressColorClass = 'bg-amber-500';

          const priceKg = Math.round(s.price_per_kg || 0);
          const valTotal = Math.round((remaining / 1000) * (s.price_per_kg || 0));

          return `
            <tr data-spool-id="${s.id}" class="hover:bg-[var(--bg-card-hover)] transition-colors">
              <td class="font-medium text-[var(--text-main)]">
                <div class="flex items-center gap-2">
                  <span class="w-3.5 h-3.5 rounded-full shrink-0 border border-[var(--border-subtle)]"
                        style="${isColorDark(s.color_hex) ? `background-color: ${safeColor(s.color_hex) || '#18181b'}; border: 1.5px solid rgba(255, 255, 255, 0.65);` : `background-color: ${safeColor(s.color_hex) || '#94a3b8'};`}"></span>
                  <span class="truncate max-w-[140px]" title="${escapeHtml(s.color_name || '')}">${escapeHtml(s.color_name || '—')}</span>
                </div>
              </td>
              <td class="text-[var(--text-main)] font-medium">${escapeHtml(s.brand)}</td>
              <td>
                <span class="px-2 py-0.5 rounded text-[11px] font-mono font-bold border ${matStyle.badge}">
                  ${escapeHtml(s.material)}
                </span>
              </td>
              <td>
                <div class="flex items-baseline gap-1.5">
                  <span class="font-mono font-bold tabular-nums ${isEmpty ? 'text-rose-500' : isLow ? 'text-amber-500' : 'text-[var(--text-main)]'}">${Math.round(remaining)} г</span>
                  <span class="text-[10px] text-[var(--text-muted)] font-mono">(${percent}%)</span>
                </div>
                <div class="h-1.5 w-24 bg-zinc-200 dark:bg-zinc-800 rounded-full overflow-hidden mt-1">
                  <div class="h-full rounded-full ${progressColorClass}" style="width: ${percent}%"></div>
                </div>
              </td>
              <td class="font-mono text-xs text-[var(--text-muted)] tabular-nums">
                <div>Тара: ${tare}г</div>
                <div class="text-[10px]">Брутто: ~${grossCalc}г</div>
              </td>
              <td class="text-right font-mono tabular-nums text-xs text-[var(--text-muted)]">
                ${priceKg > 0 ? `${priceKg.toLocaleString('ru-RU')} ${curr}` : '—'}
              </td>
              <td class="text-right font-mono tabular-nums text-xs font-semibold text-emerald-600 dark:text-emerald-400">
                ${valTotal > 0 ? `${valTotal.toLocaleString('ru-RU')} ${curr}` : '—'}
              </td>
              <td class="text-center">
                ${s.is_archived ? `
                  <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-zinc-500/10 text-zinc-500">Архив</span>
                ` : isEmpty ? `
                  <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-rose-500/10 text-rose-500 font-bold border border-rose-500/30">Пустая</span>
                ` : isLow ? `
                  <span class="badge-low-stock"><span class="badge-low-stock-dot"></span>&lt;150г</span>
                ` : `
                  <span class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 font-medium border border-emerald-500/30">В норме</span>
                `}
              </td>
              <td class="text-right">
                <div class="flex items-center justify-end gap-1.5">
                  ${s.is_archived ? `
                    <button onclick="window.restoreSpool('${s.id}')" class="secondary-button !min-h-[28px] !py-0.5 !px-2 text-[11px]" title="Вернуть катушку в каталог">
                      Вернуть
                    </button>
                  ` : `
                    <button type="button" onclick="window.openEditSpoolModal(${Number(s.id)})" class="secondary-button">Редактировать</button>
                    <button onclick="window.openWeighModal('${s.id}')" class="secondary-button !min-h-[28px] !py-0.5 !px-2 text-[11px] flex items-center gap-1" title="Уточнить вес нетто">
                      <i data-lucide="scale" class="w-3 h-3 text-emerald-500"></i>
                      <span>Взвесить</span>
                    </button>
                    <button onclick="window.deleteSpool('${s.id}')" class="p-1.5 rounded hover:bg-rose-500/10 text-rose-500 transition-colors" title="Переместить в архив">
                      <i data-lucide="archive" class="w-3.5 h-3.5"></i>
                    </button>
                  `}
                </div>
              </td>
            </tr>
          `;
        }).join('');
      }
    }
  } else {
    // Render Card Grid View
    if (tableContainer) tableContainer.classList.add('hidden');
    gridContainer.classList.remove('hidden');

    gridContainer.innerHTML = list.map(s => {
      const totalNetto = s.weight_netto || 1000;
      const remaining = s.weight_remaining !== undefined ? s.weight_remaining : totalNetto;
      const tare = s.spool_tare || 200;
      const grossCalc = Math.round(remaining + tare);
      const percent = Math.min(100, Math.max(0, Math.round((remaining / totalNetto) * 100)));

      const matStyle = MaterialStyles[s.material] || MaterialStyles['OTHER'];
      const isLow = remaining < 150 && remaining > 0;
      const isEmpty = remaining <= 0;

      let progressColorClass = 'bg-emerald-500';
      if (percent < 20) progressColorClass = 'bg-rose-500';
      else if (percent < 45) progressColorClass = 'bg-amber-500';

      return `
        <article class="spool-card spotlight-card shadow-card-lift ${isEmpty ? 'spool-card-empty' : isLow ? 'spool-card-low' : ''}"
                 data-spool-id="${s.id}"
                 data-material="${escapeHtml(s.material)}"
                 data-remaining="${remaining}">
          <header class="spool-card-header">
            <div class="spool-card-heading min-w-0">
              <span class="spool-card-brand text-[10px] font-mono uppercase tracking-[0.16em] text-[var(--text-muted)] truncate">${escapeHtml(s.brand)}</span>
              <div class="spool-card-title-row flex items-center gap-2 mt-1">
                <h4 class="spool-card-title text-lg font-semibold tracking-tight text-[var(--text-main)] truncate">${escapeHtml(s.color_name || 'Без названия цвета')}</h4>
                <span class="spool-material px-2 py-0.5 rounded text-[11px] font-mono font-bold border ${matStyle.badge}">${escapeHtml(s.material)}</span>
              </div>
            </div>
            <span class="spool-card-status ${s.is_archived ? 'spool-card-status-archived' : isEmpty ? 'spool-card-status-empty' : isLow ? 'spool-card-status-low' : 'spool-card-status-ready'}">
              ${s.is_archived ? 'Архив' : isEmpty ? 'Пустая' : isLow ? 'Мало' : 'В наличии'}
            </span>
          </header>

          <div class="spool-card-main">
            <div class="spool-object-stage" style="--spool-color: ${safeColor(s.color_hex) || '#94a3b8'}">
              ${renderSpoolObjectSVG(s, percent)}
              <span class="spool-object-percent font-mono tabular-nums">${percent}%</span>
            </div>
            <div class="spool-card-inventory">
              <span class="spool-card-label text-[10px] font-mono uppercase tracking-[0.14em] text-[var(--text-muted)]">Остаток нетто</span>
              <div class="spool-card-weight ${isEmpty ? 'text-rose-500' : isLow ? 'text-amber-500' : 'text-[var(--text-main)]'}">
                <strong class="spool-card-weight-value font-mono tabular-nums">${Math.round(remaining)}</strong><span class="spool-card-weight-unit">г</span>
              </div>
              <span class="spool-card-capacity font-mono text-[11px] text-[var(--text-muted)]">из ${totalNetto} г</span>
              <div class="spool-stock-track" role="progressbar" aria-label="Остаток филамента" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${percent}">
                <div class="spool-stock-fill liquid-shimmer ${progressColorClass}" style="width: ${percent}%"></div>
              </div>
            </div>
          </div>

          <div class="spool-card-specs">
            <div class="spool-card-spec">
              <span class="spool-card-spec-label">Цвет</span>
              <span class="spool-card-spec-value spool-color-value"><i class="spool-color-dot" style="background-color: ${safeColor(s.color_hex) || '#94a3b8'}"></i>${escapeHtml(s.color_name || 'Не указан')}</span>
            </div>
            <div class="spool-card-spec">
              <span class="spool-card-spec-label">Режим печати</span>
              <span class="spool-card-spec-value font-mono">${s.nozzle_temp_min}–${s.nozzle_temp_max}° · стол ${s.bed_temp}°</span>
            </div>
            <div class="spool-card-spec">
              <span class="spool-card-spec-label">Масса брутто</span>
              <span class="spool-card-spec-value font-mono">~${grossCalc} г <span class="spool-card-tare">· тара ${tare} г</span></span>
            </div>
          </div>

          <footer class="spool-card-actions">
            ${s.is_archived ? `
              <button onclick="window.restoreSpool('${s.id}')" class="spool-action spool-action-primary btn-spring">
                <i data-lucide="archive-restore" class="w-4 h-4"></i><span>Вернуть на склад</span>
              </button>
            ` : `
              <button type="button" onclick="window.openEditSpoolModal(${Number(s.id)})" class="spool-action btn-spring">Редактировать</button>
              <button onclick="window.openWeighModal('${s.id}')" class="spool-action spool-action-primary btn-spring">
                <i data-lucide="scale" class="w-4 h-4"></i><span>Обновить остаток</span>
              </button>
              <button onclick="window.deleteSpool('${s.id}')" class="spool-action spool-action-archive btn-spring" title="Переместить катушку в архив" aria-label="Переместить катушку в архив">
                <i data-lucide="archive" class="w-4 h-4"></i>
              </button>
            `}
          </footer>
        </article>
      `;
    }).join('');
  }

  if (window.lucide) window.lucide.createIcons();
}

/**
 * Reactive Preflight Check: Dimming non-matching spools
 */
export function updatePreflightHighlight(requiredGrams) {
  const cards = document.querySelectorAll('#spools-grid .spotlight-card');
  if (!cards.length) return;

  const num = parseFloat(requiredGrams) || 0;

  cards.forEach(card => {
    if (num <= 0) {
      card.classList.remove('preflight-dimmed', 'preflight-matched');
      return;
    }
    const remaining = parseFloat(card.dataset.remaining || '0');
    if (remaining >= num) {
      card.classList.remove('preflight-dimmed');
      card.classList.add('preflight-matched');
    } else {
      card.classList.remove('preflight-matched');
      card.classList.add('preflight-dimmed');
    }
  });
}

/**
 * Weighing Modal Handlers
 */
let weighOpenVersion = 0;
let weighSelection = null;

function showWeighTarget(spool, physical, needsSelection = false) {
  const tare = spool.spool_tare ?? 200;
  const remaining = physical?.weight_remaining ?? spool.weight_remaining ?? spool.weight_netto ?? 1000;
  const instance = physical ? ` · экземпляр #${physical.id}` : '';
  document.getElementById('weigh-modal-spool-title').textContent = `${spool.brand} ${spool.material} — ${spool.color_name}${instance}`;
  document.getElementById('weigh-modal-tare').textContent = `${tare} г`;
  document.getElementById('weigh-modal-current').textContent = needsSelection ? '—' : `${Math.round(remaining)} г`;
  document.getElementById('weigh-input-gross').value = needsSelection ? '' : Math.round(remaining + tare);
  calcNetFromGrossLive(spool);
}

export async function openWeighModal(spoolId, appState) {
  const state = appState || window.__APP_STATE__;
  const spool = (state?.spools || []).find(s => s.id == spoolId);
  if (!spool) return;

  const version = ++weighOpenVersion;
  let physical;
  try {
    physical = await apiJson(`/api/v1/spools/physical?spool_id=${spool.id}&include_archived=true`);
  } catch (error) {
    if (version === weighOpenVersion) showToast('Не удалось открыть взвешивание', error.message, 'error');
    return;
  }
  if (version !== weighOpenVersion) return;
  const available = physical.filter(item => !item.ams_binding);
  if (physical.length && !available.length) {
    showToast('Катушки в AMS', 'Освободите нужный слот AMS, затем взвесьте снятую катушку.', 'warning');
    return;
  }

  weighSelection = physical.length ? { spoolId: spool.id, available } : null;
  document.getElementById('weigh-physical-field')?.remove();
  document.getElementById('weigh-spool-id').value = spool.id;
  if (weighSelection) {
    const field = document.createElement('label');
    field.id = 'weigh-physical-field';
    field.className = 'block text-xs font-semibold text-[var(--text-main)]';
    field.textContent = 'Физическая катушка';
    const select = document.createElement('select');
    select.id = 'weigh-physical-select';
    select.required = true;
    select.className = 'w-full mt-1 bg-[var(--bg-surface)] border border-[var(--border-color)] rounded-xl px-3 py-2';
    const choices = [{ id: '', label: 'Выберите экземпляр' }, ...available.map(item => ({
      id: item.id,
      label: `#${item.id} · ${Math.round(item.weight_remaining)} г${item.tag_uid ? ` · RFID …${String(item.tag_uid).slice(-4)}` : ''}`
    }))];
    for (const choice of choices) {
      const option = document.createElement('option');
      option.value = String(choice.id);
      option.textContent = choice.label;
      select.append(option);
    }
    select.value = available.length === 1 ? String(available[0].id) : '';
    select.addEventListener('change', () => {
      const target = available.find(item => String(item.id) === select.value);
      showWeighTarget(spool, target, !target);
    });
    field.append(select);
    document.getElementById('form-weigh-spool').prepend(field);
  }
  showWeighTarget(spool, available.length === 1 ? available[0] : null, available.length > 1);
  openModalWithAnimation('modal-weigh-spool');
}

export function calcNetFromGrossLive(spool) {
  const gross = parseFloat(document.getElementById('weigh-input-gross').value) || 0;
  const tare = spool ? (spool.spool_tare ?? 200) : 200;
  const net = Math.max(0, gross - tare);
  document.getElementById('weigh-calc-net').textContent = `${Math.round(net)} г`;
}

export async function handleSaveWeigh(e, appState, onUpdate) {
  e?.preventDefault();
  const id = document.getElementById('weigh-spool-id').value;
  const spool = appState.spools.find(s => String(s.id) === String(id));
  const grossInput = document.getElementById('weigh-input-gross').value;
  const gross = Number(grossInput);
  const tare = spool?.spool_tare ?? 200;
  const selection = String(weighSelection?.spoolId) === String(id) ? weighSelection : null;
  const selectedId = document.getElementById('weigh-physical-select')?.value;
  const physical = selection?.available.find(item => String(item.id) === selectedId);
  if (selection && !physical) {
    showToast('Выберите катушку', 'Укажите экземпляр, который вы взвесили.', 'warning'); return;
  }
  if (!spool || !String(grossInput).trim() || !Number.isFinite(gross) || gross < tare) {
    showToast('Проверьте вес', 'Масса брутто должна быть не меньше массы тары.', 'error'); return;
  }
  return mutation('weigh-'+id, async () => {
    try {
      const remaining = Math.round((gross-tare)*100)/100;
      const saved = physical
        ? await apiJson(`/api/v1/spools/physical/${physical.id}/weight`, jsonRequest('PATCH', {remaining_grams: remaining}))
        : await apiJson(`/api/v1/spools/${id}`, jsonRequest('PATCH', {weight_remaining: remaining}));
      Object.assign(spool, physical ? saved.catalog : saved);
      closeModalWithAnimation('modal-weigh-spool');
      showToast('Вес сохранён', 'Изменение добавлено в журнал остатков.', 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Вес не сохранён', error.message, 'error'); }
  });
}

/**
 * 3-Step Spool Creation Wizard
 */
let editingSpool = null;
const spoolEditFields = {
  brand: 'brand', material: 'material', color_name: 'color-name', color_hex: 'color-hex',
  weight_netto: 'initial-weight', spool_tare: 'tare-weight', cost_per_kg: 'price',
  nozzle_temp_min: 'temp-nozzle-min', nozzle_temp_max: 'temp-nozzle-max',
  bed_temp: 'temp-bed', dry_temp: 'dry-temp', dry_hours: 'dry-hours'
};

export function openEditSpoolModal(id, appState) {
  const spool = appState.spools.find(item => Number(item.id) === Number(id));
  if (!spool) return;
  openAddSpoolModal();
  editingSpool = spool;
  const material = document.getElementById('spool-input-material');
  if (![...material.options].some(option => option.value === spool.material)) {
    material.add(new Option(spool.material, spool.material));
  }
  for (const [key, field] of Object.entries(spoolEditFields)) {
    document.getElementById(`spool-input-${field}`).value = spool[key] ?? '';
  }
  document.getElementById('spool-input-color-hex-text').value = spool.color_hex;
  document.getElementById('spool-input-current-weight').value = spool.weight_remaining;
  document.getElementById('spool-vendor-preset-select').disabled = true;
  document.getElementById('spool-wizard-submit-btn').textContent = 'Сохранить изменения';
}

export function openAddSpoolModal() {
  editingSpool = null;
  document.getElementById('form-add-spool').reset();
  document.getElementById('spool-vendor-preset-select').disabled = false;
  document.getElementById('spool-wizard-submit-btn').textContent = 'Добавить катушку';
  goToSpoolWizardStep(1);
  renderColorChips();
  applyVendorPreset('bambu', 'PLA');
  openModalWithAnimation('modal-add-spool');
}

export function nextSpoolWizardStep() {
  const currentStepEl = document.getElementById(`spool-wizard-step-${spoolWizardStep}`);
  if (currentStepEl) {
    const inputs = currentStepEl.querySelectorAll('input, select');
    for (const input of inputs) {
      if (input.checkValidity && !input.checkValidity()) {
        if (input.reportValidity) input.reportValidity();
        return;
      }
    }
  }
  if (spoolWizardStep < 3) {
    goToSpoolWizardStep(spoolWizardStep + 1);
  }
}

export function prevSpoolWizardStep() {
  if (spoolWizardStep > 1) {
    goToSpoolWizardStep(spoolWizardStep - 1);
  }
}

export function goToSpoolWizardStep(step) {
  spoolWizardStep = Math.max(1, Math.min(3, parseInt(step, 10) || 1));
  const s1 = document.getElementById('spool-wizard-step-1');
  const s2 = document.getElementById('spool-wizard-step-2');
  const s3 = document.getElementById('spool-wizard-step-3');
  const prevBtn = document.getElementById('spool-wizard-prev-btn');
  const nextBtn = document.getElementById('spool-wizard-next-btn');
  const submitBtn = document.getElementById('spool-wizard-submit-btn');
  const indicator = document.getElementById('spool-wizard-step-indicator');

  if (s1) s1.classList.toggle('hidden', spoolWizardStep !== 1);
  if (s2) s2.classList.toggle('hidden', spoolWizardStep !== 2);
  if (s3) s3.classList.toggle('hidden', spoolWizardStep !== 3);

  if (prevBtn) prevBtn.classList.toggle('hidden', spoolWizardStep === 1);
  if (nextBtn) nextBtn.classList.toggle('hidden', spoolWizardStep === 3);
  if (submitBtn) submitBtn.classList.toggle('hidden', spoolWizardStep !== 3);

  if (indicator) indicator.textContent = `Шаг ${spoolWizardStep} из 3`;

  if (spoolWizardStep === 3) {
    const brand = document.getElementById('spool-input-brand')?.value || '';
    const mat = document.getElementById('spool-input-material')?.value || '';
    const color = document.getElementById('spool-input-color-name')?.value || '';
    const hex = document.getElementById('spool-input-color-hex')?.value || '#10b981';
    const net = document.getElementById('spool-input-current-weight')?.value || '1000';
    const tare = document.getElementById('spool-input-tare-weight')?.value || '220';
    const price = document.getElementById('spool-input-price')?.value || '2000';

    const sumBrand = document.getElementById('spool-sum-brand');
    const sumColor = document.getElementById('spool-sum-color');
    const sumWeight = document.getElementById('spool-sum-weight');
    const sumPrice = document.getElementById('spool-sum-price');

    if (sumBrand) sumBrand.textContent = `${brand} ${mat}`;
    if (sumColor) {
      sumColor.innerHTML = `<span class="w-3 h-3 rounded-full inline-block mr-1.5 border" style="background-color: ${safeColor(hex)}"></span>${escapeHtml(color)}`;
    }
    if (sumWeight) sumWeight.textContent = `${net}г (Тара: ${tare}г)`;
    if (sumPrice) sumPrice.textContent = `${price} ${currencySymbol()}/кг`;
  }
}

export function handleVendorSelect(vendorKey) {
  const matSelect = document.getElementById('spool-input-material');
  const mat = matSelect ? matSelect.value : 'PLA';
  applyVendorPreset(vendorKey, mat);
}

export function handleMaterialSelect(mat) {
  if (editingSpool) return;
  const vendorSelect = document.getElementById('spool-vendor-preset-select');
  const vendorKey = vendorSelect ? vendorSelect.value : 'bambu';
  applyVendorPreset(vendorKey, mat);
}

function applyVendorPreset(vendorKey, mat) {
  const v = VendorPresets[vendorKey];
  const brandInput = document.getElementById('spool-input-brand');
  if (v && brandInput) brandInput.value = v.brand;

  const matData = v && v.materials && v.materials[mat] ? v.materials[mat] : {
    nozzle_min: 200, nozzle_max: 220, bed: 60, dry_temp: 50, dry_hours: 6, tare: 220, price: 2000
  };

  const minNozzle = document.getElementById('spool-input-temp-nozzle-min');
  const maxNozzle = document.getElementById('spool-input-temp-nozzle-max');
  const bedTemp = document.getElementById('spool-input-temp-bed');
  const dryTemp = document.getElementById('spool-input-dry-temp');
  const dryHours = document.getElementById('spool-input-dry-hours');
  const tareWeight = document.getElementById('spool-input-tare-weight');
  const priceInput = document.getElementById('spool-input-price');

  if (minNozzle) minNozzle.value = matData.nozzle_min;
  if (maxNozzle) maxNozzle.value = matData.nozzle_max;
  if (bedTemp) bedTemp.value = matData.bed;
  if (dryTemp) dryTemp.value = matData.dry_temp;
  if (dryHours) dryHours.value = matData.dry_hours;
  if (tareWeight) tareWeight.value = matData.tare;
  if (priceInput) priceInput.value = matData.price;
}

export function selectTarePreset(tareGrams) {
  const tareInput = document.getElementById('spool-input-tare-weight');
  if (tareInput) tareInput.value = tareGrams;
}

export function renderColorChips() {
  const container = document.getElementById('spool-color-palette-chips');
  if (!container) return;

  container.innerHTML = ColorPalettePresets.map(c => `
    <button type="button"
            onclick="window.selectColorChip('${c.hex}', '${c.name.replace(/'/g, "\\'")}')"
            class="w-7 h-7 rounded-lg border-2 border-transparent hover:scale-110 active:scale-95 transition-transform flex items-center justify-center shadow-sm"
            style="background-color: ${c.hex}"
            title="${c.name}">
    </button>
  `).join('');
}

export function selectColorChip(hex, name) {
  const hexInput = document.getElementById('spool-input-color-hex');
  const hexTextInput = document.getElementById('spool-input-color-hex-text');
  const nameInput = document.getElementById('spool-input-color-name');

  if (hexInput) hexInput.value = hex;
  if (hexTextInput) hexTextInput.value = hex;
  if (nameInput && (!nameInput.value || ColorPalettePresets.some(p => p.name === nameInput.value))) {
    nameInput.value = name;
  }
}

/**
 * Saves new spool from wizard
 */
export async function handleSaveSpool(e, appState, onUpdate) {
  if (e && e.preventDefault) e.preventDefault();
  if (editingSpool) {
    const original = editingSpool;
    const changes = {};
    for (const [key, field] of Object.entries({...spoolEditFields, weight_remaining: 'current-weight'})) {
      const raw = document.getElementById(`spool-input-${field}`).value.trim();
      const value = ['brand', 'material', 'color_name', 'color_hex'].includes(key) ? raw : (raw === '' ? null : Number(raw));
      if (value !== (original[key] ?? null)) changes[key] = value;
    }
    return mutation(`edit-spool-${original.id}`, async () => {
      try {
        const saved = await apiJson(`/api/v1/spools/${original.id}`, jsonRequest('PATCH', changes));
        appState.spools = appState.spools.map(item => item.id === original.id ? saved : item);
        closeModalWithAnimation('modal-add-spool');
        showToast('Изменения сохранены', saved.brand + ' ' + saved.material, 'success');
        if (onUpdate) await onUpdate();
      } catch (error) {
        showToast('Не удалось сохранить изменения', error.message, 'error');
      }
    });
  }
  const initialWeight = parseFloat(document.getElementById('spool-input-initial-weight').value) || 1000;
  const currentWeight = Number(document.getElementById('spool-input-current-weight').value);
  const tareWeight = parseFloat(document.getElementById('spool-input-tare-weight').value) || 220;
  const pricePerKg = Number(document.getElementById('spool-input-price').value);

  const newSpool = {
    brand: document.getElementById('spool-input-brand').value.trim(),
    material: document.getElementById('spool-input-material').value,
    color_name: document.getElementById('spool-input-color-name').value.trim(),
    color_hex: document.getElementById('spool-input-color-hex').value,
    diameter: 1.75,
    weight_netto: initialWeight,
    spool_tare: tareWeight,
    weight_remaining: currentWeight,
    cost_per_kg: pricePerKg,
    nozzle_temp_min: parseInt(document.getElementById('spool-input-temp-nozzle-min').value) || 200,
    nozzle_temp_max: parseInt(document.getElementById('spool-input-temp-nozzle-max').value) || 220,
    bed_temp: parseInt(document.getElementById('spool-input-temp-bed').value) || 60,
    dry_temp: parseInt(document.getElementById('spool-input-dry-temp').value) || 50,
    dry_hours: parseInt(document.getElementById('spool-input-dry-hours').value) || 6
  };

  return mutation('create-spool', async () => {
    try {
      const saved = await apiJson('/api/v1/spools', jsonRequest('POST', newSpool));
      appState.spools.unshift(saved);
      closeModalWithAnimation('modal-add-spool');
      showToast('Катушка добавлена', saved.brand+' '+saved.material, 'success');
      if (onUpdate) await onUpdate();
    } catch (error) { showToast('Катушка не сохранена', error.message, 'error'); }
  });
}

/**
 * Deletes / Retires spool from active vault
 */
export async function deleteSpool(id, appState, onUpdate) {
  if (!confirm('Убрать катушку из активного склада? Записи о прошлых печатях сохранятся.')) return;

  if (!appState.isMockMode) {
    try {
      const response = await fetch(`/api/v1/spools/${id}`, { method: 'DELETE' });
      if (!response.ok) {
        const body = await response.json().catch(() => ({}));
        throw new Error(body.detail || `HTTP ${response.status}`);
      }
    } catch (err) {
      showToast('Не удалось убрать катушку', err.message, 'error');
      return;
    }
  }

  const spool = appState.spools.find(item => String(item.id) === String(id));
  if (spool) spool.is_archived = true;
  showToast('Катушка в архиве', 'История печати сохранена. Катушку можно вернуть из архива.', 'success');
  if (onUpdate) onUpdate();
}

export async function restoreSpool(id, appState, onUpdate) {
  try {
    const response = await fetch(`/api/v1/spools/${id}/restore`, { method: 'POST' });
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error(body.detail || `HTTP ${response.status}`);
    }
    const restored = await response.json();
    const index = appState.spools.findIndex(item => String(item.id) === String(id));
    if (index >= 0) appState.spools[index] = restored;
    else appState.spools.push(restored);
    showToast('Катушка восстановлена', 'Катушка снова доступна для учета и печати.', 'success');
    if (onUpdate) onUpdate();
  } catch (err) {
    showToast('Не удалось восстановить катушку', err.message, 'error');
  }
}
