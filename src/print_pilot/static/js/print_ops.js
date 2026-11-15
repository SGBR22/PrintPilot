import { apiJson, jsonRequest, escapeHtml, safeColor, safeImage, mutation } from './api.js';
/**
 * PrintPilot Print Ops & Cost Module v0.4.0
 * Fixed 3MF Multi-Part Upload to /api/v1/slicer/parse-file,
 * Interactive 3MF Preview Card with Slot-to-Spool Mapping & 1-Click Fast Deduction,
 * Multi-material (AMS / MMU / CFS) slot allocation, and reactive cost calculator.
 */

import { showToast, closeModalWithAnimation, animateDelta } from './kokonut_ui.js';

let currentPreflightData = null;
let bambuAccountingJob = null;
let currentAllocatedSlots = [];
const PRINT_JOB_IDEMPOTENCY_STORAGE_KEY = 'printpilot.pending-print-job-idempotency';
const pendingPrintJobFallback = new Map();

/**
 * Color distance metric for matching filament color to warehouse spools
 */
function hexToRgb(hex) {
  const c = hex.replace('#', '');
  if (c.length === 3) {
    return [
      parseInt(c[0] + c[0], 16),
      parseInt(c[1] + c[1], 16),
      parseInt(c[2] + c[2], 16)
    ];
  }
  return [
    parseInt(c.substring(0, 2), 16) || 0,
    parseInt(c.substring(2, 4), 16) || 0,
    parseInt(c.substring(4, 6), 16) || 0
  ];
}

function colorDistance(hexA, hexB) {
  if (!hexA || !hexB) return 999;
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  return Math.sqrt(
    Math.pow(r1 - r2, 2) * 0.30 +
    Math.pow(g1 - g2, 2) * 0.59 +
    Math.pow(b1 - b2, 2) * 0.11
  );
}

/**
 * Finds the most suitable in-stock spool from warehouse matching color & material
 */
function findBestMatchingSpool(spools, targetHex, targetMaterial) {
    const candidates = (spools || []).filter(s => !s.is_archived && s.weight_remaining > 0 && s.material.toUpperCase() === String(targetMaterial).toUpperCase());
    return candidates.sort((a,b) => colorDistance(a.color_hex,targetHex)-colorDistance(b.color_hex,targetHex))[0] || null;
}

/**
 * Global hotkey listener: [N] for new print job, [Ctrl+K] for quick search
 */
export function initGlobalHotkeys(appState) {
  window.addEventListener('keydown', (e) => {
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(e.target.tagName)) {
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      const searchInput = document.getElementById('spool-search-input');
      if (searchInput) {
        searchInput.focus();
        searchInput.select();
      }
      return;
    }

    if (e.key === 'n' || e.key === 'N') {
      e.preventDefault();
      window.openLogJobModal();
    }
  });
}

/**
 * Initializes drag & drop preflight file parsing for both modal and page
 */
export function initPreflightDropzone(dropzoneEl, fileInputEl, appState) {
  const dropzone = typeof dropzoneEl === 'string' ? document.getElementById(dropzoneEl) : dropzoneEl;
  const fileInput = typeof fileInputEl === 'string' ? document.getElementById(fileInputEl) : fileInputEl;

  if (!dropzone) return;

  dropzone.addEventListener('click', () => {
    if (fileInput) fileInput.click();
  });

  if (fileInput) {
    fileInput.addEventListener('change', (e) => {
      if (e.target.files && e.target.files[0]) {
        handlePreflightFile(e.target.files[0], appState);
      }
    });
  }

  ['dragenter', 'dragover'].forEach(eventName => {
    dropzone.addEventListener(eventName, (e) => {
      e.preventDefault();
      e.stopPropagation();
      dropzone.classList.remove('dropzone-idle');
      dropzone.classList.add('dropzone-active');
    }, false);
  });

  ['dragleave', 'drop'].forEach(eventName => {
    dropzone.addEventListener(eventName, (e) => {
      e.preventDefault();
      e.stopPropagation();
      dropzone.classList.remove('dropzone-active');
      dropzone.classList.add('dropzone-idle');
    }, false);
  });

  dropzone.addEventListener('drop', (e) => {
    const dt = e.dataTransfer;
    if (dt && dt.files && dt.files[0]) {
      handlePreflightFile(dt.files[0], appState);
    }
  }, false);
}

/**
 * Handles uploaded .gcode or .3mf file with reliable backend endpoint /api/v1/slicer/parse-file
 */
export async function handlePreflightFile(file, appState) {
  const accountingJob = bambuAccountingJob;
  const idleContent = document.getElementById('modal-dropzone-idle-content') || document.getElementById('ops-dropzone-idle-content');
  const loadingEl = document.getElementById('modal-dropzone-loading') || document.getElementById('ops-dropzone-loading');

  if (idleContent) idleContent.classList.add('hidden');
  if (loadingEl) loadingEl.classList.remove('hidden');

  try {
    const formData = new FormData();
    formData.append('file', file);

    let parsedData = null;

    // 1. Try backend parse endpoint (/api/v1/slicer/parse-file then /api/v1/preflight/parse)
    if (!appState.isMockMode) {
      try {
        let res = await fetch(accountingJob ? '/api/v1/slicer/parse-file?single_plate=true' : '/api/v1/slicer/parse-file', {
          method: 'POST',
          body: formData
        });
        if (!res.ok && !accountingJob) {
          res = await fetch('/api/v1/preflight/parse', {
            method: 'POST',
            body: formData
          });
        }
        if (res.ok) {
          parsedData = await res.json();
        } else {
          const errBody = await res.json().catch(() => ({}));
          throw new Error(errBody.detail || `HTTP ${res.status}`);
        }
      } catch (netErr) {
        if (accountingJob) throw netErr;
        if (file.name.toLowerCase().endsWith('.3mf') || file.name.includes('.gcode.3mf')) {
          console.warn('Backend 3MF parser failed:', netErr);
          showToast('Ошибка анализа 3MF', 'Не удалось извлечь метаданные архива 3MF. Заполните параметры вручную.', 'warning');
          return;
        }
        console.warn('Backend slicer parse API error, trying client-side G-code reader', netErr);
      }
    }

    // 2. Client-side Fallback Parser only for text G-code files
    if (!parsedData) {
      parsedData = await parseFileClientSideFallback(file);
    }

    if (parsedData && accountingJob === bambuAccountingJob) {
      applyParsedPreflightData(file.name, parsedData, appState);
    }
  } catch (err) {
    console.error('Failed to parse preflight file', err);
    showToast('Ошибка анализа файла', err.message || 'Не удалось извлечь метаданные слайсера', 'error');
  } finally {
    if (loadingEl) loadingEl.classList.add('hidden');
    if (idleContent) idleContent.classList.remove('hidden');
  }
}

/**
 * Robust Client-Side G-code Header Parser Fallback (No fake data)
 */
async function parseFileClientSideFallback(file) {
  const filename = file.name;

  if (filename.toLowerCase().endsWith('.3mf') || filename.includes('.gcode.3mf')) {
    return null;
  }

  let text = '';
  try {
    const slice = file.slice(0, 200000);
    text = await slice.text();
  } catch (e) {
    console.warn('Could not read file slice', e);
    return null;
  }

  // Slicer name
  const slicerMatch = text.match(/(?:generated by|Slicer:)\s*([^\r\n;]+)/i);
  const slicerName = slicerMatch ? slicerMatch[1].trim() : 'G-code';

  // Layer height
  const layerMatch = text.match(/(?:layer_height|layer height)\s*=\s*([0-9.]+)/i);
  const layerHeight = layerMatch ? parseFloat(layerMatch[1]) : 0.20;

  // Estimated time
  const timeMatch = text.match(/(?:estimated printing time \(normal mode\)|estimated printing time|time)\s*=\s*([^\r\n;]+)/i);
  let hours = 0;
  if (timeMatch) {
    const tStr = timeMatch[1].trim();
    const hMatch = tStr.match(/(\d+)\s*h/);
    const mMatch = tStr.match(/(\d+)\s*m/);
    if (hMatch || mMatch) {
      const h = parseInt(hMatch ? hMatch[1] : '0', 10);
      const m = parseInt(mMatch ? mMatch[1] : '0', 10);
      hours = parseFloat((h + (m / 60)).toFixed(1));
    }
  }

  // Filament weights
  const filMatch = text.match(/filament used \[g\]\s*=\s*([0-9., ]+)/i);
  let totalGrams = 0;
  let filaments = [];

  if (filMatch) {
    const parts = filMatch[1].split(',').map(s => parseFloat(s.trim())).filter(n => !isNaN(n) && n > 0);
    if (parts.length > 1) {
      totalGrams = Math.round(parts.reduce((a, b) => a + b, 0));
      const colors = ['#10b981', '#06b6d4', '#f59e0b', '#8b5cf6', '#ef4444'];
      filaments = parts.map((w, idx) => ({
        slot_index: idx,
        tool: `T${idx}`,
        material_type: 'PLA',
        color_hex: colors[idx % colors.length],
        used_grams: Math.round(w)
      }));
    } else if (parts.length === 1) {
      totalGrams = Math.round(parts[0]);
    }
  }

  // Thumbnail extraction
  let thumbnailBase64 = null;
  const thumbMatch = text.match(/;\s*thumbnail begin[^\r\n]*\r?\n([\s\S]*?);\s*thumbnail end/i);
  if (thumbMatch) {
    const rawB64 = thumbMatch[1].replace(/[;\s]/g, '');
    if (rawB64.length > 40) {
      thumbnailBase64 = `data:image/png;base64,${rawB64}`;
    }
  }

  return {
    filename,
    slicer_name: slicerName,
    layer_height: layerHeight,
    print_duration_hours: hours,
    total_weight_grams: totalGrams,
    thumbnail_base64: thumbnailBase64,
    filaments: filaments
  };
}

/**
 * Applies parsed metadata to interactive 3MF preview card, modal inputs, and multi-material slots
 */
export function applyParsedPreflightData(filename, data, appState, fromPrinter = false) {
  currentPreflightData = data;

  const slicerTitle = data.slicer_name || (data.slicer ? `${data.slicer} ${data.slicer_version || ''}`.trim() : 'OrcaSlicer 2.1');
  if (currentPreflightData) currentPreflightData.slicer_name = slicerTitle;

  const cleanName = (data.filename || filename || '3D_Model.3mf').replace(/\.(gcode|3mf|gcode\.3mf)$/i, '');

  let hoursVal = 0;
  if (data.print_time_seconds) {
    hoursVal = Number((data.print_time_seconds / 3600).toFixed(4));
  } else if (data.print_duration_hours !== undefined) {
    hoursVal = Number(data.print_duration_hours);
  }

  const gramsVal = Number(data.total_filament_grams ?? data.total_weight_grams ?? data.weight_used_grams ?? 0);
  const printerProfile = data.printer_model || data.printer_profile;

  // Update Modal inputs if present
  const titleInput = document.getElementById('modal-job-title');
  if (titleInput) titleInput.value = cleanName;

  const hoursInput = document.getElementById('modal-job-hours');
  if (hoursInput) hoursInput.value = hoursVal;

  const gramsInput = document.getElementById('modal-job-grams');
  if (gramsInput) gramsInput.value = gramsVal;

  const matchedPrinters = printerProfile
    ? (appState.printers || []).filter(printer => {
      const profileKey = normalizePrinterModel(printerProfile);
      const modelKey = normalizePrinterModel(printer.model);
      return modelKey && (profileKey.includes(modelKey) || modelKey.includes(profileKey));
    })
    : [];
  if (matchedPrinters.length === 1) {
    for (const id of ['job-printer-select', 'modal-job-printer']) {
      const select = document.getElementById(id);
      if (select) select.value = String(matchedPrinters[0].id);
    }
  }
  if (bambuAccountingJob) document.getElementById('job-printer-select').value = bambuAccountingJob.printer_id;

  // Update Page inputs if present
  const pageTitleInput = document.getElementById('job-title');
  if (pageTitleInput) pageTitleInput.value = cleanName;

  const pageHoursInput = document.getElementById('job-hours');
  if (pageHoursInput) pageHoursInput.value = hoursVal;

  const pageGramsInput = document.getElementById('job-grams');
  if (pageGramsInput) pageGramsInput.value = gramsVal;

  // Multi-material slots setup (AMS / MMU / CFS)
  const rawSlots = data.filaments || data.slots || data.filament_slots || [];
  const slots = rawSlots.length > 0 ? rawSlots : [
    { slot_index: 0, material_type: 'PLA', color_hex: '#10b981', used_grams: gramsVal }
  ];

  currentAllocatedSlots = slots.map((s, idx) => {
    const slotIdx = s.slot_index !== undefined ? s.slot_index : idx;
    const colorHex = s.color_hex || '#10b981';
    const matType = s.material_type || s.material || 'PLA';
    const usedGrams = Number(s.used_grams ?? s.weight_grams ?? gramsVal);

    // Auto-match warehouse spool
    const matched = bambuAccountingJob && !fromPrinter ? null : s.matched_spool_id
      ? (appState.spools || []).find(sp => sp.id == s.matched_spool_id)
      : (Object.hasOwn(s, "matched_spool_id") ? null : findBestMatchingSpool(appState.spools, colorHex, matType));

    return {
      slot_index: slotIdx,
      tool: `Slot ${slotIdx + 1} (T${slotIdx})`,
      material: matType,
      color_hex: colorHex,
      weight_grams: usedGrams,
      selected_spool_id: matched ? matched.id : null
    };
  }).filter(slot => slot.weight_grams > 0);

  // Render Interactive 3MF Preview Card in Ops view
  renderInteractive3MFCard(cleanName, slicerTitle, hoursVal, gramsVal, data.layer_height || 0.20, data.thumbnail_base64, appState);

  // Render modal preview container if in modal
  renderModalPreview(filename, slicerTitle, data.layer_height || 0.20, data.thumbnail_base64, appState);

  recalcModalLivePreview(appState);
  recalculateCostLive(appState);

  const printerMessage = printerProfile
    ? `Профиль ${printerProfile}${matchedPrinters.length === 1
      ? ` сопоставлен с ${matchedPrinters[0].name}`
      : ' найден, выберите физический принтер вручную'}`
    : 'профиль принтера не указан';
  showToast(
    'Файл 3MF/Gcode проанализирован',
    `${escapeHtml(slicerTitle)}: ${cleanName} (${gramsVal}г, ${hoursVal}ч). ${printerMessage}.`,
    'success'
  );
  if (window.lucide) window.lucide.createIcons();
}

function normalizePrinterModel(value) {
  return String(value || '').toLowerCase().replace(/\blab\b/g, '').replace(/[^a-z0-9]/g, '');
}

/**
 * Renders the dedicated interactive 3MF preview card with slot binding and 1-click deduction
 */
export function renderInteractive3MFCard(title, slicerTitle, hours, grams, layerHeight, thumbnailBase64, appState) {
  const cardContainer = document.getElementById('ops-3mf-preview-card');
  if (!cardContainer) return;

  cardContainer.classList.remove('hidden');

  let thumbHtml = '';
  if (thumbnailBase64) {
    const b64 = safeImage(thumbnailBase64.startsWith('data:image') ? thumbnailBase64 : `data:image/png;base64,${thumbnailBase64}`);
    thumbHtml = `<img src="${b64}" alt="3MF Preview" class="w-full h-full object-contain">`;
  } else {
    thumbHtml = `<div class="text-[var(--text-muted)] flex items-center justify-center h-full"><i data-lucide="box" class="w-8 h-8 text-cyan-500"></i></div>`;
  }

  // Render slots layout with warehouse spool binding dropdown
  const slotsHtml = currentAllocatedSlots.map((slot, idx) => {
    const selectedSpool = (appState.spools || []).find(s => s.id == slot.selected_spool_id);
    const rem = selectedSpool ? Math.round(selectedSpool.weight_remaining !== undefined ? selectedSpool.weight_remaining : (selectedSpool.weight_netto || 1000)) : null;
    const balanceAfter = rem !== null ? rem - slot.weight_grams : null;
    const isShortage = balanceAfter !== null && balanceAfter < 0;

    const spoolOptions = (appState.spools || []).filter(s => !s.is_archived).map(s => {
      const sRem = Math.round(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000));
      const isSelected = s.id == slot.selected_spool_id ? 'selected' : '';
      return `<option value="${s.id}" ${isSelected}>${escapeHtml(s.brand)} ${escapeHtml(s.material)} • ${escapeHtml(s.color_name)} (Остаток: ${sRem}г)</option>`;
    }).join('');

    return `
      <div class="studio-slot mmu-slot-item ${isShortage ? 'studio-slot-shortage' : rem !== null ? 'studio-slot-ready' : 'studio-slot-unassigned'}">
        <div class="studio-slot-material">
          <span class="studio-slot-index font-mono">${escapeHtml(slot.tool)}</span>
          <span class="studio-slot-color mmu-color-dot" style="background-color: ${safeColor(slot.color_hex)}; color: ${safeColor(slot.color_hex)};"></span>
          <span class="studio-slot-material-copy"><strong>${escapeHtml(slot.material)}</strong><small class="font-mono">${slot.weight_grams} г на печать</small></span>
        </div>
        <div class="studio-slot-allocation">
          <select onchange="window.handleSlotSpoolChange(${idx}, this.value)" class="studio-slot-select custom-select-arrow" aria-label="Катушка для ${escapeHtml(slot.tool)}">
            <option value="">Выберите катушку со склада</option>${spoolOptions}
          </select>
          ${rem !== null ? `
            <span class="studio-slot-balance font-mono ${isShortage ? 'studio-slot-balance-shortage' : ''}">
              ${isShortage ? `Не хватает ${Math.abs(balanceAfter)} г` : `${rem} г <span>→</span> <strong>${balanceAfter} г</strong>`}
            </span>
          ` : '<span class="studio-slot-balance studio-slot-balance-empty">Требуется привязка</span>'}
        </div>
      </div>
    `;
  }).join('');

  cardContainer.innerHTML = `
    <section class="studio-preview spotlight-card shadow-card-lift" aria-label="Предпросмотр задания на печать">
      <header class="studio-preview-header">
        <div class="studio-preview-model">
          <div class="studio-preview-thumbnail model-thumbnail-box">${thumbHtml}</div>
          <div class="studio-preview-heading min-w-0">
            <span class="studio-preview-eyebrow">Расчёт слайсера · готово к проверке</span>
            <h3 class="studio-preview-title text-[var(--text-main)]" title="${escapeHtml(title)}">${escapeHtml(title)}</h3>
            <span class="studio-preview-slicer">${escapeHtml(slicerTitle)}</span>
          </div>
        </div>
        <button onclick="window.clear3MFPreview()" class="studio-preview-close btn-spring" title="Очистить предпросмотр" aria-label="Очистить предпросмотр">
          <i data-lucide="x" class="w-4 h-4"></i>
        </button>
      </header>

      <div class="studio-preview-metrics">
        <div class="studio-preview-metric"><i data-lucide="clock"></i><span><small>Длительность</small><strong>${hours} ч</strong></span></div>
        <div class="studio-preview-metric"><i data-lucide="scale"></i><span><small>Расход</small><strong>${grams} г</strong></span></div>
        <div class="studio-preview-metric"><i data-lucide="layers"></i><span><small>Высота слоя</small><strong>${layerHeight.toFixed(2)} мм</strong></span></div>
      </div>

      ${(grams === 0 || currentPreflightData?.consumption_unknown) ? `
        <div class="studio-preview-warning">
          <i data-lucide="alert-triangle"></i>
          <span><strong>Расход не определён.</strong> Укажите вес в слотах вручную перед списанием.</span>
        </div>
      ` : ''}

      <div class="studio-slot-section">
        <div class="studio-slot-header">
          <div><span class="studio-slot-eyebrow">Материалы задания</span><h4>Сопоставление со складом</h4></div>
          <span class="studio-slot-count font-mono">${currentAllocatedSlots.length} ${currentAllocatedSlots.length === 1 ? 'слот' : 'слота'}</span>
        </div>
        <div class="studio-slot-list">${slotsHtml}</div>
      </div>

      <footer class="studio-preview-footer">
        <div class="studio-preview-footer-copy"><i data-lucide="link-2"></i><span>Остатки обновятся по выбранным катушкам</span></div>
        <button onclick="window.quickSpend3mfSlots()" class="studio-preview-submit btn-spring">
          <i data-lucide="check-circle"></i><span>Подтвердить списание</span>
        </button>
      </footer>
      <p id="ops-ams-binding-status" class="text-xs text-[var(--text-muted)] mt-2" role="status" aria-live="polite" tabindex="-1"></p>
    </section>
  `;

  if (window.lucide) window.lucide.createIcons();
}

async function getApiErrorMessage(response) {
  try {
    const body = await response.json();
    const detail = body.detail;
    if (Array.isArray(detail)) return detail.map(item => item.msg || JSON.stringify(item)).join('; ');
    if (typeof detail === 'string') return detail;
  } catch (error) {
    // Use the status code if the server response is not JSON.
  }
  return `HTTP ${response.status}`;
}

/**
 * Fast 1-click execution: deducts grams from allocated warehouse spools and creates a print job record
 */
export async function quickSpend3mfSlots(appState, onUpdate) {
  return mutation('log-job', async()=>{
    if(!currentAllocatedSlots.length){showToast('Нет данных','Сначала загрузите файл.','warning');return;}
    const allocations=currentAllocatedSlots.map(s=>({spool_id:Number(s.selected_spool_id),slot_index:s.slot_index,grams_used:s.weight_grams}));
    if(allocations.some(a=>!a.spool_id || a.grams_used<=0)){showToast('Проверьте катушки','Назначьте доступную катушку каждому слоту.','warning');return;}
    const printerId = Number(document.getElementById('job-printer-select').value);
    const submitButton = document.querySelector('.studio-preview-submit');
    const status = document.getElementById('ops-ams-binding-status');
    const oldDisabled = submitButton?.disabled;
    if (submitButton) { submitButton.disabled = true; submitButton.setAttribute('aria-busy', 'true'); }
    if (status) { status.setAttribute('role', 'status'); status.textContent = 'Проверка привязки катушек AMS…'; }
    const payload={printer_id:printerId,
      job_name:document.getElementById('job-title').value || currentPreflightData?.filename || 'Печать',
      print_duration_hours:Number(document.getElementById('job-hours').value),
      weight_used_grams:allocations.reduce((sum,a)=>sum+a.grams_used,0),
      slicer_name:currentPreflightData?.slicer_name || null,layer_height:currentPreflightData?.layer_height || null,
      spool_allocations:allocations};
    try{
      const requestPayload = await preparePrintJobRequest(payload, appState || window.__APP_STATE__);
      await postPrintJobRequest(requestPayload, bambuAccountingJob?.id);
      clear3MFPreview();clearModalFile(appState);
      if(onUpdate)await onUpdate();
      showToast('Расход сохранён','Остатки и наработка обновлены.','success');
    }catch(error){
      if (status) { status.setAttribute('role', 'alert'); status.textContent = error.message; status.focus(); }
      showToast('Расход не сохранён',error.message,'error');
    } finally {
      if (submitButton) { submitButton.disabled = oldDisabled; submitButton.removeAttribute('aria-busy'); }
    }
  });
}

export async function resolvePrintJobAllocations(allocations, printerId, appState, getJson = apiJson) {
  if (allocations.every(allocation => allocation.slot_index == null)) {
    return Promise.all(allocations.map(async allocation => {
      const catalogId = Number(allocation.spool_id);
      if (!Number.isSafeInteger(catalogId) || catalogId <= 0) {
        throw new Error('Выберите катушку для задания.');
      }
      const physical = await getJson(`/api/v1/spools/physical?spool_id=${catalogId}&include_archived=true`);
      if (!physical.length) return allocation;
      const matches = physical.filter(item => Number(item.ams_binding?.printer_id) === Number(printerId));
      if (matches.length !== 1) {
        throw new Error(matches.length
          ? 'Материал привязан к нескольким слотам AMS. Укажите конкретный слот через файл 3MF.'
          : 'Для этого материала нет активной привязки AMS на выбранном принтере.');
      }
      const { id, ams_binding: binding } = matches[0];
      const address = [binding.unit_id, binding.tray_id];
      if (!Number.isSafeInteger(Number(id)) || Number(id) <= 0
          || address.some(value => value == null || !Number.isSafeInteger(Number(value)) || Number(value) < 0)) {
        throw new Error('Привязка AMS неполная. Обновите телеметрию и повторите.');
      }
      return { ...allocation, physical_spool_id: Number(id), unit_id: Number(address[0]), tray_id: Number(address[1]) };
    }));
  }
  const printer = (appState?.printers || []).find(item => String(item.id) === String(printerId));
  const isBambu = printer && (['bambu_local', 'bambu', 'bambu_cloud'].includes(String(printer.connection_type || '').toLowerCase()) || /bambu|p1s|x1c/i.test(`${printer.name || ''} ${printer.model || ''}`));
  if (!isBambu) return allocations;

  const [ams, sync] = await Promise.all([
    getJson(`/api/v1/printers/${printerId}/bambu/ams`),
    getJson(`/api/v1/printers/${printerId}/bambu/ams/sync`)
  ]);
  const trays = ams?.trays || ams?.ams_trays || [];
  const physicalSpools = sync?.available_physical_spools || [];
  return allocations.map(allocation => {
    const catalogId = Number(allocation.spool_id);
    const hasPhysicalRecords = physicalSpools.some(item => Number(item.spool_id) === catalogId);
    if (!hasPhysicalRecords) return allocation;

    const slotMatches = trays.filter(item => Number(item.tray_id ?? item.id) === Number(allocation.slot_index));
    const tray = slotMatches.length === 1 ? slotMatches[0] : null;
    if (!tray || Number(tray.assigned_spool_id) !== catalogId || !tray.physical_spool_id || tray.unit_id == null || tray.tray_id == null) {
      throw new Error(`Слот ${Number(allocation.slot_index) + 1}: нет подтверждённой привязки физической катушки к выбранному материалу. Проверьте привязку AMS и повторите.`);
    }
    return {
      ...allocation,
      physical_spool_id: Number(tray.physical_spool_id),
      unit_id: Number(tray.unit_id),
      tray_id: Number(tray.tray_id)
    };
  });
}

function getPrintJobIdempotencyStorage() {
  try { return globalThis.sessionStorage || null; } catch (_) { return null; }
}

function newPrintJobIdempotencyKey() {
  return globalThis.crypto?.randomUUID?.() || `job-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

function pendingPrintJobs(storage) {
  if (pendingPrintJobFallback.has(storage)) return pendingPrintJobFallback.get(storage);
  try {
    const stored = JSON.parse(storage?.getItem(PRINT_JOB_IDEMPOTENCY_STORAGE_KEY) || 'null');
    if (Array.isArray(stored)) return stored;
    return stored?.fingerprint && stored.key ? [stored] : [];
  } catch (_) {
    return [];
  }
}

function savePendingPrintJobs(entries, storage) {
  if (storage) {
    try {
      if (entries.length) storage.setItem(PRINT_JOB_IDEMPOTENCY_STORAGE_KEY, JSON.stringify(entries));
      else storage.removeItem(PRINT_JOB_IDEMPOTENCY_STORAGE_KEY);
      pendingPrintJobFallback.delete(storage);
      return;
    } catch (_) { /* Retain retries for this page if session storage is unavailable. */ }
  }
  pendingPrintJobFallback.set(storage, entries);
}

function storePrintJobRequest(payload, fingerprint, storage) {
  const entries = pendingPrintJobs(storage);
  const pending = entries.find(entry => entry.fingerprint === fingerprint);
  if (pending?.payload && pending.payload.idempotency_key === pending.key) return pending.payload;
  const key = pending?.key || newPrintJobIdempotencyKey();
  const request = { ...payload, idempotency_key: key };
  savePendingPrintJobs([
    ...entries.filter(entry => entry.fingerprint !== fingerprint),
    { fingerprint, key, payload: request }
  ], storage);
  return request;
}

export function withPrintJobIdempotencyKey(payload, storage = getPrintJobIdempotencyStorage()) {
  return storePrintJobRequest(payload, JSON.stringify(payload), storage);
}

export async function preparePrintJobRequest(payload, appState, getJson = apiJson, storage = getPrintJobIdempotencyStorage()) {
  const fingerprint = JSON.stringify(payload);
  const pending = pendingPrintJobs(storage).find(entry => entry.fingerprint === fingerprint);
  if (pending?.payload && pending.payload.idempotency_key === pending.key) return pending.payload;
  const spool_allocations = await resolvePrintJobAllocations(payload.spool_allocations, payload.printer_id, appState, getJson);
  return storePrintJobRequest({ ...payload, spool_allocations }, fingerprint, storage);
}

export function clearPrintJobIdempotencyKey(idempotencyKey, storage = getPrintJobIdempotencyStorage()) {
  const entries = pendingPrintJobs(storage);
  savePendingPrintJobs(entries.filter(entry => entry.key !== idempotencyKey), storage);
}

async function postPrintJobRequest(payload, bambuJobId = null) {
  const url = bambuJobId ? `/api/v1/jobs?bambu_job_id=${encodeURIComponent(bambuJobId)}` : '/api/v1/jobs';
  const response = await fetch(url, {
    ...jsonRequest('POST', payload), signal: AbortSignal.timeout(15000)
  });
  if (!response.ok) {
    // A definitive validation failure means the job did not commit.
    if (response.status === 422) clearPrintJobIdempotencyKey(payload.idempotency_key);
    throw new Error(await getApiErrorMessage(response));
  }
  await response.json();
  clearPrintJobIdempotencyKey(payload.idempotency_key);
}

/**
 * Clears the 3MF preview card
 */
export function clear3MFPreview() {
  bambuAccountingJob = null;
  const target = document.getElementById('bambu-accounting-target');
  if (target) target.hidden = true;
  currentPreflightData = null;
  currentAllocatedSlots = [];
  const card = document.getElementById('ops-3mf-preview-card');
  if (card) {
    card.classList.add('hidden');
    card.innerHTML = '';
  }
}

function renderModalPreview(filename, slicerTitle, layerHeight, thumbnailBase64, appState) {
  const previewContainer = document.getElementById('modal-model-preview-container');
  if (!previewContainer) return;

  previewContainer.classList.remove('hidden');

  const filenameEl = document.getElementById('modal-preview-filename');
  if (filenameEl) filenameEl.textContent = filename;

  const slicerBadge = document.getElementById('modal-preview-slicer-badge');
  if (slicerBadge) slicerBadge.textContent = slicerTitle;

  const layerBadge = document.getElementById('modal-preview-layer-badge');
  if (layerBadge) layerBadge.textContent = `${layerHeight.toFixed(2)} мм`;

  const printerProfileBadge = document.getElementById('modal-preview-printer-profile-badge');
  if (printerProfileBadge) {
    const profile = currentPreflightData?.printer_model || currentPreflightData?.printer_profile;
    printerProfileBadge.textContent = profile || '';
    printerProfileBadge.classList.toggle('hidden', !profile);
    printerProfileBadge.title = profile
      ? 'Профиль машины внутри проекта; это не подтверждает наличие или подключение физического принтера.'
      : '';
  }

  const thumbImg = document.getElementById('modal-preview-thumbnail');
  const thumbPlaceholder = document.getElementById('modal-preview-thumb-placeholder');

  if (thumbnailBase64 && thumbImg && thumbPlaceholder) {
    const b64 = safeImage(thumbnailBase64.startsWith('data:image') ? thumbnailBase64 : `data:image/png;base64,${thumbnailBase64}`);
    thumbImg.src = b64;
    thumbImg.classList.remove('hidden');
    thumbPlaceholder.classList.add('hidden');
  } else if (thumbImg && thumbPlaceholder) {
    thumbImg.classList.add('hidden');
    thumbPlaceholder.classList.remove('hidden');
  }

  // Render multi-material container in modal if multiple slots
  const multiContainer = document.getElementById('modal-multimaterial-container');
  const singleSpoolContainer = document.getElementById('modal-single-spool-container');
  const slotsListEl = document.getElementById('modal-multimaterial-slots');
  const countBadge = document.getElementById('modal-multimaterial-slots-count');

  if (currentAllocatedSlots.length > 0 && multiContainer && slotsListEl) {
    multiContainer.classList.remove('hidden');
    if (singleSpoolContainer) singleSpoolContainer.classList.add('hidden');
    if (countBadge) countBadge.textContent = `${currentAllocatedSlots.length} слота`;

    slotsListEl.innerHTML = currentAllocatedSlots.map((slot, idx) => {
      const spoolOptions = (appState.spools || []).filter(s => !s.is_archived).map(s => {
        const rem = Math.round(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000));
        const isSelected = s.id == slot.selected_spool_id ? 'selected' : '';
        return `<option value="${s.id}" ${isSelected}>${escapeHtml(s.brand)} ${escapeHtml(s.material)} [${escapeHtml(s.color_name)}] (${rem}г)</option>`;
      }).join('');

      return `
        <div class="mmu-slot-item flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
          <div class="flex items-center gap-2.5 shrink-0">
            <span class="font-mono text-xs font-bold text-cyan-500 bg-[var(--bg-elevated)] px-2 py-0.5 rounded border border-[var(--border-color)]">${escapeHtml(slot.tool)}</span>
            <div class="mmu-color-dot" style="background-color: ${safeColor(slot.color_hex)}; color: ${safeColor(slot.color_hex)};"></div>
            <div>
              <div class="text-xs font-medium text-[var(--text-main)] flex items-center gap-1.5">
                <span>${escapeHtml(slot.material)}</span>
                <span class="text-[var(--text-muted)] font-mono">•</span>
                <span class="font-mono text-cyan-500 font-semibold">${slot.weight_grams} г</span>
              </div>
            </div>
          </div>

          <div class="flex-1 max-w-sm">
            <select onchange="window.handleSlotSpoolChange(${idx}, this.value)" class="custom-select-arrow w-full bg-[var(--bg-card)] border border-[var(--border-color)] rounded-lg px-2.5 py-1 text-xs text-[var(--text-main)] focus:outline-none focus:border-cyan-500 font-mono">
              <option value="">Выберите подходящую катушку</option>${spoolOptions}
            </select>
          </div>
        </div>
      `;
    }).join('');
  } else {
    if (multiContainer) multiContainer.classList.add('hidden');
    if (singleSpoolContainer) singleSpoolContainer.classList.remove('hidden');
  }
}

export function handleSlotSpoolChange(slotIdx, spoolId, appState) {
  const state = appState || window.__APP_STATE__;
  if (currentAllocatedSlots[slotIdx]) {
    currentAllocatedSlots[slotIdx].selected_spool_id = parseInt(spoolId, 10);
    recalcModalLivePreview(state);
    recalculateCostLive(state);
  }
}

export function clearModalFile(appState) {
  currentPreflightData = null;
  currentAllocatedSlots = [];

  const previewContainer = document.getElementById('modal-model-preview-container');
  if (previewContainer) previewContainer.classList.add('hidden');

  const printerProfileBadge = document.getElementById('modal-preview-printer-profile-badge');
  if (printerProfileBadge) {
    printerProfileBadge.textContent = '';
    printerProfileBadge.classList.add('hidden');
  }

  const multiContainer = document.getElementById('modal-multimaterial-container');
  if (multiContainer) multiContainer.classList.add('hidden');

  const singleSpoolContainer = document.getElementById('modal-single-spool-container');
  if (singleSpoolContainer) singleSpoolContainer.classList.remove('hidden');

  const fileInput = document.getElementById('modal-file-input');
  if (fileInput) fileInput.value = '';

  recalcModalLivePreview(appState);
}

/**
 * Recalculates cost breakdown and updates the Live Impact Preview in the Ops tab.
 */
export function recalculateCostLive(appState) {
  const state = appState || window.__APP_STATE__;
  if (!state) return;

  const spoolSelect = document.getElementById('job-spool-select');
  const printerSelect = document.getElementById('job-printer-select');
  if (!spoolSelect || !printerSelect) return;

  const spoolId = spoolSelect.value;
  const printerId = printerSelect.value;
  const hours = parseFloat(document.getElementById('job-hours')?.value) || 0;
  const grams = parseFloat(document.getElementById('job-grams')?.value) || 0;
  const rateKwh = parseFloat(document.getElementById('rate-kwh')?.value) || 6.5;
  const rateWear = parseFloat(document.getElementById('rate-wear')?.value) || 25.0;

  const spool = (state.spools || []).find(s => s.id == spoolId) || state.spools[0];
  const printer = (state.printers || []).find(p => p.id == printerId) || state.printers[0];

  if (!spool || !printer) return;

  const remaining = spool.weight_remaining !== undefined ? spool.weight_remaining : (spool.weight_netto || 1000);
  const isSufficient = remaining >= grams;
  const newRemaining = Math.max(0, remaining - grams);

  const spoolDiffEl = document.getElementById('preview-spool-diff');
  const statusEl = document.getElementById('preview-sufficiency-status');
  const warningBox = document.getElementById('insufficient-filament-warning');
  const submitBtn = document.getElementById('submit-print-job-btn');

  if (spoolDiffEl) {
    spoolDiffEl.textContent = `${Math.round(remaining)}г → ${Math.round(newRemaining)}г (-${Math.round(grams)}г)`;
  }

  if (isSufficient) {
    if (statusEl) {
      statusEl.textContent = 'OK (Достаточно)';
      statusEl.className = 'text-[11px] font-mono text-emerald-600 dark:text-emerald-400';
    }
    if (warningBox) warningBox.classList.add('hidden');
    if (submitBtn) submitBtn.removeAttribute('disabled');
  } else {
    const shortfall = Math.round(grams - remaining);
    if (statusEl) {
      statusEl.textContent = `ДЕФИЦИТ (-${shortfall}г)`;
      statusEl.className = 'text-[11px] font-mono text-rose-500 font-bold';
    }
    const msgEl = document.getElementById('insufficient-filament-msg');
    if (msgEl) {
      msgEl.textContent = `Недостаточно пластика! В катушке только ${Math.round(remaining)}г (дефицит: ${shortfall}г).`;
    }
    if (warningBox) warningBox.classList.remove('hidden');
    if (submitBtn) submitBtn.setAttribute('disabled', 'true');
  }

  const currentHours = printer.total_print_hours || 0;
  const newHours = (currentHours + hours).toFixed(1);
  const printerDiffEl = document.getElementById('preview-printer-diff');
  if (printerDiffEl) {
    printerDiffEl.textContent = `${currentHours.toFixed(1)}ч → ${newHours}ч (+${hours.toFixed(1)}ч)`;
  }

  scheduleCostEstimate(false, state);
}

/**
 * Recalculates live impact in the Modal Log Job dialog
 */
export function recalcModalLivePreview(appState) {
  const state = appState || window.__APP_STATE__;
  if (!state) return;

  const printerSelect = document.getElementById('modal-job-printer');
  const spoolSelect = document.getElementById('modal-job-spool');
  if (!printerSelect || !spoolSelect) return;

  const printerId = printerSelect.value;
  const printer = (state.printers || []).find(p => p.id == printerId) || state.printers[0];
  const hours = parseFloat(document.getElementById('modal-job-hours')?.value) || 0;
  const grams = parseFloat(document.getElementById('modal-job-grams')?.value) || 0;

  const printerDiffEl = document.getElementById('modal-preview-printer-diff');
  if (printer && printerDiffEl) {
    const curH = printer.total_print_hours || 0;
    printerDiffEl.textContent = `${curH.toFixed(1)}ч → ${(curH + hours).toFixed(1)}ч (+${hours.toFixed(1)}ч)`;
  }

  const spoolDiffEl = document.getElementById('modal-preview-spool-diff');
  const warningBox = document.getElementById('modal-insufficient-warning');
  const submitBtn = document.getElementById('modal-submit-btn');

  const allocations = selectedAllocations(true);
  const usage = new Map();
  for (const item of allocations) usage.set(item.spool_id, (usage.get(item.spool_id)||0)+item.grams_used);
  const sufficient = allocations.length > 0 && allocations.every(a => a.spool_id && a.grams_used > 0) && [...usage].every(([id, weight]) => (state.spools.find(s=>s.id==id)?.weight_remaining ?? -1) >= weight);
  if (warningBox) warningBox.classList.toggle('hidden', sufficient);
  if (submitBtn) submitBtn.disabled = !sufficient;
  if (spoolDiffEl) spoolDiffEl.textContent = sufficient ? 'Расход: '+grams+' г · '+allocations.length+' кат.' : 'Проверьте катушки и доступный остаток';
  scheduleCostEstimate(true, state);
}

/**
 * Submits Job Record from form
 */
export async function submitJobRecord(title, printerId, spoolId, hours, grams, wearRate, appState, onBatchSync, fromOps = false) {
    return mutation('log-job', async () => {
      const allocations = currentAllocatedSlots.length ? currentAllocatedSlots.map(s=>({spool_id:Number(s.selected_spool_id),slot_index:s.slot_index,grams_used:s.weight_grams})) : [{spool_id:Number(spoolId),grams_used:grams}];
      const payload = {printer_id:Number(printerId), job_name:title, print_duration_hours:hours,
        weight_used_grams:allocations.reduce((sum,a)=>sum+a.grams_used,0),
        slicer_name:currentPreflightData?.slicer_name || null, layer_height:currentPreflightData?.layer_height || null,
        spool_allocations:allocations};
      try {
        const requestPayload = await preparePrintJobRequest(payload, appState || window.__APP_STATE__);
        await postPrintJobRequest(requestPayload, fromOps ? bambuAccountingJob?.id : null);
        clearModalFile(appState); clear3MFPreview(); closeModalWithAnimation('modal-log-job');
        showToast('Печать сохранена', 'Остатки, наработка и стоимость обновлены.', 'success');
        if (onBatchSync) await onBatchSync();
        return true;
      } catch (error) {showToast('Задание не сохранено', error.message,'error');return false;}
    });
  }

/**
 * Renders the recent print jobs history table
 */
export function renderJobsTable(appState) {
  const tbody = document.getElementById('jobs-table-body');
  const countBadge = document.getElementById('jobs-count-badge');
  if (!tbody) return;

  const jobsList = appState.jobs || [];
  if (countBadge) countBadge.textContent = `${jobsList.length} записей`;

  tbody.innerHTML = jobsList.map(job => {
    const bambuStatus = new Map([
      ['bambu_printing', 'Печать'],
      ['bambu_paused', 'Пауза'],
      ['bambu_pending', 'Завершено · расход на уточнении'],
      ['bambu_failed', 'Ошибка · расход на уточнении']
    ]).get(job.status);
    const printer = (appState.printers || []).find(p => p.id === job.printer_id);
    const spool = (appState.spools || []).find(s => s.id === job.spool_id);
    const printerName = printer ? printer.name : `Принтер #${job.printer_id}`;
    const spoolName = spool ? `${spool.brand} ${spool.material}` : `Катушка #${job.spool_id}`;
    const spoolColor = spool ? spool.color_hex : '#10b981';

    return `
      <tr class="studio-job-row job-row hover:bg-[var(--bg-card-hover)] transition-colors" data-job-id="${job.id ?? ''}">
        <td class="job-cell job-cell-title">
          ${bambuStatus ? '' : '<span class="job-status-mark" aria-hidden="true"><i data-lucide="check"></i></span>'}
          <span class="job-title text-[var(--text-main)]" title="${escapeHtml(job.job_name)}">${escapeHtml(job.job_name)}</span>
        </td>
        <td class="job-cell job-cell-printer"><i data-lucide="printer"></i><span title="${escapeHtml(printerName)}">${escapeHtml(printerName)}</span></td>
        <td class="job-cell job-cell-profile">
          <span class="job-slicer">${escapeHtml(job.slicer_name ? job.slicer_name.split(' ')[0] : 'Не указан')}</span>
          ${job.layer_height ? `<span class="job-layer font-mono">${job.layer_height} мм</span>` : ''}
        </td>
        <td class="job-cell job-cell-material">
          <span class="job-material-color" style="background-color: ${safeColor(spoolColor)}"></span>
          <span class="job-material-name" title="${escapeHtml(spoolName)}">${bambuStatus ? '—' : escapeHtml(spoolName)}</span>
        </td>
        <td class="job-cell job-cell-number job-duration">${bambuStatus ? '—' : `<strong>${job.print_duration_hours}</strong><span>ч</span>`}</td>
        <td class="job-cell job-cell-number job-weight">${bambuStatus ? '—' : `<strong>${job.weight_used_grams}</strong><span>г</span>`}</td>
        <td class="job-cell job-cell-number job-cost">${bambuStatus ? '—' : escapeHtml(new Intl.NumberFormat('ru-RU',{style:'currency',currency:job.currency || 'RUB'}).format(job.cost_total || 0))}</td>
        <td class="job-cell job-cell-state"><span class="job-status ${bambuStatus ? '' : 'job-status-done'}"><span></span>${bambuStatus || 'Завершено'}</span>
          ${job.status === 'bambu_pending' ? `<button type="button" class="secondary-button" data-account-bambu="${Number(job.id)}">Учесть расход</button>` : ''}
        </td>
      </tr>
    `;
  }).join('');
  for (const button of tbody.querySelectorAll('[data-account-bambu]')) {
    button.onclick = async () => {
      clear3MFPreview();
      const job = jobsList.find(row => row.id === Number(button.dataset.accountBambu));
      if (!job) return;
      bambuAccountingJob = job;
      document.getElementById('bambu-accounting-target').hidden = false;
      document.getElementById('bambu-accounting-name').textContent = `Учёт расхода: ${job.job_name}`;
      document.getElementById('bambu-accounting-cancel').onclick = clear3MFPreview;
      document.getElementById('job-title').value = job.job_name;
      document.getElementById('job-printer-select').value = job.printer_id;
      document.getElementById('job-hours').value = '';
      document.getElementById('job-grams').value = '';
      const fileInput = document.getElementById('ops-file-input');
      fileInput.value = '';
      document.getElementById('bambu-accounting-name').textContent = `Читаем файл с принтера: ${job.job_name}`;
      try {
        const data = await apiJson(`/api/v1/jobs/${job.id}/bambu-preflight`);
        if (bambuAccountingJob !== job || currentPreflightData) return;
        applyParsedPreflightData(job.job_name, data, appState, true);
        document.getElementById('bambu-accounting-name').textContent = `Проверьте расход и назначьте катушки: ${job.job_name}`;
      } catch (error) {
        if (bambuAccountingJob !== job) return;
        document.getElementById('bambu-accounting-name').textContent = `Загрузите нарезанный файл или введите расход: ${job.job_name}`;
        showToast('Файл с принтера недоступен', error.message, 'warning');
      }
      document.getElementById('bambu-accounting-target').scrollIntoView({block: 'nearest'});
    };
  }
  if (window.lucide) window.lucide.createIcons();
}

const estimateTimers = new Map();
const estimateVersions = new Map();
function selectedAllocations(modal) {
  if (currentAllocatedSlots.length) return currentAllocatedSlots.map(s=>({spool_id:Number(s.selected_spool_id),grams_used:s.weight_grams}));
  const id = Number(document.getElementById(modal ? 'modal-job-spool' : 'job-spool-select')?.value);
  const grams = Number(document.getElementById(modal ? 'modal-job-grams' : 'job-grams')?.value);
  return [{spool_id:id,grams_used:grams}];
}
function scheduleCostEstimate(modal, state) {
  clearTimeout(estimateTimers.get(modal));
  const version = (estimateVersions.get(modal)||0)+1;
  estimateVersions.set(modal, version);
  const total = document.getElementById(modal ? 'modal-preview-cost-total' : 'calc-cost-total');
  if(total) total.textContent = 'Расчёт…';
  estimateTimers.set(modal, setTimeout(async()=>{
    try {
      const estimate = await apiJson('/api/v1/jobs/estimate',jsonRequest('POST',{
        printer_id:Number(document.getElementById(modal?'modal-job-printer':'job-printer-select')?.value),
        print_duration_hours:Number(document.getElementById(modal?'modal-job-hours':'job-hours')?.value),
        spool_allocations:selectedAllocations(modal)}));
      if (estimateVersions.get(modal)!==version) return;
      const money = value=>new Intl.NumberFormat('ru-RU',{style:'currency',currency:estimate.currency}).format(value);
      if(total)total.textContent=money(estimate.cost_total);
      if(!modal){const wear=document.getElementById('rate-wear'),kwh=document.getElementById('rate-kwh');if(wear)wear.value=estimate.rates.machine_hourly_rate;if(kwh)kwh.value=estimate.rates.electricity_per_kwh;}
      if(!modal)for(const [id,key] of [['calc-cost-plastic','cost_filament'],['calc-cost-power','cost_electricity'],['calc-cost-wear','cost_machine']]){
        const el=document.getElementById(id);if(el)el.textContent=money(estimate[key]);
      }
    } catch(error){if(estimateVersions.get(modal)===version && total)total.textContent='Нет расчёта';}
  },250));
}
