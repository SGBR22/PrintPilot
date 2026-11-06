# Комплексный технический аудит: PrintPilot Studio

**Дата проведения:** 3 ноября 2026 г.  
**Версия приложения:** 0.4.0 (Studio Edition)  
**Стек технологий:** Python 3.12 / FastAPI 0.162 / SQLModel 0.0.48 / SQLite 3 (WAL) / Vanilla JS (ES Modules) / Tailwind CSS 3.4 / pywebview 6.2  
**Инструментарий аудита:** ECC Lead Agent, Security Reviewer, Python Backend Reviewer, Frontend JS Reviewer, Edge DevTools Protocol (CDP) Headless Automation, Pytest 9.1, Node.js Test Runner.

---

## 1. Executive Summary

**PrintPilot Studio** представляет собой локально ориентированное веб- и десктоп-приложение для учёта расходных материалов, мониторинга парка 3D-принтеров и фиксации регламентного обслуживания. В текущей версии 0.4.0 («Studio Update») проект получил серверный расчёт себестоимости, учёт износа оборудования и электроэнергии, механизм миграций схемы с резервным копированием SQLite, экспорт/импорт JSON-снимков и переработанный пользовательский интерфейс.

### Сильные стороны проекта
1. **Качественная изоляция сетевых запросов:** Механизм `_get_isolated_opener` («Zero-Proxy Shield») гарантирует прямой опрос локальных сетевых принтеров в обход системных и корпоративных VPN-прокси.
2. **Атомарность операций печати:** Функция `JobService.log_job` корректно применяет условные SQL-запросы (`UPDATE Spool WHERE weight_remaining >= grams`), исключающие списание в отрицательный баланс при параллельных запросах.
3. **Безопасное распаковывание 3MF:** Парсер `Fast3MFParser` защищён от Zip Slip и декомпрессионных бомб (контроль коэффициента сжатия $\le 200$, лимит файлов $\le 1000$, лимит распакованного объема $\le 256$ МБ).
4. **Валидация перед восстановлением БД:** Функция `validate_snapshot` разворачивает временную базу `:memory:` с `PRAGMA foreign_keys=ON`, гарантируя целостность связей до перезаписи рабочей БД.
5. **Автономность поставки:** Клиентский интерфейс полностью локализован (нет внешних CDN, шрифтов Google или внешних скриптов).

### Критические зоны риска
1. **SSRF в опрашивании принтеров и Webhook-уведомлениях (High):** Отсутствует валидация целевых IP/доменов. Через эндпоинты тестирования подключения и отправки Webhook возможен порт-сканинг локальной подсети и опрос внутренних сервисов.
2. **Утечка секретов в резервных копиях и API (High):** API-ключи принтеров и токен Telegram-бота выгружаются в открытом виде в JSON-бэкапах (`GET /backup`) и эндпоинте настроек (`GET /settings/notifications`).
3. **Уязвимость к CSRF и DNS Rebinding (High):** Защита loopback проверяет только адрес клиента (`127.0.0.1`), но не валидирует заголовки `Host` и `Origin`/`Sec-Fetch-Site`. Внешний веб-сайт во вкладке браузера пользователя может отправить запрос на восстановление базы или инициировать сетевые атаки.
4. **Отсутствие `busy_timeout` в SQLite WAL (Medium):** При одновременной записи (фоновое задание уведомлений + опрос телеметрии + сохранение печати) возникают немедленные сбои `sqlite3.OperationalError: database is locked`.
5. **Блокировка многошаговых мастеров на клиенте (Critical UX):** В мастерах добавления катушки и принтера кнопка «Далее» переключает шаги без предварительной валидации. При отправке формы браузер пытается сфокусировать скрытое невалидное поле шага 1, что приводит к тихому зависанию формы без сообщений об ошибке (`An invalid form control is not focusable`).
6. **Шаблонный «AI-generated» UI со сниженной информационной плотностью:** На всех экранах верхнюю треть рабочего пространства занимают гигантские рекламные слоганы («Место для ваших идей», «Каждый принтер на виду», «От идеи к готовой детали») с декоративными иконками, вытесняя операционные данные ниже границы первого экрана.

---

## 2. Project Map (Архитектура и связи)

```mermaid
graph TD
    Client[Browser / pywebview 6.2] -->|HTTP / REST| App[FastAPI app.py]
    
    subgraph Middlewares & Security
        App --> RL[require_loopback_client]
        App --> RC[revalidate_frontend_assets]
    end

    subgraph API Routing Layer
        RL --> Routes[api/routes.py]
    end

    subgraph Business Logic Services
        Routes --> JS[JobService]
        Routes --> SS[SpoolService]
        Routes --> MS[MaintenanceService]
        Routes --> TS[TelemetryService]
        Routes --> NS[NotificationService]
        Routes --> BS[BackupService]
        Routes --> SP[SlicerParser]
        Routes --> MP[MaterialPresets]
        Routes --> SetS[SettingsService]
    end

    subgraph Data Layer
        JS & SS & MS & TS & BS --> DB[(SQLite 3 WAL: print_pilot.db)]
        SetS & NS --> FlatFiles[(workshop.json / notifications.json)]
    end

    subgraph External Devices
        TS -->|HTTP GET / Zero-Proxy| Moonraker[Moonraker / Klipper]
        TS -->|HTTP GET / Zero-Proxy| OctoPrint[OctoPrint]
        NS -->|HTTPS POST| Telegram[Telegram Bot API]
        NS -->|HTTP POST| Webhook[Generic Webhooks]
    end
```

### Структура каталогов и назначение модулей

| Путь | Назначение | Ответственность и состояние |
|---|---|---|
| [`src/print_pilot/app.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/app.py) | Точка входа приложения | Конфигурация FastAPI, монтирование SPA, проверка loopback и доверенного прокси Caddy. |
| [`src/print_pilot/config.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/config.py) | Конфигурация | Переменные окружения, пути к директориям данных, Zero-Proxy флаги. |
| [`src/print_pilot/launcher.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/launcher.py) | Десктопный лаунчер | Фоновый поток Uvicorn и нативное окно pywebview (Edge WebView2). |
| [`src/print_pilot/core/models.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/core/models.py) | Модели данных | SQLModel таблицы и Pydantic-схемы валидации (`Spool`, `Printer`, `MaintenanceTask`, `PrintJob`, `StockMovement`, `MaintenanceEvent`). |
| [`src/print_pilot/core/database.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/core/database.py) | Слой БД | Движок SQLAlchemy/SQLite, PRAGMA WAL, автомиграция таблиц, резервное копирование перед обновлением схемы, сидирование демо-данных. |
| [`src/print_pilot/services/job_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/job_service.py) | Бизнес-логика печати | Серверный расчёт стоимости (материал + износ + электроэнергия), атомарное списание, фиксация проводок пластика. |
| [`src/print_pilot/services/spool_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/spool_service.py) | Управление катушками | Создание, взвешивание, архивирование, восстановление, расчёт процента остатка. |
| [`src/print_pilot/services/maintenance_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/maintenance_service.py) | Регламентное ТО | Расчёт статусов (OK/SOON/OVERDUE) по часам и дням, сброс счётчиков, журнал событий. |
| [`src/print_pilot/services/telemetry_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/telemetry_service.py) | Интеграция принтеров | Опрос Moonraker и OctoPrint, нормализация температур, прогресса и состояний. |
| [`src/print_pilot/services/slicer_parser.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/slicer_parser.py) | Парсер G-code/3MF | Быстрый сикер заголовков/концовок файлов, извлечение миниатюр, парсинг метаданных слайсеров, сопоставление катушек по цвету и материалу. |
| [`src/print_pilot/services/backup_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/backup_service.py) | Резервное копирование | Экспорт снимка через SQLite Backup API, валидация на временной БД, транзакционное восстановление с аварийной копией. |
| [`src/print_pilot/services/notification_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/notification_service.py) | Оповещения | Доставка сообщений в Telegram и Webhook с HTML-форматированием. |
| [`src/print_pilot/services/settings_service.py`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/settings_service.py) | Тарифы | Атомарное сохранение валюты, базовой ставки и стоимости электроэнергии в JSON. |
| [`src/print_pilot/static/`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/) | Клиентская часть | HTML-разметка, Tailwind CSS + `cockpit.css`, ES-модули интерфейса (`app.js`, `spools.js`, `printers.js`, `print_ops.js`, `workspace.js`). |

---

## 3. Functional Audit (Функциональное тестирование)

| Подсистема | Функция | Статус | Подтверждение / Тест | Замечания и ограничения |
|---|---|:---:|---|---|
| **Катушки (Spool Vault)** | Учёт массы и остатка | **PASS** | `test_spool_vault.py::test_create_spool` | Поля `weight_netto`, `weight_remaining`, `spool_tare` корректно сохраняются. |
| | Взвешивание с тарой | **PASS** | `test_spool_vault.py::test_weigh_spool_updates_remaining` | Формула `gross - tare` создаёт проводку `StockMovement` с типом `weigh`. |
| | Архивация и восстановление | **PASS** | `test_spool_vault.py::test_archive_spool` | Флаг `is_archived` корректно скрывает катушку из оперативного выбора. |
| | Сортировка катушек | **FAIL** | Ручная проверка в браузере (CDP) | Клик на выпадающий список «Сортировка» вызывает `Uncaught TypeError: window.filterSpools is not a function`. |
| | Мастер добавления катушки | **WARN** | Ручная проверка в браузере (CDP) | Шаги переключаются без валидации; при незаполненных обязательных полях форма тихо блокируется. |
| **Принтеры (Fleet Hub)** | Ручной учёт принтеров | **PASS** | `test_printer_deletion.py::test_delete_printer_cascades_tasks` | Сохранение характеристик, сопел и суммарных моточасов. |
| | Интеграция Moonraker | **PASS** | `test_vpn_proxy_isolation.py::test_moonraker_polling_success` | Опрос `/server/info` и `/printer/objects/query` через изолированный opener. |
| | Интеграция OctoPrint | **PASS** | `test_vpn_proxy_isolation.py::test_octoprint_polling_success` | Опрос `/api/printer` и `/api/job` с заголовком `X-Api-Key`. |
| | Удаление принтера | **PASS** | `test_printer_deletion.py` | Задания печати отвязываются (`printer_id = null`), задачи ТО удаляются каскадно. |
| | Статус ТО при правке часов | **WARN** | Анализ кода `routes.py:204-216` | При ручной правке моточасов через `PATCH /printers/{id}` статус задач ТО не пересчитывается автоматически. |
| **Регламенты ТО** | Расчёт по часам и дням | **PASS** | `test_maintenance.py::test_status_calculation_logic` | Двойная шкала (80% $\to$ SOON, 100% $\to$ OVERDUE). |
| | Фиксация выполнения | **PASS** | `test_maintenance.py::test_complete_task_endpoint` | Сброс счётчиков, генерация записи `MaintenanceEvent`. |
| | Начальное значение 0 часов | **FAIL** | Анализ кода `maintenance_service.py:92` | Задача с `last_performed_hours = 0.0` на принтере со 100 часами сбрасывается на 100 часов вместо 0. |
| | Задачи без интервала | **WARN** | Анализ кода `maintenance_service.py:32-34` | Если оба интервала `null`, задача навсегда зависает в статусе `OK`. |
| **Печать и Задания** | Расчёт стоимости (API) | **PASS** | `test_print_jobs.py::test_estimate_cost_endpoint` | Серверный расчёт: материал + часы $\times$ ставка + часы $\times$ мощность $\times$ тариф. |
| | Атомарное списание | **PASS** | `test_backend_audit_fixes.py::test_concurrent_job_overspend_blocked` | Условный `UPDATE` блокирует овердрафт при гонке запросов. |
| | Мульти-катушечное списание | **PASS** | `test_print_jobs.py::test_multi_spool_deduction` | Пропорциональное списание по слотам с проверкой баланса. |
| | Дефолты вызова `log_job` | **FAIL** | Анализ кода `job_service.py:47` | Вызов `JobService.log_job()` без параметров зануляет ставку станка и отключает электроэнергию. |
| | Перезапись главной катушки | **FAIL** | Анализ кода `job_service.py:75` | В задании `spool_id` принудительно заменяется первым элементом массива аллокаций. |
| **Импорт G-code/3MF** | Извлечение метаданных G-code | **PASS** | `test_slicer_parser.py::test_parse_gcode` | OrcaSlicer, Bambu Studio, PrusaSlicer, Cura. |
| | Извлечение 3MF архивов | **PASS** | `test_slicer_parser.py::test_parse_3mf` | Чтение `slice_info.config`, слотов AMS и времени печати. |
| | Извлечение миниатюр | **PASS** | `test_slicer_parser.py::test_extract_thumbnail` | Декодирование в Base64 Data URL. |
| | Плотность филамента | **WARN** | Анализ кода `slicer_parser.py:458` | Захардкожена плотность 2.98 г/м (PLA 1.75 мм); для 2.85 мм ошибка составляет 265%. |
| | Буферизация 100 МБ в RAM | **WARN** | Анализ кода `routes.py:440` | Файл целиком вычитывается в оперативную память вместо потокового сикера. |
| **Настройки и Резервы** | Сохранение тарифов | **PASS** | `test_studio_upgrade.py::test_workshop_settings` | Атомарная запись в `workshop.json`. |
| | Экспорт резервной копии | **PASS** | `test_studio_upgrade.py::test_backup_restore_cycle` | SQLite Backup API захватывает committed WAL-страницы. |
| | Валидация перед восстановлением | **PASS** | `test_studio_upgrade.py::test_corrupt_restore_rejected` | Проверка схемы и целостности внешних ключей в `:memory:`. |
| | Рассинхронизация при сбое | **WARN** | Анализ кода `backup_service.py:107-109` | JSON-файлы настроек перезаписываются до успешного коммита SQLite. |

---

## 4. Technical Findings (Выявленные дефекты и технический долг)

### 4.1. Архитектурные дефекты и бизнес-логика (Backend)

#### [BUG-BE-01] Искажение стоимости при прямом вызове `JobService.log_job`
- **Файл:** [`src/print_pilot/services/job_service.py:47`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/job_service.py#L47)
- **Суть проблемы:** В сигнатуре сервисного метода заданы дефолтные значения `machine_hourly_rate=0.0` и `electricity=False`:
  ```python
  def log_job(cls, session: Session, job_in: PrintJobCreate, machine_hourly_rate=0.0, electricity=False):
  ```
  В строках 22–24 проверка `rate = machine_hourly_rate if machine_hourly_rate is not None else ...` считает `0.0` валидным числом и **полностью подавляет** индивидуальный тариф станка и общий тариф мастерской.
- **Влияние:** Любой внутренний вызов, скрипт автоматизации или фоновая задача рассчитывает нулевую стоимость амортизации и электроэнергии.
- **Решение:** Задать параметры по умолчанию как `machine_hourly_rate: Optional[float] = None` и `electricity: bool = True`.
- **Приоритет:** **Critical** | **Сложность:** Минимальная (1 строка).

#### [BUG-BE-02] Ложное сбрасывание счётчика ТО при начальном значении 0 часов
- **Файл:** [`src/print_pilot/services/maintenance_service.py:92`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/maintenance_service.py#L92)
- **Суть проблемы:** Код инициализации выполненных часов:
  ```python
  performed_hours = data.last_performed_hours if data.last_performed_hours > 0 else printer.total_print_hours
  ```
  Если принтер уже имеет наработку (например, 200 ч), а пользователь добавляет регламентную задачу со значением `last_performed_hours = 0.0` (например, заводская смазка при сборке), условие `> 0` ложно, и `performed_hours` принудительно приравнивается к текущим 200 ч.
- **Влияние:** Задача, которая должна быть немедленно помечена как `OVERDUE`, получает статус `OK`.
- **Решение:** Использовать проверку `if data.last_performed_hours is not None: performed_hours = data.last_performed_hours`.
- **Приоритет:** **High** | **Сложность:** Низкая.

#### [BUG-BE-03] N+1 коммитов и запросов при получении списка регламентов ТО
- **Файл:** [`src/print_pilot/services/maintenance_service.py:56-60`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/maintenance_service.py#L56-L60)
- **Суть проблемы:** Метод `list_printer_tasks` итерируется по всем регламентам и при изменении статуса задачи вызывает `session.commit()` и `session.refresh(task)` **внутри цикла**:
  ```python
  if task.status != new_status:
      task.status = new_status
      session.add(task)
      session.commit()
      session.refresh(task)
  ```
- **Влияние:** Если у пользователя 20 регламентов, обычный `GET /api/v1/maintenance` инициирует до 20 синхронных дисковых транзакций и повторных `SELECT`, провоцируя блокировку SQLite.
- **Решение:** Изменять статусы в памяти, добавлять в сессию и выполнять единственный `session.commit()` после завершения цикла.
- **Приоритет:** **High** | **Сложность:** Низкая.

#### [BUG-BE-04] Ошибочная перезапись катушки в многоматериальных заданиях
- **Файл:** [`src/print_pilot/services/job_service.py:75`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/job_service.py#L75)
- **Суть проблемы:** При создании `PrintJob` поле `spool_id` безусловно приравнивается к `allocations[0].spool_id`. Если первым в массиве передан вспомогательный пластик поддержек, именно он назначается основной катушкой задания.
- **Решение:** Использовать `spool_id = job_in.spool_id or allocations[0].spool_id`.
- **Приоритет:** **Medium** | **Сложность:** Минимальная.

#### [BUG-BE-05] Расхождение копеек из-за раздельного округления составляющих
- **Файл:** [`src/print_pilot/services/job_service.py:40-41`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/job_service.py#L40-L41)
- **Суть проблемы:** Составляющие стоимости (`cost_filament`, `cost_machine`, `cost_electricity`) округляются по отдельности, а общая стоимость считается как округление суммы неокруглённых чисел:
  ```python
  "cost_total": round(filament + machine + energy, 2)
  ```
  При значениях $1.004 + 2.004 + 3.004 = 6.012$ компоненты равны $1.00, 2.00, 3.00$, а общая сумма — $6.01$, что нарушает баланс в отчётах.
- **Решение:** Считать `cost_total` как сумму уже округлённых составляющих.
- **Приоритет:** **Low** | **Сложность:** Минимальная.

---

### 4.2. Дефекты клиентского кода (Frontend)

#### [BUG-FE-01] Падение при сортировке катушек: `window.filterSpools is not a function`
- **Файл:** [`src/print_pilot/static/index.html:204`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/index.html#L204)
- **Суть проблемы:** В HTML выпадающего списка сортировки прописан обработчик `onchange="window.filterSpools()"`. В скриптах `app.js` и `spools.js` функция `filterSpools` **не объявлена**.
- **Влияние:** Сортировка катушек не работает, консоль браузера регистрирует `Uncaught TypeError`.
- **Решение:** Объявить функцию `window.filterSpools = () => renderSpoolGrid(AppState);` в `app.js`.
- **Приоритет:** **High** | **Сложность:** Минимальная (1 строка).

#### [BUG-FE-02] Блокировка отправки модальных форм из-за скрытых невалидных полей
- **Файлы:** [`src/print_pilot/static/js/printers.js:567-624`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/printers.js#L567-L624), [`src/print_pilot/static/js/spools.js:531-584`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/spools.js#L531-L584)
- **Суть проблемы:** В многошаговых мастерах (шаги 1–3) поля помечаются атрибутом `required`. Пользователь может нажать «Далее» и перейти на шаг 3 без заполнения шага 1. При клике на финальную кнопку отправки браузер выполняет constraint-валидацию, пытается установить фокус на незаполненное поле шага 1, но поскольку шаг скрыт (`class="hidden"`), браузер блокирует отправку с ошибкой:
  `An invalid form control with name='' is not focusable`.
- **Влияние:** Форма визуально зависает, кнопка отправки не реагирует, пользователь не понимает причину ошибки.
- **Решение:** При нажатии «Далее» вызывать `form.reportValidity()` только для инпутов текущего активного шага, запрещая переход вперед при ошибках.
- **Приоритет:** **Critical** | **Сложность:** Средняя.

#### [BUG-FE-03] Подстановка фиктивных данных (Mock Data) при ошибках парсинга 3MF
- **Файл:** [`src/print_pilot/static/js/print_ops.js:180-205`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/print_ops.js#L180-L205)
- **Суть проблемы:** Если бэкенд возвращает ошибку разбора файла `.3mf`, клиентский код подставляет захардкоженные тестовые данные (55 г PLA + 30 г PETG).
- **Влияние:** Если пользователь нажимает «Списать расход», приложение списывает фиктивный вес с реальных катушек на складе.
- **Решение:** Полностью удалить генерацию mock-данных; при сбое парсинга выводить алерт и переключать форму в режим ручного ввода.
- **Приоритет:** **Critical** | **Сложность:** Низкая.

#### [BUG-FE-04] Деструктивное фоновое обновление DOM каждые 12 секунд
- **Файл:** [`src/print_pilot/static/js/app.js:265-369`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/app.js#L265-L369)
- **Суть проблемы:** Каждые 12 секунд таймер `telemetryIntervalId` выполняет пакет из 8 GET-запросов и N POST-запросов синхронизации, после чего вызывает `renderAllViews()`. Функция перезаписывает `.innerHTML` сетки катушек, парка станков, задач ТО и таблицы печатей, даже если пользователь находится на другой вкладке или взаимодействует с карточкой.
- **Влияние:** Сброс фокуса клавиатуры, мерцание DOM, сброс скролла и микрофризы интерфейса.
- **Решение:** Опрашивать только телеметрию активных сетевых принтеров; обновлять исключительно бейджи и виджет активной вкладки без тотальной перезаписи всей страницы.
- **Приоритет:** **High** | **Сложность:** Средняя.

#### [BUG-FE-05] Холостой трекинг `pointermove` 60 FPS на выключенных CSS-эффектах
- **Файл:** [`src/print_pilot/static/js/kokonut_ui.js:10-39`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/js/kokonut_ui.js#L10-L39) и [`src/print_pilot/static/css/cockpit.css:79`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/static/css/cockpit.css#L79)
- **Суть проблемы:** Скрипт слушает событие `pointermove` на всём `document`, на каждый кадр пересчитывая `getBoundingClientRect()` для карточек и мутируя CSS-переменные `--mouse-x`/`--mouse-y`. При этом в `cockpit.css` псевдоэлемент подсветки отключён правилом `display: none !important;`.
- **Влияние:** Бесполезный расход CPU и батареи мобильных устройств на холостые пересчёты стилей.
- **Решение:** Удалить или отключить слушатель `initDelegatedSpotlight`.
- **Приоритет:** **Medium** | **Сложность:** Минимальная.

---

## 5. UI/UX Audit (Пользовательский интерфейс и дизайн-система)

Визуальный аудит проводился на живом экземпляре PrintPilot Studio через протокол автоматизации браузера Edge CDP в разрешениях **1360×860 (десктоп)** и **390×844 (мобильный)**. Зафиксировано 10 эталонных снимков экранов (сохранены в каталоге [`artifacts/audit_2026_11_03/`](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/)).

### 5.1. Анализ визуальных материалов

#### Экран 1: Катушки (Светлая тема по умолчанию)
![Катушки — Светлая тема](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/01_spools_dark.png)
- **Наблюдение:** При начальной загрузке приложение открывается в светлой теме, хотя кнопка в сайдбаре отображает «🌙 Тёмная тема».
- **Проблема AI-generated UI:** Заголовок секции предваряется огромным баннером «МЕСТО ДЛЯ ВАШИХ ИДЕЙ. Все катушки, цвета и остатки — под рукой» с декоративным сиреневым кругом. В рабочем инженерном инструменте такой баннер выглядит как лендинг и отнимает 140 пикселей полезной высоты.
- **Плотность данных:** Ниже баннера расположен блок диаграммы запасов филамента высотой 220 пикселей. В результате сами катушки оказываются в нижней трети экрана, требуя вертикального скролла на стандартном разрешении ноутбука (1366×768).

#### Экран 2: Парк станков (Принтеры)
![Принтеры](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/03_printers_dark.png)
- **Проблема дублирования CTA:** На одном экране присутствуют **две одинаковые основные кнопки добавления принтера**:
  1. Фиолетовая кнопка в правом верхнем углу шапки: «Добавить принтер».
  2. Бирюзовая кнопка внутри плашки телеметрии: «+ Добавить принтер».
  Это нарушает паттерны визуальной иерархии и путает пользователя.
- **Маркетинговый слоган:** Баннер «Каждый принтер на виду» с декоративной иконкой бабочки/символа Cmd также расходует вертикальное пространство.
- **Регламенты ТО:** Таблица «Регламентные задачи ТО» полностью вытеснена за нижний край окна. Пользователь не видит критических алертов ТО без прокрутки вниз.

#### Экран 3: Печать и Задания (Print Ops)
![Печать и Задания](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/04_print_ops_dark.png)
- **Слоган:** Баннер «От идеи к готовой детали. Загрузите файл, проверьте расход и сохраните результат».
- **Компоновка:** Двухколоночный макет разделяет калькулятор печати (слева) и журнал печати (справа). Карточка дропзоны файлов и предпросмотра расхода скомпонована хорошо, однако предпросмотр себестоимости («IMPACT PREVIEW») расположен в самом низу левой колонки.

#### Экран 4: Переключение темы на Тёмную (Obsidian Studio)
![Катушки — Тёмная тема](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/07_spools_light.png)
- **Цветовой контраст:** В тёмной теме (`#0B0F17`) контраст карточек и читаемость бейджей значительно выше, чем в светлой теме.
- **Дефект Chart.js:** При переключении темы цвет границ секторов диаграммы катушек (`borderColor`) не обновляется, сохраняя светлые зазоры.

#### Экран 5: Мобильная адаптивность (390×844)
![Катушки — Мобильный](file:///z:/PROGRAMS/3D_Printing/print-pilot/artifacts/audit_2026_11_03/08_spools_mobile_light.png)
- **Навигация:** Верхняя горизонтальная панель табов обрезает текст («Катушки», «Принтеры», «Печать», «Истор…»).
- **Критический дефект мобильного UX:** Баннер «Место для ваших идей» занимает 45% видимого экрана смартфона. Пользователь видит только заголовок и свернутую плашку аналитики, а физические катушки находятся на два экрана ниже.

### 5.2. Доступность (A11y / WCAG 2.2)
Инструментальная проверка DOM выявила систематические нарушения:
1. **Кнопки без доступного имени (9 элементов):** Все кнопки закрытия диалоговых окон (`modal-close`) содержат исключительно SVG-иконку крестика без `aria-label="Закрыть"` или текстового содержимого. Скринридер озвучивает их как безымянные «button».
2. **Элементы форм без меток (14 инпутов):** Поля выбора валюты (`#pref-currency`), сортировки (`#spool-sort-select`), файл ресторинга (`#restore-file`) и параметры подключения принтера не связаны с тегами `<label for="...">` и не имеют атрибутов `aria-label`.
3. **Отсутствие Focus Trap в модальных окнах:** При открытии модального окна нажатие клавиши `Tab` позволяет фокусу клавиатуры уходить на элементы подложки позади оверлея.
4. **Закрытие по клику на оверлей:** Клик по темному фону вокруг модального окна не закрывает его, нарушая общепринятую эргономику веб-интерфейсов.

### 5.3. Направление редизайна: Профессиональный минимализм
1. **Полный отказ от hero-слоганов:** Удалить рекламные блоки («Место для ваших идей», «Каждый принтер на виду» и т. д.). На их месте разместить компактную статусную строку с контекстными фильтрами и ключевыми метриками в одну линию (высота 36–40 px вместо 140 px).
2. **Единая точка входа для действий:** Убрать дублирующиеся кнопки «Добавить принтер» и закрепить единственный Primary CTA в контекстной шапке страницы.
3. **Плотная компоновка инвентаря:** Использовать переключатель режимов отображения катушек (сетка карточек / компактная таблица с сортировкой по столбцам).
4. **Устранение войны специфичности стилей:** Очистить `cockpit.css` от 30+ директив `!important`, переведя кастомные классы в структуру `@layer components` Tailwind CSS.

---

## 6. Security & Reliability (Безопасность и надёжность)

### Матрица уязвимостей безопасности

| ID | Тип уязвимости | Уровень | Файл и строка | Описание и вектор эксплуатации |
|---|---|:---:|---|---|
| **SEC-01** | SSRF / Port Scanning | **HIGH** | [`telemetry_service.py:20-41`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/telemetry_service.py#L20-L41) | Эндпоинт `/printers/{id}/test-connection` принимает произвольный IP/порт. Изолированный opener делает HTTP-запрос и возвращает сырой ответ или ошибку сокета, позволяя сканировать внутреннюю сеть и атаковать метаданные облака (`169.254.169.254`). |
| **SEC-02** | Webhook SSRF | **HIGH** | [`notification_service.py:89`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/notification_service.py#L89) | Тестовая отправка нотификаций (`POST /notifications/test`) без валидации адреса шлёт произвольный POST-запрос на указанный URL, включая локальные ресурсы. |
| **SEC-03** | Plaintext Secrets Leak | **HIGH** | [`backup_service.py:28-36`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/backup_service.py#L28-L36) | `GET /backup` выгружает незашифрованный JSON со всеми API-ключами принтеров и токеном Telegram-бота. `GET /settings/notifications` возвращает токен без маскирования. |
| **SEC-04** | CSRF / DNS Rebinding | **HIGH** | [`app.py:71-82`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/app.py#L71-L82) | Приложение полагается только на проверку loopback-IP клиента. Внешний сайт через вредоносный JS или DNS Rebinding может послать `POST /backup/restore` и перезаписать базу. |
| **SEC-05** | XML Entity Expansion / DoS | **MEDIUM** | [`slicer_parser.py:928`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/slicer_parser.py#L928) | В 3MF XML-файлы конфигурации парсятся стандартным `xml.etree.ElementTree`, уязвимым к квадратичному расширению сущностей и потреблению памяти. |
| **SEC-06** | SQLite Locking Contention | **MEDIUM** | [`database.py:16-22`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/core/database.py#L16-L22) | Отсутствует `PRAGMA busy_timeout`. При конкурентной записи немедленно выбрасывается `sqlite3.OperationalError: database is locked`. |
| **SEC-07** | Lost Update в списании | **MEDIUM** | [`spool_service.py:105-121`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/spool_service.py#L105-L121) | Метод `deduct_filament` вычитывает модель в память и обновляет поле без условного SQL-запроса, допуская потерю данных при параллельных вызовах. |
| **SEC-08** | Рассинхронизация настроек | **MEDIUM** | [`backup_service.py:98-115`](file:///z:/PROGRAMS/3D_Printing/print-pilot/src/print_pilot/services/backup_service.py#L98-L115) | Файлы `workshop.json` и `notifications.json` не входят в транзакцию SQLite. Сбой питания во время ресторинга оставляет систему в рассогласованном состоянии. |

---

## 7. Test Results (Результаты тестирования)

В рамках аудита были выполнены все доступные автоматизированные тесты без модификации кодовой базы и рабочей пользовательской БД:

```text
============================= test session starts =============================
platform win32 -- Python 3.12.10, pytest-9.1.1, pluggy-1.7.0
rootdir: Z:\PROGRAMS\3D_Printing\print-pilot
configfile: pyproject.toml
testpaths: tests
plugins: anyio-4.15.1
collected 103 items

tests\test_backend_audit_fixes.py ..........                             [  9%]
tests\test_full_lifecycle_clean.py ........                              [ 17%]
tests\test_maintenance.py ....                                           [ 21%]
tests\test_print_jobs.py ..............                                  [ 34%]
tests\test_printer_deletion.py ....                                      [ 38%]
tests\test_slicer_parser.py ......................                       [ 60%]
tests\test_spool_vault.py .......                                        [ 66%]
tests\test_studio_upgrade.py ..................                          [ 84%]
tests\test_telemetry_notifications.py ..........                         [ 94%]
tests\test_vpn_proxy_isolation.py ......                                 [100%]

======================= 103 passed, 1 warning in 4.33s ========================
```

Фронтенд-тесты (`npm test`):
```text
✔ maintenance failure keeps status and never shows success (4.9ms)
✔ weigh failure preserves persisted weight (1.7ms)
✔ connection test checks connected flag and unsaved host (1.2ms)
✔ rendered printer names and filenames are escaped (0.9ms)
✔ concurrent clicks dispatch one maintenance request (23.9ms)
✔ untrusted CSS colours and SVG previews are rejected (0.4ms)
ℹ pass 6, fail 0, duration 77ms
```

### Пробелы в тестовом покрытии (Testing Gaps)
1. **Отсутствие E2E Playwright тестов:** Фронтенд тестируется синтетическими Node.js юнит-тестами с заглушками DOM. Из-за этого ошибка отсутствующей функции `window.filterSpools` и блокировка мастеров шагов 1–3 не были обнаружены тестами.
2. **Отсутствие тестов на конкурентность SQLite под нагрузкой:** Все тесты используют `:memory:` базу данных с пулом `StaticPool`, что маскирует реальные проблемы взаимной блокировки файловой базы SQLite на диске.
3. **Отсутствие проверок безопасности:** Нет тестов на CSRF-заголовки, DNS Rebinding, фильтрацию SSRF адресов и маскирование секретов.

---

## 8. Bambu Lab P1S + AMS Integration Readiness

Оценка архитектурной готовности PrintPilot к интеграции с Bambu Lab P1S и системой автоподачи AMS:

### 8.1. Подтверждённые технические возможности (Protocol Facts)
- **Транспортный протокол:** В режиме локальной сети (LAN Mode) принтеры Bambu Lab открывают брокер **MQTT over TLS** на порту **8883**.
- **Аутентификация:** Имя пользователя фиксировано — `bblp`, пароль — 8-значный LAN Access Code, генерируемый на экране принтера. Сертификат TLS самоподписанный (`ssl.CERT_NONE` на стороне клиента).
- **Потоки телеметрии:** Принтер непрерывно публикует состояние в топик `device/{serial_number}/report`.
- **Доступные метрики телеметрии:**
  - Состояние печати: `gcode_state` (`IDLE`, `RUNNING`, `PAUSE`, `FINISH`, `FAILED`).
  - Прогресс и время: `mc_percent`, `mc_remaining_time` (в минутах), текущий слой `layer_num` из `total_layer_num`.
  - Температуры: `nozzle_temper`, `nozzle_target_temper`, `bed_temper`, `bed_target_temper`, `chamber_temper`.
  - Файл: `subtask_name` (имя 3MF-проекта).
- **Данные AMS:** Массив `ams.ams[]` содержит информацию о 4 слотах на модуль:
  - `tray_type` (тип пластика: PLA, PETG, ABS, PA-CF),
  - `tray_color` (8-значный hex цвета в RGBA),
  - `tray_sub_brands` (бренд филамента),
  - `tray_now` (активный слот, подающий пластик в экструдер в текущий момент).

### 8.2. Ограничения протокола и аппаратные нюансы
1. **Принтер не сообщает точный расход в граммах:** Прошивка Bambu Lab знает только процент выполнения и текущий активный слот AMS. Для списания точной массы PrintPilot обязан сопоставлять `subtask_name` с предварительно распарсенным через `Fast3MFParser` файлом проекта.
2. **Сторонние катушки без RFID:** Для фирменного пластика Bambu с RFID чипом принтер передаёт приблизительный остаток (`remain`). Для любых сторонних катушек поле `remain` возвращает `-1` или нулевое значение; физический учёт остатка сторонних катушек возможен только через базу PrintPilot.
3. **Обрывы соединений:** Bambu закрывает сессии MQTT при перезагрузке, переходе в спящий режим и нестабильном Wi-Fi. Требуется устойчивый фоновый клиент с автореконнектом.

### 8.3. Архитектурные разрывы в текущей версии PrintPilot
- **Несоответствие модели данных:** Модель `Printer` в `models.py` не имеет поля `serial_number`, без которого невозможно подписаться на топик `device/{serial}/report`.
- **Отсутствие сущностей AMS:** В базе данных нет таблиц `AmsUnit` и `AmsSlot` для хранения связи слота AMS с катушкой из хранилища.
- **Синхронная модель против Push-потока:** Текущий `telemetry_service.py` построен на синхронном HTTP GET опросе через `urllib`. Для Bambu необходим асинхронный фоновый демон на базе `asyncio-mqtt` / `paho-mqtt`, поддерживающий постоянное TLS-соединение.

---

## 9. Документация (Анализ расхождений)

Сопоставление документации проекта (`README.md`, `DOCUMENTATION.md`, `docs/ROADMAP.md`, `docs/STUDIO_UPDATE.md`) с фактической реализацией выявило следующие расхождения:

1. **Заявления об автоматических алертах:** В `ROADMAP.md` (п. v0.3.0) заявлено: `Event Triggers: Automated alerts on print completion`. Фактически оповещение о завершении печати отправляется **только при ручной отправке формы** `POST /api/v1/jobs`. Опрос телеметрии не содержит триггера перехода статусов и не отправляет уведомлений.
2. **Заявления о потоковом чтении 3MF:** В `DOCUMENTATION.md` утверждается, что парсер читает файлы без полной буферизации («reading first/last 64 KB without full file buffering»). Однако в `routes.py:440` роут `POST /preflight/parse` читает до 100 МБ в оперативную память через `await file.read()`.
3. **Сигнатура расчёта стоимости:** `DOCUMENTATION.md` описывает формулу себестоимости и утверждает, что расчёт происходит строго на сервере. При этом в коде `job_service.py` метод `log_job` по умолчанию выключает ставку станка и электричество.
4. **Хранилище настроек:** В документации заявлена транзакционность всех изменений. Фактически `workshop.json` и `notifications.json` живут отдельно от транзакций SQLite.

---

## 10. Prioritized Recommendations (Приоритизированный план)

### Приоритет: CRITICAL (Устранить в первую очередь)
1. **[SEC-04] Защита от CSRF и проверка заголовка Host:** Добавить в `app.py` проверку заголовков `Origin` / `Sec-Fetch-Site` на всех мутирующих запросах (`POST`, `PATCH`, `DELETE`) и валидацию `Host`, чтобы внешние вкладки браузера не могли взаимодействовать с локальным API.
2. **[BUG-FE-02] Валидация шагов в мастерах форм:** Внедрить пошаговую проверку `reportValidity()` в `printers.js` и `spools.js` перед переключением шагов, ликвидировав ошибку «An invalid form control is not focusable».
3. **[BUG-FE-03] Удаление поддельных 3MF Mock Data:** Исключить генерацию фиктивного веса (55г/30г) в `print_ops.js` при сбоях парсера.
4. **[BUG-BE-01] Исправление дефолтов в `JobService.log_job`:** Установить `machine_hourly_rate=None` и `electricity=True` в сигнатуре метода.

### Приоритет: HIGH (Высокая важность для стабильности и безопасности)
5. **[SEC-01, SEC-02] Защита от SSRF в телеметрии и вебхуках:** Блокировать запросы к приватным диапазонам (`127.0.0.0/8`, `169.254.0.0/16`, `10.0.0.0/8`, `192.168.0.0/16`) в эндпоинтах `test-connection` и `notifications/test`, если не выставлен явный разрешающий флаг в `.env`.
6. **[SEC-03] Маскирование токенов и защита бэкапов:** Создать модель `NotificationSettingsPublic` с маскированием токена Telegram; добавить подтверждение паролем/ключом для скачивания бэкапа.
7. **[SEC-06] Настройка `PRAGMA busy_timeout = 15000`:** Предотвратить сбои `database is locked` при одновременной работе фоновых задач и UI.
8. **[BUG-BE-03] Устранение N+1 коммитов в `list_printer_tasks`:** Перенести `session.commit()` за пределы цикла обновления статусов ТО.
9. **[BUG-FE-01] Регистрация `window.filterSpools`:** Устранить JavaScript-ошибку при сортировке катушек.
10. **[BUG-FE-04] Оптимизация 12-секундного поллинга:** Прекратить полную перезапись DOM через `.innerHTML`; обновлять только данные активной вкладки.

### Приоритет: MEDIUM (Качество кода, производительность и UX)
11. **[UI/UX] Ликвидация hero-слоганов:** Удалить рекламные блоки «Место для ваших идей» и баннеры-заглушки для возврата 30–40% вертикального пространства на десктопе и мобильных.
12. **[A11y] Исправление доступности:** Добавить `aria-label` для кнопок закрытия модальных окон, связать поля форм с `<label>` и настроить закрытие модалок по клику на оверлей.
13. **[BUG-BE-02] Коррекция начальной наработки ТО 0 ч:** Обрабатывать значение `0.0` как валидную наработку на момент проведения обслуживания.
14. **[BUG-BE-05] Унификация округления себестоимости:** Обеспечить строгое совпадение суммы округлённых компонент с итогом.
15. **[SEC-05] Безопасный парсинг XML:** Подключить библиотеку `defusedxml` для защиты от DoS при разборе 3MF.
16. **[FE-Arch] Разделение `printers.js` и `maintenance.js`:** Вынести логику регламентов ТО из монолитного файла `printers.js` (990 строк).

### Приоритет: LOW (Технический долг и эстетика)
17. **[Style] Очистка CSS:** Избавиться от 30+ директив `!important` в `cockpit.css`.
18. **[Cleanup] Удаление неиспользуемого кода:** Удалить неиспользуемую функцию `JobService.calculate_job_cost` и холостой слушатель `pointermove` в `kokonut_ui.js`.
19. **[DB Indexes] Индексирование внешних ключей:** Добавить `index=True` на `printer_id`, `spool_id`, `timestamp`.

---

## 11. Proposed Development Stages (Рекомендуемые этапы развития)

```mermaid
flowchart LR
    S1["Этап 1: Стабилизация и безопасность (Hotfixes)"] --> S2["Этап 2: Эргономика UI/UX и A11y"]
    S2 --> S3["Этап 3: Полноценная интеграция Bambu Lab"]
    S3 --> S4["Этап 4: Автоматизация мастерской и фермы"]
```

### Этап 1: Стабилизация, целостность данных и безопасность (1–2 недели)
- **Цель:** Устранить блокирующие дефекты, закрыть уязвимости SSRF/CSRF, предотвратить порчу данных и блокировки БД.
- **Ключевые задачи:**
  - Внедрение `Origin`/`Sec-Fetch-Site` проверок в FastAPI.
  - Установка `PRAGMA busy_timeout = 15000` в SQLite.
  - Пошаговая валидация мастеров добавления оборудования и катушек.
  - Исправление дефолтов расчёта себестоимости в `JobService.log_job`.
  - Удаление mock-данных при ошибках 3MF.
  - Добавление `defusedxml` и фильтрация приватных адресов при сетевых запросах.
  - Оптимизация N+1 коммитов в сервисе ТО.

### Этап 2: Рефакторинг интерфейса и профессиональный минимализм (2 недели)
- **Цель:** Превратить приложение в плотный, информативный инструмент управления мастерской.
- **Ключевые задачи:**
  - Удаление баннеров с лозунгами, освобождение вертикального пространства.
  - Разделение `printers.js` и `maintenance.js`.
  - Замена глобальных функций `window.*` на декларативную обработку событий (`data-action`).
  - Устранение деструктивного 12-секундного перерендера DOM.
  - Исправление контраста и багов обновления диаграммы Chart.js при смене темы.
  - Реализация полного соответствия WCAG 2.2 (доступные имена кнопок, фокус-ловушки, клик по бекдропу).
  - Внедрение сквозных E2E-тестов на базе Playwright.

### Этап 3: Асинхронный модуль интеграции Bambu Lab P1S + AMS (3–4 недели)
- **Цель:** Бесшовное автоматическое подключение принтера Bambu Lab в локальной сети.
- **Ключевые задачи:**
  - Расширение моделей: добавление `serial_number` в `Printer`, создание таблиц `AmsUnit` и `AmsSlot`.
  - Разработка фонового демона на базе `paho-mqtt` / `asyncio-mqtt` с поддержкой TLS 8883 и LAN Access Code.
  - Обработка топика `device/{serial}/report` и нормализация состояний (`mc_percent`, температуры, активный слот).
  - Алгоритм авто-сопоставления катушек из хранилища со слотами AMS по цвету и типу материала.
  - Реализация детектора завершения печати: при переходе в `FINISH` автоматически формировать проект задания печати и отправлять уведомление.

### Этап 4: Расширенные возможности мастерской (v1.0.0)
- **Цель:** Инструменты для продвинутых мейкеров и коммерческих заказов.
- **Ключевые задачи:**
  - Генерация и печать QR/штрихкодов для физической маркировки катушек на полках.
  - Калькулятор коммерческой стоимости (учёт брака, пост-обработки, наценки и выставления счетов клиентам).
  - Очередь печати и планировщик столов.
  - Экспорт аналитики и отчётов о расходе материалов за период.
