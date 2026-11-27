# PrintPilot Studio

Локальное десктопное приложение для управления мастерской 3D-печати.
Ядро — Rust (Tokio + Axum + SQLite), интерфейс — Svelte 5 + TypeScript, оболочка — Tauri 2.
Все данные остаются на компьютере: облако не требуется.

Текущий этап — **рабочее ядро и минимальный интерфейс**. Разделы «Принтеры» и
«Материалы» намеренно реализованы как явные заглушки: предметная логика
(интеграции с оборудованием, учёт расхода, слайсеры) появится отдельными
этапами и не потребует переработки ядра.

## Что уже работает

- Запуск и корректное завершение ядра: миграции, PRAGMA-настройки SQLite, журнал событий, файловые логи.
- HTTP API `/api/v1` на Axum с токеном локальной сессии, стабильными кодами ошибок и request-id.
- Реальное взаимодействие интерфейса с ядром: здоровье, платформа, журнал событий, настройки.
- Настройки (тема, язык, боковая навигация, режим анимации, телеметрия) хранятся в SQLite и переживают перезапуск.
- Светлая и тёмная темы, русская и английская локализации.
- Навигация: Обзор, Принтеры, Материалы, Настройки.

## Структура проекта

```
print-pilot/
├─ Cargo.toml              # workspace: 5 крейтов + десктопная оболочка
├─ migrations/             # SQL-миграции (встраиваются в бинарь)
├─ crates/
│  ├─ pp-domain/           # типы, настройки, доменные ошибки; без I/O
│  ├─ pp-store/            # SQLite: пул, PRAGMA, миграции, репозитории
│  ├─ pp-service/          # прикладные сценарии поверх хранилища
│  ├─ pp-api/              # Axum: маршруты, DTO, аутентификация сессии, ошибки
│  └─ pp-app/              # пути, конфигурация, логирование, жизненный цикл (+ бинарь pp-serve)
├─ src-tauri/              # десктопная оболочка Tauri 2 и её конфигурация
├─ frontend/               # Svelte 5 + Vite: токены, layout, роутер, экраны, i18n
└─ scripts/verify.ps1      # полная проверка: fmt/clippy/tests/check/build/smoke
```

Зависимости между слоями направлены только вниз: `pp-api → pp-service → pp-store → pp-domain`.
SQL встречается только в `pp-store`.

## Требования

| Компонент | Версия |
|---|---|
| Rust (stable) | 1.85+ (`rustup`, компоненты `rustfmt`, `clippy`) |
| MSVC Build Tools 2022 | рабочая нагрузка «Разработка классических приложений на C++» |
| Node.js | 20+ (проверено на 24) |
| WebView2 Runtime | есть в Windows 10/11 по умолчанию |

## Установка и запуск

```powershell
npm install                        # Tauri CLI в корне
npm run frontend:install           # зависимости интерфейса
npm run app:dev                    # окно приложения (Vite + Tauri)
```

Сборка установщика и exe:

```powershell
npm run app:build                  # NSIS-установщик в target/release/bundle
npm run app:build -- --no-bundle   # только target/release/printpilot-studio.exe
```

Запуск без десктопной оболочки (разработка и отладка API):

```powershell
cargo run -p pp-app --bin pp-serve
# base_url=http://127.0.0.1:53124
# session_token=<токен текущего запуска>
```

Браузерный режим против того же ядра:

```powershell
$env:VITE_API_BASE_URL='http://127.0.0.1:53124'; $env:VITE_API_TOKEN='<токен>'
npm run dev:web
```

## Проверка

```powershell
pwsh -File scripts/verify.ps1              # всё, включая сборку desktop
pwsh -File scripts/verify.ps1 -SkipDesktop # только ядро и frontend
```

Скрипт последовательно запускает `cargo fmt --check`, `cargo clippy -D warnings`,
`cargo test --workspace`, `svelte-check`, `vitest`, `vite build`, smoke-тест ядра
по реальному HTTP (миграции, WAL, сохранение настроек, перезапуск, корректное
завершение) и сборку десктопного приложения.

## Данные и логи

| Что | Где |
|---|---|
| База данных | `%LOCALAPPDATA%\PrintPilot\PrintPilot Studio\data\studio.sqlite3` |
| Журналы | `%LOCALAPPDATA%\PrintPilot\PrintPilot Studio\data\logs\studio.<дата>.log` |

Каталог данных можно переопределить переменной `PRINTPILOT_DATA_DIR`
(используется тестами и smoke-проверкой).

Приложение **не открывает и не изменяет** базу прежней версии (`data/print_pilot.db`).
Каталоги `data/` и `backups/` в репозитории игнорируются Git и остаются нетронутыми.

Другие переменные окружения: `PRINTPILOT_PORT` (по умолчанию `0` — свободный порт,
только loopback), `PRINTPILOT_LOG` (фильтр в стиле `RUST_LOG`).

`PRINTPILOT_BOOTSTRAP_FILE` — только для разработки и e2e: если задать путь, ядро
запишет туда `{"base_url", "session_token", "pid", …}`. В обычном запуске и в
десктопной оболочке токен на диск не попадает.

## API

Все маршруты требуют заголовок `x-pp-session` с токеном текущей сессии; токен
выдаётся фронтенду Tauri-командой `bootstrap_info` и живёт только в памяти процесса.

| Метод | Путь | Назначение |
|---|---|---|
| GET | `/api/v1/meta/health` | статус, версия, uptime, состояние БД |
| GET | `/api/v1/meta/system` | платформа, пути, режим работы |
| GET | `/api/v1/meta/events?limit=` | журнал событий ядра |
| GET | `/api/v1/settings` | текущие настройки |
| PATCH | `/api/v1/settings` | частичное обновление (валидация, 422 на неизвестный ключ) |
| POST | `/api/v1/app/shutdown` | корректное завершение |

Ошибки единообразны: `{"error":{"code":"validation_error","message":"…"}}`,
коды: `unauthorized`, `validation_error`, `not_found`, `internal`.

## Границы текущего этапа

Не реализовано намеренно: интеграции с принтерами (Bambu/Moonraker/OctoPrint),
учёт материалов и заданий, парсинг слайсеров, расчёты стоимости, отчёты,
мобильный клиент, серверная многопользовательская аутентификация.
