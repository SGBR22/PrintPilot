# Карта проекта PrintPilot Studio (PROJECT MAP)

**Версия проекта:** 0.4.2  
**Назначение:** Локальный инженерный кокпит для управления мастерской 3D-печати, учёта парка катушек (Spool Vault), префлайта слайсеров (Bambu Studio / OrcaSlicer) и прямой телеметрии Bambu Lab P1S + AMS.

---

## 1. Общая архитектура системы

```mermaid
flowchart TD
    subgraph Client["Клиентский интерфейс (Browser / Webview)"]
        UI["Инженерный кокпит (SPA JS ES Modules)\n• Dashboard (KPI, Telemetry, Radar)\n• Spools Vault (Grid / Table)\n• Fleet Hub (P1S, AMS 4-slot)\n• Print Ops Preflight\n• History & Maintenance"]
    end

    subgraph Backend["FastAPI Backend (Python 3.11+)"]
        API["REST API Router (`/api/v1/*`)"]
        
        subgraph Services["Сервисный слой (`services/`)"]
            BambuService["Bambu Lab Service\n• Local TLS MQTT Client (Port 8883)\n• Cloud Mode compatible (Bambu Handy ok)\n• AMS 4-Tray Decoder\n• Reconnect & Telemetry Cache"]
            SlicerService["Slicer & Automation Service\n• Bambu/Orca 3MF archive parser\n• Multi-material & AMS tray mapper\n• Deduplication & partial usage guard"]
            SpoolService["Spool Vault Service\n• Stock tracking & Tare deduction\n• Movement journal"]
            MaintService["Maintenance Service\n• Dual scale (Hours & Days)\n• Interval calculator"]
            NotifyService["Notification Service\n• Telegram & Webhook channels"]
        end

        subgraph Core["Ядро и хранилище (`core/`)"]
            DB["SQLite Engine (WAL Mode, Busy Timeout 5s)\n• `data/print_pilot.db`\n• SQLModel / SQLAlchemy ORM"]
            Models["Domain Models (`models.py`)"]
        end
    end

    subgraph Hardware["Оборудование и слайсеры"]
        P1S["Bambu Lab P1S + AMS\n(Port 8883 TLS MQTT, bblp/AccessCode)"]
        Slicers["Bambu Studio / OrcaSlicer\n(Exported 3MF / G-code with slice_info)"]
    end

    UI <-->|HTTP / REST JSON| API
    API --> Services
    Services --> Core
    BambuService <-->|Local TLS MQTT 8883| P1S
    Slicers -.->|Dropzone 3MF| API
```

---

## 2. Структура каталогов и файлов

```text
print-pilot/
├── AGENTS.md                          # Инструкции и правила для ИИ-агентов
├── pyproject.toml                     # Метаданные пакета Python (v0.4.2)
├── package.json                       # Сборка фронтенда (Tailwind, Lucide)
├── tailwind.config.cjs                # Конфигурация Tailwind CSS
├── PrintPilot.vbs                     # Фоновый запуск Windows без консольного окна
├── run.bat / run.ps1                  # Скрипты запуска приложения для Windows
├── Dockerfile / docker-compose.yml    # Контейнеризация для автономных серверов
├── docs/                              # Документация проекта
│   ├── PROJECT_MAP.md                 # Актуальная архитектурная карта (этот файл)
│   ├── DOCUMENTATION.md               # Техническое руководство
│   ├── adr/                           # Архитектурные решения (ADR)
│   └── reports/                       # Отчёты по этапам разработки и аудита
│       ├── AUDIT_REPORT.md            # Отчёт комплексного аудита v0.4.0
│       ├── STABILIZATION_REPORT.md    # Отчёт стабилизации v0.4.1
│       ├── UI_REDESIGN_REPORT.md      # Отчёт редизайна Stage 2
│       ├── VISUAL_REFINEMENT_REPORT.md# Отчёт доработки визуала v0.4.2
│       ├── BAMBU_INTEGRATION_REPORT.md# Отчёт по интеграции Bambu Lab P1S + AMS
│       ├── SLICER_INTEGRATION_REPORT.md# Отчёт по интеграции Bambu Studio / OrcaSlicer
│       ├── PROJECT_REORGANIZATION_REPORT.md # Отчёт по оптимизации файлов
│       └── DEVELOPMENT_REPORT.md      # Итоговый сводный отчёт разработки
├── data/                              # Рабочие данные приложения
│   ├── print_pilot.db                 # Основная база данных SQLite (WAL)
│   └── notifications.json             # Настройки каналов оповещений
├── backups/                           # Резервные копии БД и снимков версий
├── scripts/                           # Утилиты сборки и установки
│   ├── create_desktop_shortcut.ps1    # Ярлык на рабочем столе
│   └── copy_frontend_vendor.cjs       # Синхронизация vendor-библиотек
├── src/                               # Исходный код приложения
│   └── print_pilot/
│       ├── __init__.py / __main__.py  # Точки входа модуля
│       ├── app.py                     # Инициализация FastAPI приложения и middleware
│       ├── config.py                  # Настройки окружения (Pydantic Settings)
│       ├── launcher.py                # Лаунчер рабочего стола Windows и трей
│       ├── core/                      # Ядро приложения
│       │   ├── database.py            # Подключение SQLite, WAL-режим, контекст сессий
│       │   └── models.py              # Доменные сущности SQLModel
│       ├── api/                       # REST API
│       │   └── routes.py              # Эндпоинты (катушки, станки, печать, ТО, бэкапы)
│       ├── services/                  # Бизнес-логика
│       │   ├── bambu_client.py        # TLS MQTT клиент Bambu Lab P1S
│       │   ├── bambu_service.py       # Менеджер подключения и парсер телеметрии
│       │   ├── slicer_parser.py       # Парсер 3MF/G-code (Bambu Studio, Orca, Prusa)
│       │   ├── print_automation.py    # Автоматизация заданий и списания катушек
│       │   ├── spool_service.py       # Управление катушками и журнал движений
│       │   ├── maintenance_service.py # Расчёт интервалов и наработки регламентов
│       │   ├── telemetry_service.py   # Мониторинг температур и опрос принтеров
│       │   ├── backup_service.py      # Создание и восстановление zip-бэкапов
│       │   └── notification_service.py# Оповещения в Telegram и Webhook
│       └── static/                    # Клиентские ресурсы (SPA)
│           ├── index.html             # Оболочка: рейка, верхняя панель, тулбар раздела, строка состояния + экраны v0.4
│           ├── styleguide.html        # Витрина токенов и компонентов (dev, вне навигации)
│           ├── fonts/                 # Inter, JetBrains Mono (woff2, OFL)
│           ├── icons/sprite.svg       # Иконочный спрайт (`pp-*`)
│           ├── css/
│           │   ├── tokens.css         # Токены `--pp-*`, обе темы, плотность, движение
│           │   ├── base.css           # Шрифты, сброс, типографика, фокус, reduced-motion
│           │   ├── layout.css         # Оболочка: рейка 64→232 px, верхняя панель, тулбар, строка состояния, переходы страниц
│           │   ├── components/
│           │   │   ├── controls.css   # Кнопки, чипы, поля, сегменты, вкладки, kbd
│           │   │   └── dialog.css     # `<dialog>` и палитра команд
│           │   ├── cockpit.css        # Старая тема v0.4 (удаляется на этапе 9)
│           │   └── tailwind.css       # Скомпилированные стили Tailwind
│           ├── js/
│           │   ├── app.js             # Старт SPA, роутер → экраны v0.4, синхронизация данных, `switchTab` (обёртка)
│           │   ├── core/
│           │   │   ├── router.js      # Hash-роутер: `#/`, `#/printers[/{id}]`, `#/materials`, `#/jobs[?tab=history]`, `#/settings/{section}`
│           │   │   ├── prefs.js       # Тема, плотность, рейка в localStorage (без исключений)
│           │   │   ├── format.js      # «3 с назад», свежесть телеметрии по `last_seen`/`is_online`
│           │   │   └── dom.js         # `h()` (без innerHTML), иконки спрайта, делегирование событий
│           │   ├── ui/
│           │   │   ├── transition.js  # View Transitions с запасным вариантом и страховочным таймером
│           │   │   ├── dialog.js      # Обёртка над `<dialog>`, `confirmDialog`
│           │   │   ├── palette.js     # Палитра команд Ctrl+K (фильтр + виджет)
│           │   │   └── statusbar.js   # Обновление строки состояния (БД, телеметрия, тема, плотность)
│           │   ├── views/
│           │   │   ├── shell.js       # Рейка, тулбар раздела, заголовок, горячие клавиши, тема/плотность
│           │   │   └── commands.js    # Источник команд палитры (переходы, действия, принтеры, катушки)
│           │   ├── api.js             # HTTP-клиент к REST API
│           │   ├── dashboard.js       # Дашборд (v0.4; переписывается на этапе 4)
│           │   ├── printers.js        # Парк, AMS, привязка P1S (v0.4; этап 5)
│           │   ├── printer_details.js # Окно принтера: температуры, стол, AMS, камера (v0.4; этап 5)
│           │   ├── spools.js          # Каталог катушек (v0.4; этап 6)
│           │   ├── print_ops.js       # Префлайт печати, дропзона 3MF, калькулятор (v0.4; этап 7)
│           │   ├── workspace.js       # История, настройки, тарифы, бэкапы (v0.4; этап 8)
│           │   └── kokonut_ui.js      # Модалки и тосты v0.4
│           └── vendor/                # Локальные вендорные библиотеки (anime, chart, lucide)
└── tests/                             # Автоматические тесты
    ├── conftest.py                    # Фикстуры тестовой БД в памяти
    ├── bambu/                         # Bambu P1S, AMS, облако, декодер, аналитика принтера
    ├── slicer/                        # Парсинг 3MF / G-code, Bambu Studio, OrcaSlicer
    ├── workshop/                      # Катушки, задания, ТО, удаление принтеров, уведомления
    ├── core/                          # БД, конкурентность, аудит, стабилизация, VPN/proxy
    └── frontend/                      # Тесты фронтенда (Node.js, `npm test`; стенд `harness/` на happy-dom)
        ├── shell_core.test.mjs        # router, format, prefs, dom
        ├── shell_ui.test.mjs          # dialog, transition, palette, statusbar, commands
        └── shell_view.test.mjs        # оболочка на реальном index.html
```

---

## 3. Модели данных и связи

- **`Printer`** — 3D-принтер (название, модель, кинематика, сопло, `connection_type`, IP, порт 8883, серийный номер, Access Code, статус онлайн/офлайн, фактические и целевые температуры, наработка моточасов, данные AMS).
- **`Spool`** — катушка филамента (производитель, полимер, цвет HEX, нетто, вес тары, остаток грамм, цена за кг, температуры печати, сушка, привязка к слоту AMS).
- **`StockMovement`** — журнал движения сырья (списание на печать, ручная калибровка веса, приход новой катушки, идемпотентный токен операции).
- **`PrintJob`** — зафиксированное задание печати (имя модели, затраченное время, граммы пластика, рассчитанная себестоимость, статус `success` / `failed` / `cancelled`, привязка к станку и слотам AMS).
- **`MaintenanceTask`** — задача регламентного ТО (станок, тип регламента, интервал часов / дней, последняя наработка, статус `OK` / `SOON` / `OVERDUE`).
- **`MaintenanceEvent`** — историческая запись о выполненном обслуживании (дата, наработка, заметки).

---

## 4. Сетевые протоколы и порты

| Компонент / Сервис | Порт | Протокол | Назначение |
| :--- | :--- | :--- | :--- |
| **PrintPilot Web UI & API** | `8000` (дефолт) | HTTP / JSON | Локальный веб-интерфейс кокпита и REST API |
| **Bambu Lab P1S (Local TLS)** | `8883` | MQTT over TLS | Двусторонняя телеметрия станка и AMS (Cloud Mode сохраняется) |
| **Bambu Cloud MQTT** | `8883` | MQTT over TLS | Резервный канал через облако `us/eu.mqtt.bambulab.com` |
| **Klipper / Moonraker** | `7125` | HTTP / WS JSON | Альтернативное подключение станков Klipper |
| **OctoPrint** | `5000` | HTTP REST API | Альтернативное подключение станков с OctoPrint |
| **Частный VPN (WireGuard/Tailscale)** | — | Защищённый туннель | Безопасный мобильный доступ без публикации портов в интернет |
