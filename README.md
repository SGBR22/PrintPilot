<div align="center">
  <img src="docs/icon.png" width="104" alt="PrintPilot Studio" />
  <h1>PrintPilot Studio</h1>
  <p><strong>Локальное управление мастерской 3D-печати</strong><br />
  Состояние ядра, хранилище и настройки — на вашем компьютере. Без облака и подписок.</p>
  <p><code>v0.1.0-alpha</code> · Windows 10/11 x64 · Linux</p>
</div>

<img src="docs/screenshots/dashboard-dark.png" alt="Обзор PrintPilot Studio в тёмной теме" width="100%" />

## Что уже работает

- **Ядро на Rust** — запускается вместе с приложением, ведёт журнал событий, корректно завершается.
- **Локальное хранилище** — SQLite в режиме WAL с миграциями; база и логи лежат в профиле пользователя.
- **Реальный обмен с интерфейсом** — эндпоинты здоровья, платформы, журнала и настроек, а не демо-заглушки.
- **Настройки, которые сохраняются** — тема, язык, поведение навигации и анимации.
- **Две темы и два языка** — светлая/тёмная тема и русский/английский интерфейс.

Разделы «Принтеры» и «Материалы» пока обозначены как заглушки: в них явно перечислен состав следующего этапа,
а не выдуманные данные.

## Установка

**Windows**

1. Откройте [последний релиз](https://github.com/SGBR22/PrintPilot/releases/latest) и скачайте `PrintPilot.Studio_..._x64-setup.exe`.
2. Запустите установщик. Администратор не нужен: приложение ставится в профиль пользователя.
3. После установки «PrintPilot Studio» доступен в меню «Пуск» и на рабочем столе.

**Linux**

В релизе доступны `.deb` и `.AppImage` для `x86_64`. Для `.deb`:
`sudo apt install ./PrintPilot.Studio_..._amd64.deb`.

**Требования:** Windows 10/11 x64 с WebView2 (есть в системе по умолчанию) или Linux с WebKitGTK 4.1.
Сборки не подписаны сертификатом — Windows SmartScreen может показать предупреждение при первом запуске.

Обновление — установка новой версии поверх: база и настройки в `%LOCALAPPDATA%\PrintPilot\PrintPilot Studio`
не затрагиваются.

## Интерфейс

<p align="center">
  <img src="docs/screenshots/dashboard-light.png" alt="Светлая тема" width="49%" />
  <img src="docs/screenshots/settings-dark.png" alt="Настройки" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/materials-light.png" alt="Склад катушек, светлая тема" width="49%" />
  <img src="docs/screenshots/materials-dark.png" alt="Склад катушек, тёмная тема" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/installed-app.png" alt="Установленное приложение" width="72%" />
</p>

## Технологии

| Слой | Технологии |
| --- | --- |
| Ядро | Rust, Tokio, Axum, SQLite (sqlx), `tracing` |
| Интерфейс | Svelte 5 (runes), TypeScript, Vite |
| Оболочка | Tauri 2, собственный API только на `127.0.0.1` |

```
print-pilot/
├─ crates/
│  ├─ pp-domain/     типы, настройки, ошибки
│  ├─ pp-store/      SQLite: пул, PRAGMA, миграции
│  ├─ pp-service/    прикладные сценарии
│  ├─ pp-api/        Axum: маршруты, DTO, сессия
│  └─ pp-app/        конфигурация, логи, жизненный цикл
├─ src-tauri/        десктопная оболочка
├─ frontend/         Svelte 5 + Vite
└─ migrations/       SQL-миграции
```

## Данные и приватность

| Что | Где |
| --- | --- |
| База данных | `%LOCALAPPDATA%\PrintPilot\PrintPilot Studio\data\studio.sqlite3` (Linux: каталог данных XDG) |
| Журналы | `…\data\logs\studio.<дата>.log` |

Приложение не отправляет данные в сеть и не требует учётной записи. HTTP API слушает только loopback
и требует токен сессии, который живёт в памяти процесса. Базу предыдущей версии (`data/print_pilot.db`)
приложение не открывает и не изменяет.

## Сборка из исходников

Нужны Rust (stable), MSVC Build Tools 2022 или Linux-зависимости Tauri и Node.js 20+.

```powershell
npm install
npm run frontend:install
npm run app:dev      # окно приложения в dev-режиме
npm run app:build    # exe + установщик NSIS в target/release/bundle
```

Проверки: `cargo test --workspace`, `npm run check`, `npm run test`, `npm run versions:check`,
а также `pwsh -File scripts/verify.ps1` (полный прогон ядра и сборки) и
`pwsh -File scripts/verify-install.ps1` (установка, ярлыки, иконка, сохранность данных).

## Статус

Текущий этап — рабочее ядро, установка, релизная сборка и склад физических катушек:
катушки хранятся в SQLite (`migrations/0002_materials.sql`), добавляются, редактируются и удаляются
через API, а остаток показывается круговой сегментированной диаграммой. Учёт принтеров, заданий,
интеграции с оборудованием и слайсерами, автоматическое списание пластика — следующие этапы;
архитектура к ним готова, но в этой версии их нет.

<p align="center">
  <img src="docs/screenshots/materials-dialog-dark.png" alt="Форма катушки" width="49%" />
  <img src="docs/screenshots/printers-light.png" alt="Раздел «Принтеры» — заглушка с составом работ" width="49%" />
</p>
