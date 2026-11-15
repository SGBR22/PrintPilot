import { escapeHtml, safeColor, currencySymbol } from './api.js';

export function renderDashboard(appState) {
  const container = document.getElementById('dashboard-container');
  if (!container) return;

  const printers = appState.printers || [];
  const spools = (appState.spools || []).filter(s => !s.is_archived);
  const maintenance = appState.maintenance || [];
  const jobs = appState.jobs || [];

  const totalPrinters = printers.length;
  const onlinePrinters = printers.filter(p => p.is_online).length;
  const printingPrinters = printers.filter(p => p.is_online && p.current_state === 'printing').length;
  const totalHours = printers.reduce((acc, p) => acc + (parseFloat(p.total_print_hours) || 0), 0);
  const totalWeightGrams = spools.reduce((acc, s) => acc + (parseFloat(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000)) || 0), 0);
  const totalWeightKg = (totalWeightGrams / 1000).toFixed(2);
  const totalValuation = Math.round(spools.reduce((acc, s) => {
    const rem = parseFloat(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000)) || 0;
    return acc + ((rem / 1000) * (parseFloat(s.cost_per_kg) || 0));
  }, 0));
  const lowStockSpools = spools.filter(s => (s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000)) < 150);
  const overdueMaint = maintenance.filter(m => m.status === 'OVERDUE');
  const soonMaint = maintenance.filter(m => m.status === 'SOON');
  const totalMaint = maintenance.length || 1;
  const healthPercent = Math.max(0, Math.min(100, Math.round(((totalMaint - overdueMaint.length - soonMaint.length * 0.3) / totalMaint) * 100)));
  const curr = currencySymbol();
  const primaryPrinter = printers.find(p => p.is_online && p.current_state === 'printing') || printers.find(p => p.is_online) || printers[0];
  const secondaryPrinters = printers.filter(p => p !== primaryPrinter);

  const metric = (label, value, unit, detail, icon, tone = '') => `
    <article class="metric-card ${tone}">
      <div class="metric-label"><span>${label}</span><i data-lucide="${icon}"></i></div>
      <div class="metric-value">${value}<span class="metric-unit">${unit}</span></div>
      <div class="metric-detail">${detail}</div>
    </article>`;

  container.innerHTML = `
    <header class="studio-dashboard-header workshop-opening">
      <div class="workshop-opening-copy">
        <h1 class="studio-title">Обзор мастерской</h1>
        <p class="studio-subtitle">${printingPrinters ? `${printingPrinters} активных заданий` : 'Активных заданий нет'} · ${onlinePrinters} из ${totalPrinters} станков на связи</p>
      </div>
      <button onclick="window.switchTab('ops')" class="studio-action-primary workshop-opening-action">Проверить файл печати <i data-lucide="chevron-right" aria-hidden="true"></i></button>
    </header>

<nav class="workshop-shelf-track" aria-label="Быстрый переход"><button type="button" class="workshop-tile" onclick="window.switchTab('printers')">Принтеры</button><button type="button" class="workshop-tile" onclick="window.switchTab('spools')">Материалы</button><button type="button" class="workshop-tile" onclick="window.switchTab('ops')">Печать</button><button type="button" class="workshop-tile" onclick="window.switchTab('history')">История</button><button type="button" class="workshop-tile" onclick="window.switchTab('settings')">Настройки</button></nav>
    <section class="studio-command-grid">
      <div class="hero-primary">
        ${primaryPrinter ? renderHeroPrinter(primaryPrinter, maintenance) : `
          <div class="studio-empty hero-empty">
            <i data-lucide="cpu"></i><h3>Подключите первый станок</h3>
            <p>Телеметрия, прогресс печати и наработка появятся здесь.</p>
            <button onclick="window.openAddPrinterModal()" class="studio-action-primary">Добавить станок</button>
          </div>`}
      </div>
      <div class="metric-grid">
        ${metric('СТАНКИ НА СВЯЗИ', onlinePrinters, `/ ${totalPrinters}`, printingPrinters ? `${printingPrinters} печатают` : 'Парк свободен', 'cpu')}
        ${metric('НАРАБОТКА', totalHours.toFixed(1), 'ч', 'Суммарно по парку', 'clock')}
        ${metric('МАТЕРИАЛЫ', totalWeightKg, 'кг', `${spools.length} активных катушек`, 'disc', 'metric-positive')}
        ${metric('ОЦЕНКА СКЛАДА', totalValuation.toLocaleString('ru-RU'), curr, 'Остаток пластика, кг × цена за кг', 'wallet')}
        ${metric('НИЗКИЙ ОСТАТОК', lowStockSpools.length, 'кат.', lowStockSpools.length ? 'Менее 150 г' : 'Запасы в норме', 'alert-circle', lowStockSpools.length ? 'metric-warning' : '')}
        ${metric('ЗДОРОВЬЕ ТО', healthPercent, '%', overdueMaint.length ? `${overdueMaint.length} просрочено` : 'Критичных задач нет', 'shield-check', overdueMaint.length ? 'metric-warning' : 'metric-positive')}
      </div>
    </section>


    ${secondaryPrinters.length ? `
      <section class="studio-section studio-fleet-strip">
        <div class="studio-section-heading"><div><h3>Остальные станки</h3></div><button onclick="window.switchTab('printers')" class="studio-text-action">Все станки<i data-lucide="arrow-right"></i></button></div>
        <div class="studio-compact-fleet">${secondaryPrinters.map(p => renderDashboardPrinterCard(p, maintenance)).join('')}</div>
      </section>` : ''}

    <section class="studio-operations-grid">
      <article class="studio-panel studio-inventory-panel">
        <div class="studio-section-heading"><div><h3>Контроль остатков</h3></div><button onclick="window.switchTab('spools')" class="studio-text-action">Склад<i data-lucide="arrow-right"></i></button></div>
        ${lowStockSpools.length === 0 ? `
          <div class="studio-empty"><i data-lucide="check-circle-2"></i><p>Все катушки имеют запас более 150 г.</p></div>` : `
          <div class="studio-list">${lowStockSpools.slice(0, 5).map(s => {
            const rem = Math.round(s.weight_remaining !== undefined ? s.weight_remaining : (s.weight_netto || 1000));
            return `<div class="studio-list-row">
              <span class="studio-material-swatch" style="background-color:${safeColor(s.color_hex)}"></span>
              <div class="studio-list-main"><strong>${escapeHtml(s.brand)} ${escapeHtml(s.material)}</strong><span>${escapeHtml(s.color_name || 'Основной цвет')}</span></div>
              <div class="studio-list-value ${rem <= 0 ? 'metric-warning' : ''}"><strong>${rem} г</strong><span>${rem <= 0 ? 'Пустая' : 'Заканчивается'}</span></div>
              <button onclick="window.openWeighModal('${s.id}')" class="studio-action-secondary">Взвесить</button>
            </div>`;
          }).join('')}</div>`}
        <footer class="studio-panel-footer"><span>Порог предупреждения: 150 г</span><button onclick="window.openAddSpoolModal()" class="studio-text-action">+ Добавить катушку</button></footer>
      </article>

      <article class="studio-panel studio-maintenance-panel">
        <div class="studio-section-heading"><div><h3>Регламентные работы</h3></div><button onclick="window.switchTab('printers')" class="studio-text-action">График ТО<i data-lucide="arrow-right"></i></button></div>
        ${maintenance.length === 0 ? `<div class="studio-empty"><i data-lucide="check-circle"></i><p>Добавьте регламенты обслуживания для принтеров.</p></div>` : `
          <div class="studio-list">${[...maintenance].sort((a, b) => ({ OVERDUE: 0, SOON: 1, OK: 2 }[a.status] ?? 3) - ({ OVERDUE: 0, SOON: 1, OK: 2 }[b.status] ?? 3)).slice(0, 5).map(m => {
            const printer = printers.find(p => p.id === m.printer_id);
            const state = m.status === 'OVERDUE' ? 'Просрочено' : m.status === 'SOON' ? 'Скоро' : 'Норма';
            return `<div class="studio-list-row maintenance-${m.status.toLowerCase()}">
              <span class="studio-status-dot"></span><div class="studio-list-main"><strong>${escapeHtml(m.title || m.task_type || 'ТО')}</strong><span>${escapeHtml(printer ? printer.name : 'Принтер')} · ${m.interval_hours ? `${m.interval_hours} ч` : ''} ${m.interval_days ? `${m.interval_days} дн` : ''}</span></div>
              <span class="studio-status-label">${state}</span><button onclick="window.handleMaintClick('${m.id}')" class="studio-action-secondary" title="Отметить регламент как выполненный">Выполнено</button>
            </div>`;
          }).join('')}</div>`}
        <footer class="studio-panel-footer"><span>Ресурс механики под контролем</span><strong>${maintenance.filter(m => m.status === 'OK').length} / ${maintenance.length} в норме</strong></footer>
      </article>
    </section>

    <section class="studio-panel studio-jobs-panel">
      <div class="studio-section-heading"><div><h3>Последние задания</h3></div><button onclick="window.switchTab('ops')" class="studio-text-action">Вся история<i data-lucide="arrow-right"></i></button></div>
      ${jobs.length === 0 ? `<div class="studio-empty"><i data-lucide="inbox"></i><p>Зафиксируйте первую печать через раздел «Печать».</p></div>` : `
        <div class="table-scroll"><table class="studio-jobs-table"><thead><tr><th>Модель / задание</th><th>Принтер</th><th>Материал</th><th>Время</th><th>Масса</th><th>Стоимость</th><th>Статус</th></tr></thead><tbody>
          ${jobs.slice(0, 5).map(j => {
            const printer = printers.find(p => p.id === j.printer_id);
            return `<tr><td><strong>${escapeHtml(j.model_name || j.job_name || 'Без названия')}</strong></td><td>${escapeHtml(printer ? printer.name : '—')}</td><td>${escapeHtml(j.material_type || 'PLA')}</td><td>${(j.print_duration_hours || 0).toFixed(1)} ч</td><td>${Math.round(j.weight_used_grams || 0)} г</td><td>${(j.total_cost || 0).toFixed(2)} ${curr}</td><td><span class="studio-status-label ${j.status === 'failed' ? 'metric-warning' : 'metric-positive'}">${j.status === 'failed' ? 'Ошибка' : 'Успешно'}</span></td></tr>`;
          }).join('')}
        </tbody></table></div>`}
    </section>
  `;

  if (window.lucide) window.lucide.createIcons();
}

function printerStatus(p) {
  const online = !!p.is_online;
  if (online && p.current_state === 'printing') return { label: 'ПЕЧАТЬ', tone: 'printing' };
  if (online) return { label: 'ГОТОВ', tone: 'online' };
  const standalone = p.connection_type === 'standalone' || p.connection_type === 'offline' || (!p.connection_type && !p.host);
  return { label: standalone ? 'РУЧНОЙ УЧЁТ' : 'ОФЛАЙН', tone: 'offline' };
}

function telemetryTemperature(label, icon, actual, target, hot) {
  return `<div class="telemetry-temperature ${hot ? 'telemetry-hot' : ''}">
    <div class="telemetry-label"><i data-lucide="${icon}"></i><span>${label}</span></div>
    <div class="telemetry-value">${actual}<span>°C</span><small>/ ${target}°C</small></div>
  </div>`;
}

function renderHeroPrinter(p, maintenance) {
  const status = printerStatus(p);
  const isOnline = !!p.is_online;
  const isPrinting = status.tone === 'printing';
  const isBambu = ['bambu_local', 'bambu', 'bambu_cloud'].includes(p.connection_type) || /bambu|p1s|x1c/i.test(`${p.name} ${p.model || ''}`);
  const nozzle = isOnline && p.hotend_temp != null ? Math.round(p.hotend_temp) : '—';
  const nozzleTarget = isOnline && p.target_hotend_temp != null ? Math.round(p.target_hotend_temp) : '—';
  const bed = isOnline && p.bed_temp != null ? Math.round(p.bed_temp) : '—';
  const bedTarget = isOnline && p.target_bed_temp != null ? Math.round(p.target_bed_temp) : '—';
  const progress = Math.min(100, Math.max(0, Math.round(p.print_progress || 0)));
  const urgent = maintenance.find(m => m.printer_id === p.id && m.status === 'OVERDUE');
  return `<article class="hero-printer hero-${status.tone}" data-dashboard-printer="${p.id}">
    <div class="hero-header"><div><span class="studio-eyebrow">ГЛАВНЫЙ СТАНОК</span><h3>${escapeHtml(p.name)}</h3><p>${escapeHtml(p.model || '3D-принтер')} · ${escapeHtml(p.kinematics || '')}</p></div><span class="hero-status"><i></i>${status.label}</span></div>
    <div class="hero-body">
      <div class="hero-progress-block">
        <span class="hero-progress-label">${isPrinting ? 'ТЕКУЩАЯ ПЕЧАТЬ' : 'СОСТОЯНИЕ ОБОРУДОВАНИЯ'}</span>
        <strong class="hero-progress-value">${isPrinting ? `${progress}<span>%</span>` : status.label}</strong>
        <div class="hero-job-name">${escapeHtml(isPrinting ? (p.current_job_name || 'Название файла недоступно') : isOnline ? 'Готов к приёму заданий' : 'Нет связи с оборудованием')}</div>
        ${isPrinting ? `<div class="hero-progress-track"><div style="width:${progress}%"></div></div>` : ''}
      </div>
      <div class="telemetry-grid">
        ${telemetryTemperature('Сопло', 'flame', nozzle, nozzleTarget, nozzle !== '—' && nozzle > 45)}
        ${telemetryTemperature('Стол', 'thermometer', bed, bedTarget, bed !== '—' && bed > 35)}
      </div>
    </div>
    ${urgent ? `<div class="hero-alert"><i data-lucide="alert-triangle"></i><span>ТО: ${escapeHtml(urgent.title || 'Просрочено')}</span><button onclick="window.handleMaintClick('${urgent.id}')">Выполнено</button></div>` : ''}
    <footer class="hero-footer"><span>${isBambu ? '[ТЕЛЕМЕТРИЯ P1S]' : isOnline ? '[СЕТЕВОЙ СТАНОК]' : '[РУЧНОЙ УЧЁТ]'} · ${p.total_print_hours} ч</span><button onclick="window.switchTab('printers')" class="studio-text-action">Управление<i data-lucide="arrow-right"></i></button></footer>
  </article>`;
}

function renderDashboardPrinterCard(p, maintenance) {
  const status = printerStatus(p);
  const isOnline = !!p.is_online;
  const progress = Math.min(100, Math.max(0, Math.round(p.print_progress || 0)));
  const nozzle = isOnline && p.hotend_temp != null ? Math.round(p.hotend_temp) : '—';
  const bed = isOnline && p.bed_temp != null ? Math.round(p.bed_temp) : '—';
  const urgent = maintenance.find(m => m.printer_id === p.id && m.status === 'OVERDUE');
  return `<article class="studio-printer-card hero-${status.tone}" data-dashboard-printer="${p.id}">
    <div class="studio-printer-header"><div><h4>${escapeHtml(p.name)}</h4><span>${escapeHtml(p.model || '3D-принтер')}</span></div><span class="hero-status"><i></i>${status.label}</span></div>
    <div class="telemetry-compact"><span>Сопло <strong>${nozzle}°C</strong></span><span>Стол <strong>${bed}°C</strong></span><span><strong>${p.total_print_hours} ч</strong></span></div>
    ${status.tone === 'printing' ? `<div class="studio-printer-progress"><div><span>${escapeHtml(p.current_job_name || 'Печать задания')}</span><strong>${progress}%</strong></div><div class="hero-progress-track"><div style="width:${progress}%"></div></div></div>` : ''}
    ${urgent ? `<button onclick="window.handleMaintClick('${urgent.id}')" class="hero-alert">ТО: ${escapeHtml(urgent.title || 'Просрочено')}</button>` : ''}
    <button onclick="window.switchTab('printers')" class="studio-text-action">Управление<i data-lucide="arrow-right"></i></button>
  </article>`;
}
