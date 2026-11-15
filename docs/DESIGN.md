# Дизайн-система PrintPilot (v0.5)

Источник решений: [docs/plans/UI_REBRAND_PLAN.md](plans/UI_REBRAND_PLAN.md). Живая витрина: `/static/styleguide.html`.
Правило: компоненты читают **только токены** из `static/css/tokens.css`; HEX-значения вне этого файла запрещены.

## 1. Принципы

- Рабочий инструмент, а не лендинг: плотно, спокойно, сканируемо.
- Акцент (кобальт) — только главное действие, активный пункт навигации и фокус. Статусы никогда не используют акцент.
- Цвет статуса всегда дублируется текстом или значком.
- Честность данных: у каждого значения телеметрии виден источник и свежесть; без связи — `—` и время `last_seen`.
- Карточки отделяются границей 1 px; тени только у плавающих слоёв (меню, дроуэр, диалог, тост).

## 2. Токены

Все токены имеют префикс `--pp-`, чтобы не пересекаться со старыми переменными (v0.4). Тёмная тема включается классом `html.dark`, плотность — `html[data-density="compact"]`.

| Группа | Токены |
| :-- | :-- |
| Поверхности | `--pp-bg`, `--pp-surface`, `--pp-raised`, `--pp-sunken`, `--pp-border`, `--pp-border-strong` |
| Текст | `--pp-text`, `--pp-text-muted`, `--pp-text-subtle` |
| Акцент | `--pp-accent`, `--pp-accent-hover`, `--pp-accent-text`, `--pp-on-accent`, `--pp-accent-soft` |
| Статусы | `--pp-ok`, `--pp-warn`, `--pp-danger`, `--pp-info` + `*-soft` (мягкие фоны), `--pp-neutral-soft` |
| Слои | `--pp-scrim`, `--pp-shadow-1`, `--pp-shadow-2`, `--pp-focus-ring` |
| Типографика | `--pp-font-sans`, `--pp-font-mono`, `--pp-fs-xs…num`, `--pp-lh-*`, `--pp-fw-*` |
| Отступы и формы | `--pp-space-1…7` (шаг 4 px), `--pp-radius-sm/md/lg` (6 / 10 / 14) |
| Каркас | `--pp-rail-w`, `--pp-topbar-h`, `--pp-toolbar-h`, `--pp-statusbar-h`, `--pp-drawer-w`, `--pp-content-max` |
| Плотность | `--pp-control-h`, `--pp-row-h` |
| Движение | `--pp-dur-*`, `--pp-ease-out`, `--pp-ease-in-out`, `--pp-ease-spring` |
| Слои z | `--pp-z-*` |

### Контраст

`python scripts/verify_tokens.py` проверяет обе темы: текст ≥ 4.5 : 1 (включая мягкие фоны, смешанные с поверхностью), границы контролов, иконки статусов и фокус ≥ 3 : 1. Запускается вручную и в CI; при добавлении токена добавьте его пару в скрипт.

## 3. Типографика

- Шрифты размещены локально: **Inter** (интерфейс) и **JetBrains Mono** (числа, коды), по два файла woff2 на гарнитуру (кириллица и латиница), лицензия SIL OFL 1.1 (`static/fonts/LICENSE-*.txt`). Суммарно около 119 КБ.
- База 15 px; минимальный размер текста 12 px. Заголовки без uppercase и трекинга.
- Числа, меняющиеся во времени, — класс `.pp-num` / `.pp-num-lg` (моноширинные, `tabular-nums`).

## 4. Иконки

- Спрайт `static/icons/sprite.svg` (76 символов) собирает `npm run build:icons` (`scripts/build_icon_sprite.cjs`) из списка используемых иконок. Геометрия — Lucide (лицензия ISC); знак бренда `pp-logo` оригинальный.
- Использование: `<svg class="pp-icon"><use href="/static/icons/sprite.svg#pp-printer"></use></svg>`. Толщина штриха 1.75 px и скругления задаются CSS (`.pp-icon`), размеры `-sm` 16 / по умолчанию 20 / `-lg` 24.
- Иконка-кнопка всегда с `aria-label`; декоративная — `aria-hidden="true"`.

## 5. Движение

Токены: 90 / 160 / 240 / 400 мс; кривые `ease-out`, `ease-in-out`, пружина (`linear()`). Анимируем только `transform`, `opacity`, `clip-path`, цвет. Режим `prefers-reduced-motion` оставляет кросс-фейд и смену цвета. Полный каталог анимаций — в разделе 4.5 плана; каждая новая анимация добавляется в витрину с кнопкой «Проиграть».

Для телеметрии допускается только кросс-фейд значений (без счёта через промежуточные цифры): принтер их не присылал.

## 6. Проверки

| Что | Как |
| :-- | :-- |
| Контраст токенов | `python scripts/verify_tokens.py` |
| Старые имена из v0.4 | `python scripts/verify_legacy_names.py` (`--strict` с этапа 9) |
| Иконки | `npm run build:icons` |
| Тесты фронтенда | `npm test` (стенд: `tests/frontend/harness/`, DOM — happy-dom) |
| Скриншоты | `node scripts/capture_screens.cjs --url … --out docs/screenshots/ui_v0.5` |
