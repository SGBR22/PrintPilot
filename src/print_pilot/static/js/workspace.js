import { apiJson, jsonRequest, escapeHtml, workshopPreferences } from './api.js';
import { showToast } from './kokonut_ui.js';

const formatDate = value => {
  if (!value) return '—';
  try {
    const s = String(value);
    return new Date(s.endsWith('Z') || /[+-]\d\d:\d\d$/.test(s) ? s : s + 'Z').toLocaleString('ru-RU');
  } catch (e) {
    return String(value);
  }
};
const names = { initial:'Регистрация', print:'Печать', weigh:'Взвешивание', adjustment:'Коррекция' };

export async function loadHistory() {
  const status = document.getElementById('history-status');
  status.textContent = 'Загружаем историю…';
  try {
    const [stock, maintenance] = await Promise.all([apiJson('/api/v1/history/stock'), apiJson('/api/v1/history/maintenance')]);
    document.getElementById('stock-history').innerHTML = stock.length ? stock.map(row=>`<tr>
      <td class="font-mono text-xs">${escapeHtml(formatDate(row.timestamp))}</td>
      <td class="font-mono font-medium">№ ${row.spool_id}</td>
      <td><span class="history-kind">${names[row.kind] || escapeHtml(row.kind)}</span><span class="history-note text-[11px]">${escapeHtml(row.note)}</span></td>
      <td class="tabular-nums text-right font-mono ${row.delta_grams < 0 ? 'movement-out' : 'movement-in'}">${row.delta_grams > 0 ? '+' : ''}${row.delta_grams.toFixed(2)} г</td>
      <td class="tabular-nums text-right font-mono font-semibold">${row.balance_grams.toFixed(2)} г</td></tr>`).join('') : '<tr><td colspan="5" class="empty-table">Здесь появятся регистрации, взвешивания и списания пластика.</td></tr>';
    document.getElementById('maintenance-history').innerHTML = maintenance.length ? maintenance.map(row=>`<tr>
      <td class="font-mono text-xs">${escapeHtml(formatDate(row.performed_at))}</td>
      <td class="font-medium">${escapeHtml(row.printer_name)}</td>
      <td>${escapeHtml(row.task_type)}</td>
      <td class="tabular-nums text-right font-mono font-semibold">${row.performed_hours.toFixed(2)} ч</td></tr>`).join('') : '<tr><td colspan="4" class="empty-table">Выполненные обслуживания будут сохраняться здесь.</td></tr>';
    status.textContent = 'Последние 100 записей каждого журнала. История ведётся с момента обновления.';
  } catch (error) { status.textContent = 'Не удалось загрузить журнал: '+error.message; }
}

export async function loadPreferences(state) {
  const status = document.getElementById('preferences-status');
  status.textContent = 'Загружаем настройки…';
  try {
    const [settings, printers] = await Promise.all([apiJson('/api/v1/settings/workshop'),apiJson('/api/v1/printers')]);
    state.printers = printers;
    Object.assign(workshopPreferences,settings);
    for (const [key,value] of Object.entries(settings)) {
      const input = document.getElementById('pref-'+key); if(input) input.value = value;
    }
    const rows = document.getElementById('printer-rates');
    rows.replaceChildren();
    for (const p of state.printers) {
      const form = document.createElement('form'); form.className='printer-rate-row';
      form.innerHTML=`<div><strong>${escapeHtml(p.name)}</strong><span>Пустое поле — общий тариф</span></div>
        <label>Ставка / час<input name="rate" type="number" step="0.01" min="0" placeholder="${settings.machine_hourly_rate}" value="${p.machine_hourly_rate ?? ''}"></label>
        <label>Мощность, Вт<input name="power" type="number" step="1" min="0" placeholder="${settings.power_watts}" value="${p.power_watts ?? ''}"></label>
        <button class="secondary-button" type="submit">Сохранить</button>`;
      form.addEventListener('submit',async event=>{
        event.preventDefault();const button=form.querySelector('button');button.disabled=true;
        try {
          const rate=form.elements.rate.value, power=form.elements.power.value;
          Object.assign(p,await apiJson('/api/v1/printers/'+p.id,jsonRequest('PATCH',{
            machine_hourly_rate:rate===''?null:Number(rate),power_watts:power===''?null:Number(power)})));
          showToast('Тариф принтера сохранён',p.name,'success');
        }catch(error){showToast('Не удалось сохранить',error.message,'error');}finally{button.disabled=false;}
      });rows.append(form);
    }
    if(!state.printers.length) rows.textContent='Добавьте принтер, чтобы настроить индивидуальный тариф.';
    status.textContent='Тарифы применяются к новым заданиям. Стоимость прошлых печатей сохраняется.';
  } catch(error){status.textContent='Не удалось загрузить настройки: '+error.message;}
}

export function initWorkspace(state, refresh) {
  document.getElementById('preferences-form').addEventListener('submit',async event=>{
    event.preventDefault();const button=event.submitter;button.disabled=true;
    try {
      const value={currency:document.getElementById('pref-currency').value};
      for(const key of ['electricity_per_kwh','power_watts','machine_hourly_rate'])value[key]=Number(document.getElementById('pref-'+key).value);
      Object.assign(workshopPreferences, await apiJson('/api/v1/settings/workshop',jsonRequest('POST',value)));
      showToast('Настройки сохранены','Новые расчёты используют эти тарифы.','success');
    }catch(error){showToast('Настройки не сохранены',error.message,'error');}finally{button.disabled=false;}
  });
  document.getElementById('restore-file').addEventListener('change',async event=>{
    const file=event.target.files[0]; if(!file)return;
    if(!confirm('Восстановить данные из «'+file.name+'»? Текущие записи и настройки будут заменены. Перед заменой приложение сохранит аварийную копию.')){event.target.value='';return;}
    const status=document.getElementById('backup-status'); status.textContent='Проверяем и восстанавливаем копию…';
    try {
      const form=new FormData();form.append('file',file);
      const result=await apiJson('/api/v1/backup/restore',{method:'POST',body:form,signal:AbortSignal.timeout(120000)});
      status.textContent='Данные восстановлены. Аварийная копия: '+result.recovery_file;
      await refresh();await loadPreferences(state);
      showToast('Данные восстановлены','Проверка и импорт завершены.','success');
    }catch(error){status.textContent='Восстановление не выполнено: '+error.message;showToast('Ошибка восстановления',error.message,'error');}
    finally{event.target.value='';}
  });
}
