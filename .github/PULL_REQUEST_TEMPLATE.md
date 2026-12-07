## Что меняется

<!-- Коротко: что и зачем. Одна логическая тема на PR (AGENTS.md §8). -->

## Слои

<!-- Отметьте затронутые слои (AGENTS.md §1). -->

- [ ] `crates/pp-domain` (типы, валидация, настройки)
- [ ] `crates/pp-store` (SQL, миграции)
- [ ] `crates/pp-service` (сценарии, транспорты принтеров)
- [ ] `crates/pp-api` (маршруты, DTO)
- [ ] `crates/pp-app` (композиция, жизненный цикл)
- [ ] `src-tauri` (оболочка)
- [ ] `frontend` (Svelte 5)
- [ ] только документация и служебные файлы (версия не меняется)

## Проверки

<!-- Что реально запускалось. Ненужное можно оставить пустым, но не отмечать без прогона. -->

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `npm run check`
- [ ] `npm run test`
- [ ] `npm run build:web`
- [ ] `npm run versions:check`
- [ ] `npm run updates:check`
- [ ] `pwsh -File scripts/verify.ps1 -SkipDesktop`
- [ ] `pwsh -File scripts/verify-install.ps1`
- [ ] `pwsh -File scripts/verify-update.ps1`

## Версия

- [ ] документация и служебные файлы — версия не меняется
- [ ] версия повышена: `X.Y.Z` (номер согласован) и запись `changelog/X.Y.Z.md` в этом же PR

## Данные пользователя и совместимость

- [ ] миграций нет
- [ ] миграция только вперёд, резервная копия БД сделана
- [ ] рабочий профиль (`%LOCALAPPDATA%\PrintPilot\PrintPilot Studio`) не затронут; проверки шли в изолированном `PRINTPILOT_DATA_DIR`

## Интерфейс

<!-- Для изменений UI: скриншоты/видео светлой и тёмной темы, до и после. -->

## Примечания для ревью

<!-- Риски, компромиссы, что осталось непроверенным. Мерж выполняется только по прямой просьбе владельца (AGENTS.md §8). -->
