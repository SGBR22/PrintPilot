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
├── scripts/                           # Утилиты верификации и сборки
│   ├── verify_stage2_ui.py            # Headless Edge CDP тест интерфейса
│   ├── test_frontend.cjs              # Тесты фронтенд-логики (Node.js)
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
│           ├── index.html             # Главная разметка кокпита
│           ├── css/
│           │   ├── cockpit.css        # Дизайн-система, токены, типографика (15px)
│           │   └── tailwind.css       # Скомпилированные стили Tailwind
│           ├── js/
│           │   ├── app.js             # Инициализация SPA, роутер вкладок, горячие клавиши
│           │   ├── api.js             # HTTP-клиент к REST API
│           │   ├── dashboard.js       # Дашборд, KPI (32px), телеметрия P1S, радар ТО
│           │   ├── printers.js        # Управление парком, 4 слота AMS, привязка P1S
│           │   ├── spools.js          # Каталог катушек (таблица / сетка), фильтры
│           │   ├── print_ops.js       # Префлайт печати, дропзона 3MF, калькулятор
│           │   └── workspace.js       # Настройки мастерской, тарифы, бэкапы
│           └── vendor/                # Локальные вендорные библиотеки (anime, chart, lucide)
└── tests/                             # Автоматические тесты (pytest)
    ├── conftest.py                    # Фикстуры тестовой БД в памяти
    ├── test_bambu_p1s_integration.py  # Тесты протокола Bambu P1S + AMS
    ├── test_slicer_bambu_orca.py      # Тесты парсинга 3MF Bambu/Orca и автосписания
    ├── test_data_integrity_and_concurrency.py # Конкурентность SQLite и валидация
    ├── test_backend_audit_fixes.py    # Тесты безопасности и стабилизации
    ├── test_maintenance.py            # Тесты регламентов ТО
    └── test_telemetry_notifications.py# Тесты мониторинга и оповещений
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
