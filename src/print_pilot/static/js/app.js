import { initWorkspace, loadHistory, loadPreferences } from './workspace.js';
import { apiJson, jsonRequest, escapeHtml, safeColor, safeImage, mutation, workshopPreferences } from './api.js';
/**
 * PrintPilot Main Application Entry Point (ES6) v0.4.0
 * Responsive Fullscreen Layout, Collapsible Sidebar, Dual Theme Engine (Light/Dark),
 * Embedded Section Analytics, Step-by-Step Wizards, 3MF Preflight & Safe Fleet Management.
 */

import {
  initDelegatedSpotlight,
  animateDelta,
  openModalWithAnimation,
  closeModalWithAnimation,
  showToast
} from './kokonut_ui.js';

import {
  renderSpoolGrid,
  renderSpoolAnalytics,
  toggleSpoolAnalytics,
  updatePreflightHighlight,
  openWeighModal,
  calcNetFromGrossLive,
  handleSaveWeigh,
  openAddSpoolModal,
  openEditSpoolModal,
  goToSpoolWizardStep,
  nextSpoolWizardStep,
  prevSpoolWizardStep,
  isColorDark,
  handleVendorSelect,
  handleMaterialSelect,
  selectTarePreset,
  selectColorChip,
  handleSaveSpool,
  deleteSpool,
  restoreSpool
} from './spools.js';

import {
  renderPrintersFleet,
  renderFleetAnalytics,
  renderMaintenanceGrid,
  handleMaintClick,
  executeCompleteMaintenance,
  openAddPrinterModal,
  handlePrinterPresetChange,
  goToPrinterWizardStep,
  nextPrinterWizardStep,
  prevPrinterWizardStep,
  handleWizardConnTypeChange,
  handleSaveNewPrinter,
  openEditPrinterModal,
  handleSaveEditPrinter,
  openEditMaintenanceModal,
  handleSaveEditMaintenance,
  openDeletePrinterModal,
  confirmDeletePrinter,
  configurePrinterConnectionModal,
  handleConnTypeChange,
  testPrinterConnection,
  savePrinterConnection,
  syncPrinterTelemetry,
  openAmsAssignModal,
  confirmAmsSpoolAssignment,
  detectLocalBambuStudio,
  submitCloudLogin,
  submitCloudLoginAndBind,
  submitManualCloudConnect,
  fetchCloudStatus,
  setBambuCloudState,
  loadCloudDevices,
  handleCloudDeviceSelect,
  syncBambuAmsPending,
  openAmsPendingNewModal,
  openAmsPendingExistingModal,
  deferAmsPending,
  submitAmsPendingNew,
  submitAmsPendingExisting
} from './printers.js';
import { openPrinterDetails, selectPrinterDetailsTab, closePrinterDetails } from './printer_details.js';

import {
  initGlobalHotkeys,
  initPreflightDropzone,
  handlePreflightFile,
  clearModalFile,
  clear3MFPreview,
  quickSpend3mfSlots,
  handleSlotSpoolChange,
  recalculateCostLive,
  recalcModalLivePreview,
  submitJobRecord,
  renderJobsTable
} from './print_ops.js';

import { renderDashboard } from './dashboard.js?v=2';

import { createRouter, hashForTab } from './core/router.js';
import { initShell } from './views/shell.js';
import { runTransition } from './ui/transition.js';

// Central Application State
export const AppState = {
  isMockMode: false,
  activeTab: 'dashboard',
  materialFilter: 'ALL',
  searchQuery: '',
  preflightGrams: 0,
  printers: [],
  amsSyncByPrinter: {},
  spools: [],
  showArchivedSpools: false,
  maintenance: [],
  jobs: [],
  metrics: null,
  theme: 'light'
};

window.__APP_STATE__ = AppState;

let preflightDebounceTimer = null;
let telemetryIntervalId = null;
let syncCycleInFlight = false;
let notificationReturnFocus = null;

// Pure Clean Start — No Mock Data Fallback


// =========================================================================
// 1. Shell, theme and navigation
//    The shell (rail, top bar, toolbar, status bar, palette) lives in views/shell.js;
//    the hash router in core/router.js. `switchTab` stays as a thin compatibility
//    wrapper for the legacy screens that still call it.
// =========================================================================
let shell = null;
let router = null;

export function initTheme() {
  // Theme and density are restored by initShell(); kept as an export for compatibility.
}

export function toggleTheme(event) {
  if (!shell) return;
  const next = shell.getTheme() === 'dark' ? 'light' : 'dark';
  const rect = event?.currentTarget?.getBoundingClientRect?.();
  const origin = rect ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 } : undefined;
  void runTransition(() => {
    shell.setTheme(next);
    AppState.theme = next;
  }, { kind: 'theme', origin }).then(() => renderSpoolAnalytics(AppState));
}

export function toggleDensity() {
  shell?.setDensity(shell.getDensity() === 'compact' ? 'comfortable' : 'compact');
}

export function toggleSidebar() {
  shell?.toggleRail();
}

export function switchTab(tabId) {
  const hash = hashForTab(tabId);
  if (router) router.navigate(hash);
  else activateTab(tabId);
}

/** Shows the section pane of a legacy tab and renders its view. */
function activateTab(tabId, route = null) {
  if (tabId === 'maintenance') tabId = 'printers';
  const previousTab = AppState.activeTab;
  AppState.activeTab = tabId;

  document.querySelectorAll('.tab-content').forEach(el => el.classList.add('hidden'));
  document.getElementById(`tab-content-${tabId}`)?.classList.remove('hidden');
  if (route && shell) shell.setRoute(route);

  if (tabId === 'history') void loadHistory();
  else if (tabId === 'settings') void loadPreferences(AppState);

  if (tabId === 'dashboard') {
    renderDashboard(AppState);
  } else if (tabId === 'spools') {
    renderSpoolGrid(AppState);
  } else if (tabId === 'printers') {
    renderPrintersFleet(AppState);
    renderMaintenanceGrid(AppState);
    if (previousTab !== 'printers') void syncBambuAmsPending(AppState, () => {
      if (AppState.activeTab === 'printers') renderPrintersFleet(AppState);
    });
  } else if (tabId === 'ops') {
    renderJobsTable(AppState);
    recalculateCostLive(AppState);
  }

  if (window.lucide) window.lucide.createIcons();
}

/** Router callback: one address -> one visible section (+ printer details when an id is given). */
function handleRoute(route, previous) {
  const showRoute = () => activateTab(route.tab, route);
  const sectionChanged = !previous || previous.tab !== route.tab;
  if (sectionChanged && previous) void runTransition(showRoute, { kind: 'page' });
  else if (sectionChanged) showRoute();
  else if (shell) shell.setRoute(route);

  if (route.name === 'printers' && route.params.id) {
    // The details window markup is not part of index.html yet (it moves to the printer page
    // in stage 5), so guard instead of throwing inside the router.
    if (document.getElementById('modal-printer-details')) openPrinterDetails(route.params.id, AppState);
    else showToast('Карточка принтера', 'Страница принтера появится на следующем этапе обновления интерфейса.', 'info');
  } else if (document.getElementById('modal-printer-details')?.classList.contains('is-open')) {
    window.closeModal('modal-printer-details');
  }
  if (route.name === 'settings' && route.params.section === 'notifications') {
    void window.openNotificationSettingsModal();
  }
}

// =========================================================================
// 4. Data Synchronization Engine (FastAPI SQLite WAL)
// =========================================================================
export async function syncAllData(silent = false) {
  if (syncCycleInFlight) return;
  syncCycleInFlight = true;
  const statusBadge = document.getElementById('backend-status-badge');

  const resources = [
    {
      key: 'spools',
      url: AppState.showArchivedSpools
        ? '/api/v1/spools?include_archived=true'
        : '/api/v1/spools',
      label: 'катушки'
    },
    { key: 'printers', url: '/api/v1/printers', label: 'принтеры' },
    { key: 'maintenance', url: '/api/v1/maintenance/tasks', label: 'обслуживание' },
    { key: 'jobs', url: '/api/v1/jobs?limit=50', label: 'задания' }
  ];
  const loadResources = async () => Promise.all(resources.map(async resource => {
    try {
      const response = await fetch(resource.url, { signal: AbortSignal.timeout(3000) });
      if (!response.ok) return { ...resource, ok: false };
      const data = await response.json();
      if (!Array.isArray(data)) return { ...resource, ok: false };
      AppState[resource.key] = data;
      return { ...resource, ok: true };
    } catch (error) {
      return { ...resource, ok: false };
    }
  }));

  try {
    let results = await loadResources();
    try{Object.assign(workshopPreferences,await apiJson('/api/v1/settings/workshop'));}catch(error){ /* Preserve the last known display currency. */ }
    const configuredPrinters = (AppState.printers || []).filter(printer => {
      const conn = String(printer.connection_type || '').toLowerCase();
      if (['moonraker', 'octoprint', 'bambu_local', 'bambu'].includes(conn)) {
        return !!printer.ip_address;
      }
      if (conn === 'bambu_cloud') {
        return !!(printer.serial_number && printer.cloud_user_id);
      }
      return false;
    });
    const telemetryResults = await Promise.all(configuredPrinters.map(async printer => {
      try {
        const response = await fetch(`/api/v1/printers/${printer.id}/sync`, {
          method: 'POST',
          signal: AbortSignal.timeout(12000)
        });
        return { printer, ok: response.ok };
      } catch (error) {
        return { printer, ok: false };
      }
    }));

    // Printer sync writes telemetry to the backend; reload DB-backed views only
    // after those calls finish so the UI reflects the new server state.
    if (configuredPrinters.length) results = await loadResources();
    if (AppState.activeTab === 'printers') await syncBambuAmsPending(AppState);

    const failedData = results.filter(result => !result.ok);
    const failedTelemetry = telemetryResults.filter(result => !result.ok);
    const failures = [
      ...failedData.map(result => result.label),
      ...failedTelemetry.map(result => `${result.printer.name || 'Принтер'} (телеметрия)`)
    ];
    const totalChecks = resources.length + configuredPrinters.length;
    const failedCount = failedData.length + failedTelemetry.length;
    const healthy = failedCount === 0;
    const offline = failedCount === totalChecks;
    AppState.isMockMode = false;

    if (statusBadge) {
      statusBadge.setAttribute(
        'aria-label',
        healthy
          ? 'Синхронизация завершена. Повторить проверку'
          : `Синхронизация: ${totalChecks - failedCount} из ${totalChecks} источников. Повторить проверку`
      );
    }
    shell?.statusBar.setDb({
      state: offline ? 'offline' : healthy ? 'ok' : 'partial',
      text: offline
        ? 'Офлайн'
        : healthy
          ? (configuredPrinters.length ? `База · ${configuredPrinters.length} принт.` : 'Только база')
          : `Частично · ${totalChecks - failedCount}/${totalChecks} источника`,
      title: healthy
        ? (configuredPrinters.length
          ? 'База данных и настроенная телеметрия обновлены. Нажмите для повторной проверки.'
          : 'Обновлена только база данных; принтеры для телеметрии не настроены. Нажмите для повтора.')
        : `Не удалось обновить: ${failures.join(', ')}. Последние загруженные данные сохранены. Нажмите для повтора.`
    });

    if (!silent) {
      if (healthy) {
        showToast('Синхронизировано', configuredPrinters.length
          ? `Данные базы и телеметрия ${configuredPrinters.length} принтеров обновлены.`
          : 'Обновлена только база данных; принтеры для телеметрии не настроены.', 'success');
      } else {
        showToast(offline ? 'Сервер недоступен' : 'Синхронизация неполная',
          `Ошибки: ${failures.join(', ')}. Последние загруженные данные сохранены.`, 'warning');
      }
    }
  } finally {
    syncCycleInFlight = false;
    const isModalOpen = !!document.querySelector('.cockpit-modal-backdrop:not(.hidden)');
    if (silent) {
      updateSidebarBadges();
      if (!isModalOpen) {
        if (AppState.activeTab === 'dashboard') {
          renderDashboard(AppState);
        } else if (AppState.activeTab === 'printers') {
          renderPrintersFleet(AppState);
          renderMaintenanceGrid(AppState);
        } else if (AppState.activeTab === 'ops') {
          renderJobsTable(AppState);
        } else if (AppState.activeTab === 'spools') {
          const searchInput = document.getElementById('global-search-input');
          if (!searchInput || document.activeElement !== searchInput) {
            renderSpoolGrid(AppState);
          }
        }
      }
    } else {
      renderAllViews();
    }
  }
}

export function updateSidebarBadges() {
  shell?.updateBadges(AppState);
  shell?.statusBar.setTelemetry(AppState.printers);
}

export function renderAllViews() {
  populateDropdowns();
  renderDashboard(AppState);
  renderSpoolGrid(AppState);
  renderPrintersFleet(AppState);
  renderMaintenanceGrid(AppState);
  renderJobsTable(AppState);
  updateSidebarBadges();

  if (window.lucide) window.lucide.createIcons();
}

window.refreshAllUI = renderAllViews;
window.filterSpools = () => renderSpoolGrid(AppState);

function populateDropdowns() {
  const printerSelects = [
    document.getElementById('job-printer-select'),
    document.getElementById('modal-job-printer')
  ];

  const spoolSelects = [
    document.getElementById('job-spool-select'),
    document.getElementById('modal-job-spool')
  ];

  const printersHtml = (AppState.printers || []).map(p => {
    return `<option value="${p.id}">${escapeHtml(p.name)} (${escapeHtml(p.model || p.kinematics)})</option>`;
  }).join('');

  printerSelects.forEach(sel => {
    if(sel){const selected=sel.value;sel.innerHTML=printersHtml || '<option value="">Сначала добавьте принтер</option>';if([...sel.options].some(o=>o.value===selected))sel.value=selected;}
  });

  const spoolsHtml = (AppState.spools || []).filter(s => !s.is_archived).map(s => {
    const rem = Math.round(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000));
    return `<option value="${s.id}">${escapeHtml(s.brand)} ${escapeHtml(s.material)} [${escapeHtml(s.color_name)}] — ${rem}г</option>`;
  }).join('');

  spoolSelects.forEach(sel => {
    if(sel){const selected=sel.value;sel.innerHTML=spoolsHtml || '<option value="">Сначала добавьте катушку</option>';if([...sel.options].some(o=>o.value===selected))sel.value=selected;}
  });
}

// =========================================================================
// 5. Global Window Event Handlers & Modal Controllers
// =========================================================================
window.switchTab = switchTab;
window.toggleSidebar = toggleSidebar;
window.toggleTheme = toggleTheme;
window.toggleDensity = toggleDensity;
window.toggleSpoolAnalytics = toggleSpoolAnalytics;

window.setMaterialFilter = (mat) => {
  AppState.materialFilter = mat;
  document.querySelectorAll('[data-material]').forEach(chip => {
    chip.setAttribute('aria-pressed', String(chip.dataset.material === mat));
  });
  renderSpoolGrid(AppState);
};

window.handleGlobalSearch = (val) => {
  AppState.searchQuery = val;
  if (AppState.activeTab === 'spools') {
    renderSpoolGrid(AppState);
  }
};

window.handlePreflightInputChange = (val) => {
  clearTimeout(preflightDebounceTimer);
  preflightDebounceTimer = setTimeout(() => {
    const grams = parseFloat(val) || 0;
    AppState.preflightGrams = grams;
    const clearBtn = document.getElementById('clear-preflight-btn');
    if (clearBtn) clearBtn.hidden = !(grams > 0);
    updatePreflightHighlight(grams);
  }, 200);
};

window.clearPreflight = () => {
  const input = document.getElementById('vault-preflight-input');
  if (input) input.value = '';
  const clearBtn = document.getElementById('clear-preflight-btn');
  if (clearBtn) clearBtn.hidden = true;
  AppState.preflightGrams = 0;
  updatePreflightHighlight(0);
};

// Spool Modal & Wizard Bindings
window.openAddSpoolModal = openAddSpoolModal;
window.openEditSpoolModal = id => openEditSpoolModal(id, AppState);
window.goToSpoolWizardStep = goToSpoolWizardStep;
window.nextSpoolWizardStep = nextSpoolWizardStep;
window.prevSpoolWizardStep = prevSpoolWizardStep;
window.handleVendorSelect = handleVendorSelect;
window.handleMaterialSelect = handleMaterialSelect;
window.selectTarePreset = selectTarePreset;
window.selectColorChip = selectColorChip;
window.handleSaveSpool = (e) => handleSaveSpool(e, AppState, renderAllViews);
window.openWeighModal = (id) => openWeighModal(id, AppState);
window.calcNetFromGrossLive = () => {
  const spoolId = document.getElementById('weigh-spool-id')?.value;
  const spool = AppState.spools.find(s => s.id == spoolId);
  calcNetFromGrossLive(spool);
};
window.handleSaveWeigh = (e) => handleSaveWeigh(e, AppState, renderAllViews);
window.deleteSpool = (id) => deleteSpool(id, AppState, renderAllViews);
window.restoreSpool = (id) => restoreSpool(id, AppState, renderAllViews);
window.toggleSpoolArchiveView = async () => {
  const archiveButton = document.getElementById('btn-toggle-spool-archive');
  AppState.showArchivedSpools = !AppState.showArchivedSpools;
  if (archiveButton) {
    archiveButton.textContent = AppState.showArchivedSpools ? 'Активные' : 'Архив';
    archiveButton.setAttribute('aria-pressed', String(AppState.showArchivedSpools));
  }

  try {
    const url = AppState.showArchivedSpools
      ? '/api/v1/spools?include_archived=true'
      : '/api/v1/spools';
    const response = await fetch(url, { signal: AbortSignal.timeout(3000) });
    if (!response.ok) throw new Error(await responseError(response));
    AppState.spools = await response.json();
    renderAllViews();
  } catch (error) {
    AppState.showArchivedSpools = !AppState.showArchivedSpools;
    if (archiveButton) {
      archiveButton.textContent = AppState.showArchivedSpools ? 'Активные' : 'Архив';
      archiveButton.setAttribute('aria-pressed', String(AppState.showArchivedSpools));
    }
    showToast('Не удалось загрузить архив', error.message, 'error');
  }
};

// Printer Modal & Wizard Bindings
window.openAddPrinterModal = openAddPrinterModal;
window.handlePrinterPresetChange = handlePrinterPresetChange;
window.goToPrinterWizardStep = goToPrinterWizardStep;
window.nextPrinterWizardStep = nextPrinterWizardStep;
window.prevPrinterWizardStep = prevPrinterWizardStep;
window.handleWizardConnTypeChange = handleWizardConnTypeChange;
window.handleSaveNewPrinter = (e) => handleSaveNewPrinter(e, AppState, renderAllViews);
window.openEditPrinterModal = (id) => openEditPrinterModal(id, AppState);
window.handleSaveEditPrinter = (e) => handleSaveEditPrinter(e, AppState, renderAllViews);
window.openDeletePrinterModal = (id) => openDeletePrinterModal(id, AppState);
window.confirmDeletePrinter = () => confirmDeletePrinter(AppState, renderAllViews);
window.configurePrinterConnectionModal = (id) => configurePrinterConnectionModal(id, AppState);
window.handleConnTypeChange = handleConnTypeChange;
window.testPrinterConnection = () => testPrinterConnection(AppState);
window.savePrinterConnection = (e) => savePrinterConnection(e, AppState, renderAllViews);
window.syncPrinterTelemetry = (id) => syncPrinterTelemetry(id, AppState, renderAllViews);
window.detectLocalBambuStudio = detectLocalBambuStudio;
window.submitCloudLogin = (e) => submitCloudLoginAndBind(AppState, renderAllViews);
window.submitCloudLoginAndBind = (e) => submitCloudLoginAndBind(AppState, renderAllViews);
window.submitManualCloudConnect = (e) => submitManualCloudConnect(AppState, renderAllViews);
window.fetchCloudStatus = fetchCloudStatus;
window.setBambuCloudState = setBambuCloudState;
window.loadCloudDevices = loadCloudDevices;
window.handleCloudDeviceSelect = handleCloudDeviceSelect;
window.openAmsAssignModal = (printerId, trayId, slotLabel, currentSpoolId) => openAmsAssignModal(printerId, trayId, slotLabel, currentSpoolId);
window.confirmAmsSpoolAssignment = (e) => confirmAmsSpoolAssignment(e, AppState, renderAllViews);
window.openAmsPendingNewModal = (printerId, pendingId) => openAmsPendingNewModal(printerId, pendingId, AppState);
window.openAmsPendingExistingModal = (printerId, pendingId) => openAmsPendingExistingModal(printerId, pendingId, AppState);
window.deferAmsPending = (printerId, pendingId) => deferAmsPending(printerId, pendingId, AppState, renderAllViews);
window.submitAmsPendingNew = (e) => submitAmsPendingNew(e, AppState, renderAllViews);
window.submitAmsPendingExisting = (e) => submitAmsPendingExisting(e, AppState, renderAllViews);

// Maintenance Bindings
window.openEditMaintenanceModal = (taskId) => openEditMaintenanceModal(taskId, AppState);
window.handleSaveEditMaintenance = (e) => handleSaveEditMaintenance(e, AppState, renderAllViews);
window.handleMaintClick = (taskId) => executeCompleteMaintenance(taskId, AppState, renderAllViews);

// Print Ops Bindings
window.recalculateCostLive = () => recalculateCostLive(AppState);
window.recalcModalLivePreview = () => recalcModalLivePreview(AppState);
window.clearModalFile = () => clearModalFile(AppState);
window.clear3MFPreview = clear3MFPreview;
window.quickSpend3mfSlots = () => quickSpend3mfSlots(AppState, () => syncAllData(true));
window.handleSlotSpoolChange = (slotIdx, val) => handleSlotSpoolChange(slotIdx, val, AppState);

window.openLogJobModal = () => {
  populateDropdowns();
  recalcModalLivePreview(AppState);
  openModalWithAnimation('modal-log-job');
  setTimeout(() => {
    const titleInput = document.getElementById('modal-job-title');
    if (titleInput) titleInput.focus();
  }, 60);
};

window.handleLogPrintJob = async (e) => {
  e.preventDefault();
  const title = document.getElementById('job-title').value.trim();
  const printerId = document.getElementById('job-printer-select').value;
  const spoolId = document.getElementById('job-spool-select').value;
  const hours = Number(document.getElementById('job-hours').value);
  const grams = Number(document.getElementById('job-grams').value);
  const wearRate = parseFloat(document.getElementById('rate-wear')?.value) || 25.0;

  const saved = await submitJobRecord(title, printerId, spoolId, hours, grams, wearRate, AppState, () => syncAllData(true), true);
  if(saved)document.getElementById('job-title').value = '';
};

window.handleModalLogPrintJob = async (e) => {
  e.preventDefault();
  const title = document.getElementById('modal-job-title').value.trim();
  const printerId = document.getElementById('modal-job-printer').value;
  const spoolId = document.getElementById('modal-job-spool').value;
  const hours = Number(document.getElementById('modal-job-hours').value);
  const grams = Number(document.getElementById('modal-job-grams').value);

  await submitJobRecord(title, printerId, spoolId, hours, grams, 25.0, AppState, () => syncAllData(true));
  closeModalWithAnimation('modal-log-job');
  document.getElementById('modal-job-title').value = '';
};

// Notification Settings Modal
export const NotificationConfig = {
  telegram_enabled: false,
  telegram_bot_token: '',
  telegram_chat_id: '',
  webhook_enabled: false,
  webhook_url: '',
  notify_on_complete: true,
  notify_on_maint: true,
  notify_on_depleted: true
};

function notificationSettingsFromForm() {
  return {
    ...NotificationConfig,
    telegram_enabled: !!document.getElementById('notify-telegram-enabled')?.checked,
    telegram_bot_token: document.getElementById('notify-telegram-token')?.value.trim() || '',
    telegram_chat_id: document.getElementById('notify-telegram-chat-id')?.value.trim() || '',
    webhook_enabled: !!document.getElementById('notify-webhook-enabled')?.checked,
    webhook_url: document.getElementById('notify-webhook-url')?.value.trim() || '',
    notify_on_complete: !!document.getElementById('notify-on-complete')?.checked,
    notify_on_maint: !!document.getElementById('notify-on-maint')?.checked,
    notify_on_depleted: !!document.getElementById('notify-on-depleted')?.checked
  };
}

function setNotificationMessage(message, isError = false) {
  const status = document.getElementById('notify-settings-status');
  if (!status) return;
  status.textContent = message;
  status.classList.toggle('text-rose-500', isError);
  status.classList.toggle('text-[var(--text-muted)]', !isError);
}

function setNotificationBusy(busy) {
  ['notify-btn-test', 'notify-btn-save'].forEach(id => {
    const button = document.getElementById(id);
    if (button) button.disabled = busy;
  });
}

async function responseError(response) {
  try {
    const data = await response.json();
    const detail = data.detail;
    if (Array.isArray(detail)) return detail.map(item => item.msg || JSON.stringify(item)).join('; ');
    if (typeof detail === 'string') return detail;
    return `HTTP ${response.status}`;
  } catch (error) {
    return `HTTP ${response.status}`;
  }
}

window.openNotificationSettingsModal = async () => {
  notificationReturnFocus = document.activeElement;
  const tgEnabled = document.getElementById('notify-telegram-enabled');
  const tgToken = document.getElementById('notify-telegram-token');
  const tgChatId = document.getElementById('notify-telegram-chat-id');
  const whEnabled = document.getElementById('notify-webhook-enabled');
  const whUrl = document.getElementById('notify-webhook-url');
  setNotificationMessage('Загружаем настройки…');
  setNotificationBusy(true);
  openModalWithAnimation('modal-notification-settings');
  window.switchNotifyTab('telegram');
  document.getElementById('notify-tab-btn-tg')?.focus();
  let loaded = false;
  try {
    const response = await fetch('/api/v1/settings/notifications');
    if (!response.ok) throw new Error(await responseError(response));
    const settings = await response.json();
    Object.assign(NotificationConfig, settings);
    if (tgEnabled) tgEnabled.checked = !!settings.telegram_enabled;
    if (tgToken) tgToken.value = settings.telegram_bot_token || '';
    if (tgChatId) tgChatId.value = settings.telegram_chat_id || '';
    if (whEnabled) whEnabled.checked = !!settings.webhook_enabled;
    if (whUrl) whUrl.value = settings.webhook_url || '';
    const complete = document.getElementById('notify-on-complete');
    const maintenance = document.getElementById('notify-on-maint');
    const depleted = document.getElementById('notify-on-depleted');
    if (complete) complete.checked = settings.notify_on_complete !== false;
    if (maintenance) maintenance.checked = settings.notify_on_maint !== false;
    if (depleted) depleted.checked = settings.notify_on_depleted !== false;
    loaded = true;
    setNotificationMessage('Настройки загружены с сервера.');
  } catch (error) {
    setNotificationMessage(`Не удалось загрузить настройки: ${error.message}`, true);
    showToast('Ошибка настроек', `Не удалось загрузить уведомления: ${error.message}`, 'error');
  } finally {
    setNotificationBusy(!loaded);
  }
};

window.switchNotifyTab = (tab) => {
  const tgBtn = document.getElementById('notify-tab-btn-tg');
  const whBtn = document.getElementById('notify-tab-btn-wh');
  const tgPane = document.getElementById('notify-pane-telegram');
  const whPane = document.getElementById('notify-pane-webhook');

  if (tab === 'telegram') {
    if (tgBtn) tgBtn.className = 'flex-1 py-1.5 px-3 rounded-lg text-xs font-semibold text-[var(--text-main)] bg-[var(--bg-card)] border border-[var(--border-color)] flex items-center justify-center gap-2';
    if (whBtn) whBtn.className = 'flex-1 py-1.5 px-3 rounded-lg text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text-main)] flex items-center justify-center gap-2 transition-colors';
    if (tgPane) tgPane.classList.remove('hidden');
    if (whPane) whPane.classList.add('hidden');
  } else {
    if (whBtn) whBtn.className = 'flex-1 py-1.5 px-3 rounded-lg text-xs font-semibold text-[var(--text-main)] bg-[var(--bg-card)] border border-[var(--border-color)] flex items-center justify-center gap-2';
    if (tgBtn) tgBtn.className = 'flex-1 py-1.5 px-3 rounded-lg text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text-main)] flex items-center justify-center gap-2 transition-colors';
    if (whPane) whPane.classList.remove('hidden');
    if (tgPane) tgPane.classList.add('hidden');
  }
  if (tgBtn) tgBtn.setAttribute('aria-selected', tab === 'telegram' ? 'true' : 'false');
  if (whBtn) whBtn.setAttribute('aria-selected', tab === 'webhook' ? 'true' : 'false');
  if (window.lucide) window.lucide.createIcons();
};

window.sendTestNotification = async () => {
  setNotificationBusy(true);
  setNotificationMessage('Отправляем тестовое уведомление…');
  try {
    const response = await fetch('/api/v1/notifications/test', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(notificationSettingsFromForm())
    });
    if (!response.ok) throw new Error(await responseError(response));
    const results = await response.json();
    const channels = Object.entries(results || {}).filter(([, result]) => result && !result.skipped);
    const failed = channels.filter(([, result]) => result.success !== true);
    if (!channels.length) throw new Error('Включите хотя бы один канал уведомлений.');
    if (failed.length) {
      const message = failed.map(([name, result]) => `${name}: ${result.error || 'ошибка отправки'}`).join('; ');
      throw new Error(message);
    }
    const delivered = channels.map(([name]) => name).join(', ');
    setNotificationMessage(`Тест доставлен: ${delivered}.`);
    showToast('Тест отправлен', `Уведомление доставлено: ${delivered}`, 'success');
  } catch (error) {
    setNotificationMessage(`Тест не отправлен: ${error.message}`, true);
    showToast('Ошибка теста', `Не удалось отправить уведомление: ${error.message}`, 'error');
  } finally {
    setNotificationBusy(false);
  }
};

window.saveNotificationSettings = async (e) => {
  if (e && e.preventDefault) e.preventDefault();
  const settings = notificationSettingsFromForm();
  setNotificationBusy(true);
  setNotificationMessage('Сохраняем настройки…');
  try {
    const response = await fetch('/api/v1/settings/notifications', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(settings)
    });
    if (!response.ok) throw new Error(await responseError(response));
    Object.assign(NotificationConfig, await response.json());
    setNotificationMessage('Настройки сохранены.');
    window.closeModal('modal-notification-settings');
    showToast('Настройки сохранены', 'Конфигурация уведомлений обновлена на сервере', 'success');
  } catch (error) {
    setNotificationMessage(`Не удалось сохранить: ${error.message}`, true);
    showToast('Ошибка сохранения', `Настройки не сохранены: ${error.message}`, 'error');
  } finally {
    setNotificationBusy(false);
  }
};

window.openPrinterDetails = (id) => {
  if (router) router.navigate(`#/printers/${encodeURIComponent(id)}`);
  else openPrinterDetails(id, AppState);
};
window.selectPrinterDetailsTab = (tab) => selectPrinterDetailsTab(tab, AppState);

window.closeModal = (id) => {
  if (id === 'modal-printer-details') {
    closePrinterDetails();
    if (router?.current()?.params?.id) router.navigate('#/printers');
  }
  closeModalWithAnimation(id);
  if (id === 'modal-notification-settings' && notificationReturnFocus instanceof HTMLElement) {
    notificationReturnFocus.focus();
  }
};
window.checkBackendHealth = () => syncAllData(false);

// =========================================================================
// 6. Application Startup & Lifecycle
// =========================================================================
document.addEventListener('DOMContentLoaded', async () => {
  initWorkspace(AppState, () => syncAllData(true));
  const go = hash => router?.navigate(hash);
  shell = initShell({
    getState: () => AppState,
    go,
    actions: {
      openLogJobModal: () => window.openLogJobModal(),
      openAddPrinterModal: () => window.openAddPrinterModal(),
      openAddSpoolModal: () => window.openAddSpoolModal(),
      openNotifications: () => window.openNotificationSettingsModal(),
      toggleTheme: () => toggleTheme(),
      toggleDensity,
      focusSpool: spool => {
        const query = [spool.brand, spool.color_name].filter(Boolean).join(' ');
        AppState.searchQuery = query;
        const input = document.getElementById('global-search-input');
        if (input) input.value = query;
        go('#/materials');
        renderSpoolGrid(AppState);
      },
    },
  });
  AppState.theme = shell.getTheme();
  initDelegatedSpotlight();
  initGlobalHotkeys(AppState);
  document.querySelectorAll('[data-material]').forEach(chip => {
    chip.addEventListener('click', () => window.setMaterialFilter(chip.dataset.material));
  });

  // Initialize dropzones
  initPreflightDropzone('modal-dropzone', 'modal-file-input', AppState);
  initPreflightDropzone('ops-dropzone', 'ops-file-input', AppState);

  // Setup initial view from the address (defaults to the overview)
  router = createRouter({ onChange: handleRoute });
  router.start();

  // Render first; sync in the background so unreachable printers cannot block startup.
  void syncAllData(true);

  // Database and configured printer telemetry refresh; guarded against overlap.
  telemetryIntervalId = setInterval(() => {
    syncAllData(true);
  }, 12000);
});

document.addEventListener('keydown', event => {
  const modal = document.getElementById('modal-notification-settings');
  if (event.key === 'Tab' && modal && !modal.classList.contains('hidden')) {
    const focusable = [...modal.querySelectorAll('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href], [tabindex]:not([tabindex="-1"])')]
      .filter(element => element.getClientRects().length > 0);
    if (focusable.length) {
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && (document.activeElement === first || !modal.contains(document.activeElement))) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }
    return;
  }
  if (event.target?.getAttribute?.('role') === 'tab' && ['ArrowLeft', 'ArrowRight'].includes(event.key)) {
    event.preventDefault();
    const nextTab = event.target.id === 'notify-tab-btn-tg' ? 'notify-tab-btn-wh' : 'notify-tab-btn-tg';
    document.getElementById(nextTab)?.focus();
    window.switchNotifyTab(nextTab === 'notify-tab-btn-tg' ? 'telegram' : 'webhook');
    return;
  }
  if (event.key === 'Escape' && modal && !modal.classList.contains('hidden')) {
    window.closeModal('modal-notification-settings');
  }
});
