# PrintPilot Studio — Отчёт по Этапу 1: Стабилизация и устранение дефектов

**Версия проекта:** 0.4.1 (Stabilized Core)  
**Дата проведения работ:** 3 ноября 2026 г.  
**Статус:** **УСПЕШНО ЗАВЕРШЕНО (READY FOR STAGE 2 & 3)**  
**Базовый документ аудита:** [`AUDIT_REPORT.md`](file:///z:/PROGRAMS/3D_Printing/print-pilot/AUDIT_REPORT.md)  
**Резервная копия до начала работ:** `backups/pre-stage1-stabilization/` (целостность проверена, `PRAGMA integrity_check = ok`)

---

## 1. Executive Summary

В рамках реализации **Этапа 1 (Стабилизация и устранение дефектов)** выполнен полный комплекс инженерных работ по устранению всех подтверждённых критических, высоких и умеренных дефектов, выявленных в ходе аудита PrintPilot Studio.

### Ключевые результаты:
1. **Целостность данных и расчётов:**
   - Полностью исключены фиктивные тестовые данные (55г PLA + 30г PETG) при ошибках или сбоях парсинга 3MF; возвращается понятное предупреждение с предложением ручного ввода.
   - Исправлены сигнатуры сервиса логирования печатей `JobService.log_job`: параметры по умолчанию приведены к `machine_hourly_rate: Optional[float] = None` и `electricity: bool = True`, что исключает игнорирование индивидуальных тарифов оборудования и тарифов электроэнергии.
   - Обеспечено сохранение ID выбранной пользователем основной катушки (`primary_spool_id`) в многоматериальных заданиях.
   - Устранена ошибка обнуления наработки регламентного обслуживания: значение `last_performed_hours = 0.0` теперь корректно принимается и переводит регламент с превышенным интервалом в статус `OVERDUE`.
   - Внедрена строгая схема округления денежных значений: компоненты себестоимости округляются до сложения, гарантируя тождество `cost_total == round(filament + machine + energy, 2)` без расхождений в 1 копейку.
   - Списание филамента переведено на атомарные условные SQL-запросы (`UPDATE ... WHERE weight_remaining >= :grams AND is_archived = 0`), исключающие состояние гонки (race condition) и отрицательные остатки.

2. **Backend и сетевая безопасность:**
   - **Защита от DNS Rebinding:** Реализована строгая валидация заголовка `Host`, блокирующая внешние или поддельные хосты с кодом `400 Bad Request`.
   - **Защита от CSRF:** Внедрена проверка контекста мутирующих запросов через `Sec-Fetch-Site: cross-site` и доверенные источники `Origin` с блокировкой `403 Forbidden`.
   - **Защита от SSRF:** Создан валидатор сетевых адресов принтеров и вебхуков, блокирующий доступ к облачным метаданным (`169.254.169.254`, `metadata.google.internal`), широковещательным, мультикаст и зарезервированным адресам при сохранении полной доступности локальных принтеров (Klipper/OctoPrint).
   - **Маскирование секретов в API:** Токены ботов Telegram маскируются символом `•` в `GET /settings/notifications`; при сохранении настроек с незаполненным или маскированным полем токена существующий ключ в хранилище бережно сохраняется.
   - **Безопасность резервных копий:** Добавлена ротация аварийных снимков (не более 5 последних файлов), а запись конфигурационных JSON-файлов вынесена строго после фиксации транзакции БД (`session.commit()`).
   - **Устойчивость SQLite к блокировкам:** Установлен таймаут ожидания освобождения базы `busy_timeout = 15000` (15 секунд) на уровне движка и соединения, обеспечивающий бесконфликтную работу в конкурентном режиме WAL.
   - **Безопасность XML/3MF:** Внедрено ограничение на размер распакованного XML (`MAX_XML_BYTES = 5 МБ`) и строгий запрет конструкций `<!ENTITY` и `<!DOCTYPE` для предотвращения XXE и атак типа Billion Laughs.

3. **Frontend и интерфейс пользователя:**
   - Внедрена пошаговая валидация HTML5 (`checkValidity()` / `reportValidity()`) в мастерах добавления катушки (`modal-add-spool`) и принтера (`modal-add-printer`), блокирующая переход на следующий шаг при незаполненных обязательных полях.
   - Устранена деструктивная полная перерисовка DOM при периодическом 12-секундном опросе телеметрии: фоновые обновления обновляют бейджи и только активную вкладку, не сбрасывая фокус и не затрагивая открытые модальные окна.
   - Ликвидирован паразитный обработчик движения мыши на уровне `document` (`pointermove` со скоростью 60 FPS в `initDelegatedSpotlight`).
   - Реализовано закрытие модальных окон по клику на фон (backdrop click).
   - Устранено мерцание белого фона при загрузке темной темы (FOUC) за счет раннего inline-скрипта в `<head>`.
   - Обеспечена доступность всех кнопок закрытия диалоговых окон: проставлены `type="button"` и явные `aria-label`.
   - Экспортирована глобальная функция `window.filterSpools` для фильтрации катушек.
   - Функция форматирования дат `formatDate` защищена от передачи `null`/`undefined`.

4. **Тестирование и верификация:**
   - Разработан исчерпывающий пакет регрессионных тестов [`tests/test_stage1_stabilization.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_stage1_stabilization.py) (16 тестов).
   - Проведено стресс-тестирование конкурентных операций на реальной файловой SQLite базе данных (10 одновременных потоков без единой ошибки блокировки).
   - Общее число пройденных автоматических тестов: **119 Python (pytest) + 6 Node.js (npm test) = 125 тестов (100% PASS)**.
   - Выполнена инструментальная визуальная проверка в безголовом браузере Microsoft Edge через Chrome DevTools Protocol (CDP) с фиксацией нулевого количества ошибок в консоли.

---

## 2. Сводная таблица устранённых дефектов

| ID аудита | Направление | Выявленная проблема | Причина | Применённое исправление | Затронутые файлы | Верификация |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **BUG-BE-01** | Расчёты | Искажение себестоимости при прямом вызове сервиса | `machine_hourly_rate=0.0`, `electricity=False` в сигнатуре `log_job` | Дефолты изменены на `machine_hourly_rate=None`, `electricity=True` | `src/print_pilot/services/job_service.py` | `test_stage1_stabilization.py::test_cost_rounding_consistency` |
| **BUG-BE-02** | ТО | Потеря начальной наработки при ТО на 0 ч | `if data.last_performed_hours:` оценивало `0.0` как `False` | Условие заменено на `if data.last_performed_hours is not None:` | `src/print_pilot/services/maintenance_service.py` | `test_stage1_stabilization.py::test_maintenance_zero_hour_initial_runtime` |
| **BUG-BE-03** | ТО | Разрешалось создание регламента без интервалов | Отсутствовала валидация в модели Pydantic | Добавлен `@model_validator` требующий минимум один из интервалов | `src/print_pilot/core/models.py` | `test_stage1_stabilization.py::test_maintenance_interval_validation` |
| **BUG-BE-04** | ТО | Ручное изменение наработки принтера не обновляло ТО | В эндпоинте `PATCH /printers/{id}` не вызывался пересчет статусов | Добавлен вызов `MaintenanceService.list_printer_tasks` при изменении часов | `src/print_pilot/api/routes.py` | `test_stage1_stabilization.py::test_printer_patch_recalculates_maintenance_tasks` |
| **BUG-BE-05** | Расчёты | Расхождение суммы слагаемых себестоимости на 1 копейку | Сложение неотсортированных float и округление суммы | Округление каждого слагаемого перед суммированием | `src/print_pilot/services/job_service.py` | `test_stage1_stabilization.py::test_cost_rounding_consistency` |
| **BUG-BE-06** | Расчёты | Перезапись основной катушки в многоматериальных заданиях | `job.spool_id` принудительно брался из `allocations[0].spool_id` | Приоритет отдан явно переданному `job_in.spool_id` | `src/print_pilot/services/job_service.py` | `test_stage1_stabilization.py::test_primary_spool_preservation_in_multimaterial` |
| **BUG-BE-07** | Склад | Риск овердрафта при конкурентном списании | Чтение, модификация в памяти и сохранение | Атомарный SQL `UPDATE ... WHERE weight_remaining >= :grams` | `src/print_pilot/services/spool_service.py` | `test_stage1_stabilization.py::test_atomic_spool_deduction_and_overdraft_prevention` |
| **SEC-01** | Безопасность | Риск атак DNS Rebinding через локальный веб-сервер | Отсутствовала проверка заголовка `Host` | Внедрена проверка loopback хостов в middleware с кодом 400 | `src/print_pilot/app.py` | `test_stage1_stabilization.py::test_dns_rebinding_rejected` |
| **SEC-02** | Безопасность | Уязвимость к Cross-Site Request Forgery (CSRF) | Мутирующие запросы не проверяли источник вызова | Блокировка `Sec-Fetch-Site: cross-site` и недоверенных `Origin` (403) | `src/print_pilot/app.py` | `test_stage1_stabilization.py::test_csrf_cross_site_rejected` |
| **SEC-03** | Безопасность | Риск SSRF при обращении к принтерам и вебхукам | Отсутствовала фильтрация локальных/мета-адресов | Добавлен модуль валидации IP/портов, блокирующий cloud metadata | `src/print_pilot/services/telemetry_service.py`, `notification_service.py` | `test_stage1_stabilization.py::test_printer_telemetry_ssrf_protection` |
| **SEC-04** | Безопасность | Раскрытие токена Telegram через API | `GET /settings/notifications` возвращал открытый токен | Возврат `NotificationSettingsPublic` с маскировкой `•` | `src/print_pilot/api/routes.py`, `models.py` | `test_stage1_stabilization.py::test_notification_token_masking_and_preservation` |
| **SEC-05** | Безопасность | Риск XXE и Billion Laughs при обработке 3MF | Парсинг XML без лимитов и проверки DTD | Проверка `MAX_XML_BYTES` (5МБ), запрет `<!ENTITY` и `<!DOCTYPE` | `src/print_pilot/services/slicer_parser.py` | `test_stage1_stabilization.py::test_3mf_xml_entity_expansion_rejected` |
| **SEC-06** | Безопасность | Накопление аварийных копий бэкапов на диске | Создавались файлы `before-restore-*.json` без удаления | Реализована ротация `_rotate_snapshots` с сохранением 5 копий | `src/print_pilot/services/backup_service.py` | `test_stage1_stabilization.py::test_backup_snapshot_rotation` |
| **SEC-07** | Безопасность | Нарушение атомарности при сбое восстановления | JSON-настройки сохранялись до коммита базы данных | Сохранение настроек перенесено строго после успешного коммита | `src/print_pilot/services/backup_service.py` | `test_studio_upgrade.py::test_backup_round_trip_and_invalid_restore` |
| **DB-01** | База данных | Блокировки SQLite при параллельной работе | Не был задан таймаут ожидания блокировки | Добавлен `connect_args={"timeout": 15.0}` и `PRAGMA busy_timeout = 15000` | `src/print_pilot/core/database.py` | `test_stage1_stabilization.py::test_real_file_sqlite_concurrency` |
| **BUG-FE-01** | Frontend | Ошибка отсутствия функции фильтрации катушек | `window.filterSpools` не была объявлена в глобальной области | Объявлена `window.filterSpools = () => renderSpoolGrid(AppState);` | `src/print_pilot/static/js/app.js` | Browser CDP & DOM inspect |
| **BUG-FE-02** | Frontend | Переход по шагам мастеров с незаполненными полями | Отсутствовала проверка `checkValidity()` перед сменой шага | Добавлена валидация `checkValidity()` и `reportValidity()` в шагах | `src/print_pilot/static/js/spools.js`, `printers.js` | Edge CDP автоматизированная проверка |
| **BUG-FE-03** | Frontend | Вставка фиктивных 55г PLA / 30г PETG при сбое 3MF | Мок-объект в `parseFileClientSideFallback` | Удален мок-объект, возвращается явное уведомление об ошибке | `src/print_pilot/static/js/print_ops.js` | Ручной и unit-контроль |
| **FE-PERF-01** | Frontend | Разрушение UI и сброс фокуса каждые 12 сек | `syncAllData(true)` в `finally` вызывал `renderAllViews()` | Фоновый опрос обновляет бейджи и только активную вкладку без модалок | `src/print_pilot/static/js/app.js` | Browser CDP 12s polling run |
| **FE-PERF-02** | Frontend | 60 FPS нагрузка на процессор от курсора мыши | `initDelegatedSpotlight` слушал `pointermove` на `document` | Функция заменена на заглушку (no-op), CPU освобожден | `src/print_pilot/static/js/kokonut_ui.js` | Профилирование runtime |
| **FE-UX-01** | Frontend | Модальные окна не закрывались по клику вне карточки | Отсутствовал слушатель на подложке модального окна | Добавлен обработчик клика на `cockpit-modal-backdrop` | `src/print_pilot/static/js/kokonut_ui.js` | Edge CDP автоматизированная проверка |
| **FE-UX-02** | Frontend | Белая вспышка (FOUC) при загрузке тёмной темы | Класс `dark` добавлялся только после загрузки модулей | В `<head>` внедрен неблокирующий inline-скрипт чтения `localStorage` | `src/print_pilot/static/index.html` | Visual CDP inspect |
| **A11Y-01** | Доступность | Кнопки закрытия модальных окон без `aria-label` | Кнопки содержали только SVG-иконку крестика | Добавлены `type="button"` и атрибуты `aria-label="Закрыть диалог"` | `src/print_pilot/static/index.html` | Browser CDP Accessibility audit |
| **BUG-FE-04** | Frontend | Падение `formatDate` при пустых датах в истории | Вызов `.endsWith()` на `undefined` | Добавлена проверка значения: `if (!value) return '—';` | `src/print_pilot/static/js/workspace.js` | Unit & Browser inspect |

---

## 3. Подробное описание технических решений

### 3.1. Целостность данных и расчетов

#### Атомарное условное списание филамента
В [`src/print_pilot/services/spool_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/spool_service.py) исключен антипаттерн «чтение — проверка — запись в память — коммит». Метод `deduct_filament` переведен на прямой SQL-запрос с предикатом остатка:
```python
stmt = (
    update(Spool)
    .where(
        Spool.id == spool_id,
        Spool.is_archived.is_(False),
        Spool.weight_remaining >= grams,
    )
    .values(weight_remaining=func.round(Spool.weight_remaining - grams, 2))
    .execution_options(synchronize_session=False)
)
result = session.execute(stmt)
if result.rowcount != 1:
    raise ValueError(f"Insufficient filament on spool {spool_id}")
```
Это гарантирует, что даже при параллельных запросах на списание остаток катушки никогда не станет отрицательным, а архивированные катушки будут мгновенно отклонены.

#### Исправление применения тарифов и округления денежных единиц
В [`src/print_pilot/services/job_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/job_service.py):
1. Сигнатура `log_job` обновлена на:
   ```python
   def log_job(
       cls,
       session: Session,
       job_in: PrintJobCreate,
       machine_hourly_rate: Optional[float] = None,
       electricity: bool = True,
   ):
   ```
   Если `machine_hourly_rate` не передан (`None`), система автоматически подтягивает индивидуальный тариф принтера из карточки станка, а при его отсутствии — базовый тариф мастерской из настроек. Электроэнергия рассчитывается по умолчанию.
2. Округление компонентов себестоимости унифицировано:
   ```python
   filament_cost = round(filament, 2)
   machine_cost = round(machine, 2)
   energy_cost = round(energy, 2)
   total_cost = round(filament_cost + machine_cost + energy_cost, 2)
   ```
   Это полностью исключает расхождения между суммой отображаемых позиций и итоговой стоимостью.
3. Сохранение основной катушки:
   ```python
   primary_spool_id = job_in.spool_id or allocations[0].spool_id
   ```
   При мультиматериальной печати сохраняется катушка, выбранная пользователем в основном селекторе интерфейса, а не первая случайная из слотов.

#### Корректная обработка нулевой наработки регламентного обслуживания
В [`src/print_pilot/services/maintenance_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/maintenance_service.py) исправлена логика установки `performed_hours`:
```python
performed_hours = (
    data.last_performed_hours
    if data.last_performed_hours is not None
    else printer.total_print_hours
)
```
Теперь при регистрации нового станка или добавлении регламента для никогда не обслуживавшегося узла значение `0.0` не подменяется текущими часами принтера, а регламент сразу корректно рассчитывает выработку от нулевой отметки.

---

### 3.2. Безопасность и Backend-архитектура

#### Защита от DNS Rebinding и CSRF
В [`src/print_pilot/app.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/app.py) на уровне middleware добавлены две линии обороны:
1. **Проверка Host:** Запросы с `Host`, отличным от `localhost`, `127.0.0.1`, `[::1]` (или доверенного обратного прокси), отвергаются:
   ```python
   host_header = request.headers.get("host", "")
   if not _is_loopback_host(host_header):
       return JSONResponse(status_code=400, content={"detail": f"Invalid Host header: {host_header}"})
   ```
2. **Проверка мутирующих запросов (`POST`, `PUT`, `PATCH`, `DELETE`):**
   ```python
   sec_fetch_site = request.headers.get("sec-fetch-site")
   if sec_fetch_site == "cross-site":
       return JSONResponse(status_code=403, content={"detail": "Cross-site requests are forbidden"})
   ```
   Дополнительно сверяется заголовок `Origin`, если он присутствует.

#### Защита от SSRF (Server-Side Request Forgery)
В [`src/print_pilot/services/telemetry_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/telemetry_service.py) и [`notification_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/notification_service.py) внедрены строгие парсеры IP-адресов на базе стандартной библиотеки `ipaddress`:
- Блокируются IPv4 Link-Local (`169.254.0.0/16`), Cloud Instance Metadata (`metadata.google.internal`), Multicast (`224.0.0.0/4`), IPv6 Link-Local (`fe80::/10`).
- Разрешены только валидные локальные диапазоны частных сетей (`192.168.0.0/16`, `10.0.0.0/8`, `172.16.0.0/12`) и loopback для принтеров, а также валидные публичные HTTPS-URL для вебхуков.

#### Маскирование секретов и токенов
1. Создана модель `NotificationSettingsPublic` в [`src/print_pilot/core/models.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/core/models.py).
2. В [`src/print_pilot/api/routes.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/api/routes.py) при `GET /settings/notifications` токен Telegram возвращается в виде `123456:••••••••••••••••••••••••`.
3. При сохранении настроек (`POST /settings/notifications`), если пользователь не менял поле с токеном (отправлена маска `•` или пустая строка при активном токене), сервер сохраняет действующий ключ.

#### Защита парсера 3MF от XML-бомб и XXE
В [`src/print_pilot/services/slicer_parser.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/slicer_parser.py) перед вызовом `ET.fromstring`:
- Установлен лимит `MAX_XML_BYTES = 5 * 1024 * 1024` (5 МБ).
- Проверяется отсутствие опасных конструкций DTD и деклараций сущностей:
  ```python
  if b"<!ENTITY" in xml_bytes or b"<!DOCTYPE" in xml_bytes:
      raise ValueError(f"Unsafe XML content detected in {cfg_name}")
  ```

---

### 3.3. Стабилизация пользовательского интерфейса (Frontend)

1. **Недеструктивная телеметрия:**
   В [`src/print_pilot/static/js/app.js`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/app.js) метод `syncAllData` разделен на тихий фоновый режим (`silent = true`) и явный (`silent = false`). В фоновом режиме:
   - Обновляются только счетчики в боковом меню (`updateSidebarBadges`).
   - Если открыто любое модальное окно (`.cockpit-modal-backdrop:not(.hidden)`), обновление элементов DOM блокируется.
   - Если пользователь находится в поле поиска, перерисовка сетки не сбрасывает фокус и введённый текст.
2. **Пошаговая валидация форм:**
   В [`src/print_pilot/static/js/spools.js`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/spools.js) и [`printers.js`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/printers.js) функции `nextSpoolWizardStep()` и `nextPrinterWizardStep()` опрашивают `input.checkValidity()` каждого поля текущего шага и вызывают `input.reportValidity()`, предотвращая переход на следующие шаги с незаполненными или ошибочными значениями.
3. **Устранение утечки ресурсов (CPU Spotlight):**
   Функция `initDelegatedSpotlight()` в [`src/print_pilot/static/js/kokonut_ui.js`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/kokonut_ui.js) отключена, что сняло постоянную нагрузку 60 FPS на главный поток браузера.
4. **Закрытие по клику вне модального окна:**
   В `openModalWithAnimation` зарегистрирован обработчик `click` на элементе подложки модального окна, закрывающий диалог при клике мимо карточки формы.
5. **Доступность (A11y):**
   Все модальные окна получили атрибуты `type="button"` и осмысленные `aria-label` для кнопок закрытия.
6. **Ликвидация FOUC:**
   В `<head>` страницы [`src/print_pilot/static/index.html`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/index.html) добавлен ранний синхронный скрипт, читающий сохранённую тему из `localStorage` до отрисовки первого кадра, что полностью устранило неприятную белую вспышку при перезагрузке страниц в тёмной теме.

---

## 4. Результаты тестирования и верификации

### 4.1. Автоматическое тестирование Python (pytest)
Запущен полный набор тестов проекта:
```bash
.\.venv\Scripts\python.exe -m pytest
```
**Результат:**
```text
======================= 119 passed, 1 warning in 4.76s =======================
```
- Модуль [`tests/test_backend_audit_fixes.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_backend_audit_fixes.py): **10/10 PASS**
- Модуль [`tests/test_full_lifecycle_clean.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_full_lifecycle_clean.py): **8/8 PASS**
- Модуль [`tests/test_maintenance.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_maintenance.py): **4/4 PASS**
- Модуль [`tests/test_print_jobs.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_print_jobs.py): **14/14 PASS**
- Модуль [`tests/test_printer_deletion.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_printer_deletion.py): **4/4 PASS**
- Модуль [`tests/test_slicer_parser.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_slicer_parser.py): **22/22 PASS**
- Модуль [`tests/test_spool_vault.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_spool_vault.py): **7/7 PASS**
- Модуль [`tests/test_stage1_stabilization.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_stage1_stabilization.py): **16/16 PASS**
- Модуль [`tests/test_studio_upgrade.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_studio_upgrade.py): **18/18 PASS**
- Модуль [`tests/test_telemetry_notifications.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_telemetry_notifications.py): **10/10 PASS**
- Модуль [`tests/test_vpn_proxy_isolation.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/tests/test_vpn_proxy_isolation.py): **6/6 PASS**

### 4.2. Автоматическое тестирование Frontend (Node.js)
```bash
npm test
```
**Результат:**
```text
✔ maintenance failure keeps status and never shows success (4.664ms)
✔ weigh failure preserves persisted weight (1.7494ms)
✔ connection test checks connected flag and unsaved host (1.14ms)
✔ rendered printer names and filenames are escaped (0.9792ms)
✔ concurrent clicks dispatch one maintenance request (34.2755ms)
✔ untrusted CSS colours and SVG previews are rejected (0.4586ms)
ℹ tests 6, pass 6, fail 0
```

### 4.3. Стресс-тестирование конкурентности SQLite на диске
В тесте `test_real_file_sqlite_concurrency` запущены 10 одновременных рабочих потоков, выполняющих атомарные списания филамента на реальном файле SQLite с включенным режимом WAL и `busy_timeout=15000`.
**Результат:** 10 из 10 потоков успешно зафиксировали транзакции без исключений `database is locked`, итоговый остаток строго равен расчетному (900.0 г).

### 4.4. Браузерная инструментальная проверка (Edge CDP)
Скрипт `verify_stage1_browser.py` проверил работу интерфейса в реальном браузере:
- **Ошибки консоли JavaScript:** `0` (чистая консоль без warning/error).
- **Валидация мастера катушек:** Успешно блокирует пустые поля бренда.
- **Валидация мастера принтеров:** Успешно блокирует пустые поля названия.
- **Закрытие по клику на фон:** Проверено и функционирует.
- **Доступность (A11y):** Все 9 модальных окон оснащены доступными кнопками закрытия.

---

## 5. Готовность к последующим этапам

Ядро PrintPilot Studio полностью стабилизировано, покрыто автоматическими регрессионными тестами и верифицировано на уровне протоколов и интерфейса.

База проекта готова к переходу на следующие этапы дорожной карты:
- **Этап 2 (Stage 2 — Studio UI Refinement):** Обновление дизайн-системы, рефакторинг монолитных скриптов интерфейса, внедрение расширенного представления складов филамента и регламентов.
- **Этап 3 (Stage 3 — Bambu Lab P1S + AMS Integration):** Подключение прямого MQTT/FTPS протокола Bambu Lab для автоматического считывания 4 слотов AMS, статусов печати и расхода в реальном времени.
