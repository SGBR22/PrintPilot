# Отчёт по организации файлов и структуры проекта PrintPilot Studio

**Дата:** 03.11.2026  
**Версия:** 0.4.2  
**Команда:** Команда A (Project Architecture & Organization)

---

## 1. Инвентаризация и исходное состояние

До реорганизации в корневой директории проекта находились вперемешку:
- Скрипты запуска Windows (`PrintPilot.vbs`, `run.bat`, `run.ps1`)
- Конфигурации сборки фронтенда (`package.json`, `tailwind.config.cjs`)
- Аналитические отчёты предыдущих этапов (`AUDIT_REPORT.md`, `STABILIZATION_REPORT.md`, `UI_REDESIGN_REPORT.md`, `VISUAL_REFINEMENT_REPORT.md`)
- Документация (`ROADMAP.md`, `DOCUMENTATION.md`, `STUDIO_UPDATE.md`, `WORK_STATE.md`)
- Временные артефакты и скриншоты в корне `artifacts/`

### Принятые решения по организации каталогов:

1. **Единый каталог аналитики и отчётов (`docs/reports/`):**
   - Все отчёты аудита, стабилизации, дизайна и интеграции оборудования упорядочены в `docs/reports/`.
   - В корне сохранены только ключевые входные файлы: `README.md`, `AGENTS.md` (инструкции агентам), `pyproject.toml`, `package.json`, файлы запуска Windows.
2. **Изоляция пользовательских данных и бэкапов:**
   - База данных `print_pilot.db` и настройки уведомлений `notifications.json` строго локализованы в `data/`.
   - Автоматические и ручные бэкапы изолированы в каталоге `backups/`.
   - Тестовые прогоны (`pytest`) перенаправлены на БД в оперативной памяти (`sqlite:///:memory:`), исключая риск порчи или загрязнения реальных данных.
3. **Сохранение совместимости с Windows-лаунчером:**
   - Все пути к `src/print_pilot/launcher.py`, `PrintPilot.vbs`, `run.bat` сохранены и проверены. Приложение запускается в один клик без терминальных окон.

---

## 2. Карта перемещения файлов и очистка

| Файл / Каталог | Исходное положение | Новое положение / Статус | Обоснование |
| :--- | :--- | :--- | :--- |
| `AUDIT_REPORT.md` | Корень проекта | `docs/reports/AUDIT_REPORT.md` | Архивный отчёт комплексного аудита v0.4.0 |
| `STABILIZATION_REPORT.md` | Корень проекта | `docs/reports/STABILIZATION_REPORT.md` | Отчёт Этапа 1 (стабилизация) |
| `UI_REDESIGN_REPORT.md` | Корень проекта | `docs/reports/UI_REDESIGN_REPORT.md` | Отчёт Этапа 2 (UI/UX) |
| `VISUAL_REFINEMENT_REPORT.md` | Корень проекта | `docs/reports/VISUAL_REFINEMENT_REPORT.md` | Отчёт точечной доработки типографики |
| `BAMBU_INTEGRATION_REPORT.md` | Создан | `docs/reports/BAMBU_INTEGRATION_REPORT.md` | Отчёт интеграции P1S + AMS |
| `SLICER_INTEGRATION_REPORT.md` | Создан | `docs/reports/SLICER_INTEGRATION_REPORT.md` | Отчёт интеграции Bambu/Orca слайсеров |
| `DEVELOPMENT_REPORT.md` | Создан | `docs/reports/DEVELOPMENT_REPORT.md` | Итоговый интеграционный отчёт |
| `docs/PROJECT_MAP.md` | Создан | `docs/PROJECT_MAP.md` | Актуальная карта архитектуры и модулей |
| `AGENTS.md` | Создан | `AGENTS.md` (корень) | Руководство по архитектуре и ограничениям |

---

## 3. Защита от потери данных

- Перед любыми перемещениями создана полная резервная копия `backups/pre_multiagent_v042/`.
- Файлы рабочей БД (`print_pilot.db`, `print_pilot.db-shm`, `print_pilot.db-wal`) не перемещались и остаются строго на своих местах.
- Ссылки в коде и документации обновлены на новое расположение отчётов.
