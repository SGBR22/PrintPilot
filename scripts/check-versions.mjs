#!/usr/bin/env node
/**
 * Проверка согласованности версии приложения и ссылок README на локальные ассеты.
 *
 * Кроме согласованности источников проверяются правила версионирования
 * (`AGENTS.md` §9): формат SemVer 2.0.0 без четырёх чисел и числового
 * суффикса-счётчика, монотонность относительно последнего релизного тега
 * (Tauri Updater ставит только версию строго больше текущей) и наличие
 * записи `changelog/<версия>.md` со ссылкой в обоих индексах changelog.
 *
 * Единственный источник версии — `Cargo.toml` (`[workspace.package].version`):
 * из него её берут ядро, оболочка Tauri и установщик (`version.workspace = true`
 * в `src-tauri/Cargo.toml`). В `package.json` и `frontend/package.json` версия
 * только дублируется скриптом `scripts/sync-version.mjs`, а `Cargo.lock`
 * обновляет cargo. Если в `src-tauri/tauri.conf.json` версия указана явно,
 * она обязана совпадать: двух источников быть не должно.
 *
 * Использование:
 *   node scripts/check-versions.mjs
 *   node scripts/check-versions.mjs --tag v0.2.0-alpha   # в релизном workflow
 *   node scripts/check-versions.mjs --no-git             # без проверки монотонности
 */

import { execFileSync } from 'node:child_process';
import { closeSync, existsSync, openSync, readFileSync, unlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);

/** Значение аргумента вида `--flag value`. */
function argValue(flag) {
  const index = args.indexOf(flag);
  return index >= 0 ? args[index + 1] : undefined;
}

const tagArg = argValue('--tag');
// GITHUB_REF_NAME имеет смысл только для тега: на push в ветку там лежит имя ветки.
const envTag =
  process.env.GITHUB_REF_TYPE === 'tag' ? process.env.GITHUB_REF_NAME : undefined;
const tag = tagArg ?? envTag ?? '';
const problems = [];

/** @param {string} message */
function fail(message) {
  problems.push(message);
}

function readText(relativePath) {
  return readFileSync(join(root, relativePath), 'utf8');
}

function readJson(relativePath) {
  return JSON.parse(readText(relativePath));
}

// --- Версии ---------------------------------------------------------------

const cargoManifest = readText('Cargo.toml');
const workspaceSection = cargoManifest.match(/\[workspace\.package\]([\s\S]*?)(?:\n\[|$)/);
const cargoVersion = workspaceSection?.[1].match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];

const tauriConfig = readJson('src-tauri/tauri.conf.json');
const rootPackage = readJson('package.json');
const frontendPackage = readJson('frontend/package.json');

/** @type {Array<[string, string | undefined]>} */
const sources = [
  ['Cargo.toml [workspace.package] (источник)', cargoVersion],
  ['package.json', rootPackage.version],
  ['frontend/package.json', frontendPackage.version],
];

// Версия в tauri.conf.json необязательна: без неё Tauri берёт её из Cargo.toml.
// Если значение всё-таки указано, оно должно совпадать с источником.
if (tauriConfig.version !== undefined) {
  sources.push(['src-tauri/tauri.conf.json', tauriConfig.version]);
}

for (const [label, version] of sources) {
  if (typeof version !== 'string' || version.trim() === '') {
    fail(`версия не найдена: ${label}`);
  }
}

const versions = new Set(sources.map(([, version]) => version));
const version = cargoVersion ?? '<неизвестно>';

// --- SemVer 2.0.0 ---------------------------------------------------------

/** Официальная грамматика semver 2.0.0. */
const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

/**
 * Разбирает версию по semver.
 * @param {unknown} value
 * @returns {{ major: number, minor: number, patch: number, prerelease: string[], build?: string } | null}
 */
function parseSemver(value) {
  const match = SEMVER.exec(typeof value === 'string' ? value.trim() : '');
  if (!match) return null;
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    prerelease: match[4] ? match[4].split('.') : [],
    build: match[5],
  };
}

/**
 * Сравнивает пре-релизные идентификаторы по semver 2.0.0.
 * @param {string[]} left
 * @param {string[]} right
 */
function comparePrerelease(left, right) {
  if (left.length === 0 && right.length === 0) return 0;
  // Отсутствие пре-релиза означает более высокий приоритет.
  if (left.length === 0) return 1;
  if (right.length === 0) return -1;

  const length = Math.max(left.length, right.length);
  for (let index = 0; index < length; index += 1) {
    const a = left[index];
    const b = right[index];
    if (a === undefined) return -1;
    if (b === undefined) return 1;
    if (a === b) continue;

    const numericA = /^\d+$/.test(a);
    const numericB = /^\d+$/.test(b);
    if (numericA && numericB) return Number(a) < Number(b) ? -1 : 1;
    // Числовые идентификаторы всегда ниже буквенных.
    if (numericA !== numericB) return numericA ? -1 : 1;
    return a < b ? -1 : 1;
  }
  return 0;
}

/**
 * Сравнивает версии: отрицательное число — left ниже right, ноль — равнозначны.
 * @param {NonNullable<ReturnType<typeof parseSemver>>} left
 * @param {NonNullable<ReturnType<typeof parseSemver>>} right
 */
function compareSemver(left, right) {
  for (const key of ['major', 'minor', 'patch']) {
    if (left[key] !== right[key]) return left[key] < right[key] ? -1 : 1;
  }
  return comparePrerelease(left.prerelease, right.prerelease);
}

const parsedVersion = parseSemver(version);

if (!parsedVersion) {
  fail(
    /^\d+\.\d+\.\d+\.\d+$/.test(version)
      ? `версия ${version}: четыре числа недопустимы — Cargo, npm и Tauri принимают только semver`
      : `версия ${version} не соответствует SemVer 2.0.0 (AGENTS.md §9)`,
  );
} else {
  if (parsedVersion.build) {
    fail(
      `версия ${version}: build-метаданные (+) не повышают приоритет — обновление до неё не придёт`,
    );
  }
  const hasWord = parsedVersion.prerelease.some((identifier) => /[A-Za-z-]/.test(identifier));
  if (parsedVersion.prerelease.length > 0 && !hasWord) {
    fail(
      `версия ${version}: счётчик после дефиса недопустим — для исправления нужен PATCH ` +
        `${parsedVersion.major}.${parsedVersion.minor}.${parsedVersion.patch + 1} (AGENTS.md §9)`,
    );
  }
}

// --- Монотонность относительно последнего релиза --------------------------

if (args.includes('--no-git')) {
  console.log('! проверка монотонности пропущена (--no-git)');
} else {
  let lastTag = '';
  try {
    // Вывод git забирается через временный файл, а не через pipe: в песочнице DSH
    // захват stdout дочернего процесса через pipe запрещён.
    const capture = join(tmpdir(), `pp-last-tag-${process.pid}.txt`);
    const handle = openSync(capture, 'w');
    try {
      execFileSync('git', ['describe', '--tags', '--abbrev=0', '--match', 'v[0-9]*'], {
        cwd: root,
        stdio: ['ignore', handle, 'ignore'],
      });
      lastTag = readFileSync(capture, 'utf8').trim();
    } finally {
      closeSync(handle);
      unlinkSync(capture);
    }
  } catch {
    lastTag = '';
  }

  if (!lastTag) {
    console.log('! релизный тег не найден: проверка монотонности пропущена');
  } else {
    const released = lastTag.replace(/^v/, '');
    const parsedReleased = parseSemver(released);
    if (!parsedReleased) {
      console.log(`! тег ${lastTag} не по semver: проверка монотонности пропущена`);
    } else if (parsedVersion && compareSemver(parsedVersion, parsedReleased) < 0) {
      fail(
        `версия ${version} меньше последнего релиза ${released}: установленные копии такое ` +
          'обновление не получат — Tauri Updater ставит только версию строго больше текущей (AGENTS.md §9)',
      );
    }
  }
}

// --- Changelog ------------------------------------------------------------

const changelogFile = `changelog/${version}.md`;

if (!existsSync(join(root, changelogFile))) {
  fail(`нет файла ${changelogFile}: версия без записи в changelog (AGENTS.md §9)`);
} else {
  const heading = readText(changelogFile).split(/\r?\n/u)[0].trim();
  if (!heading.startsWith(`# ${version}`)) {
    fail(`${changelogFile}: заголовок должен начинаться с "# ${version}"`);
  }
}

for (const indexFile of ['changelog/README.md', 'changelog/CHANGELOG.md']) {
  if (!readText(indexFile).includes(`](${version}.md)`)) {
    fail(`${indexFile}: нет ссылки на ${version}.md`);
  }
}

// --- Cargo.lock -----------------------------------------------------------

const lockPath = join(root, 'Cargo.lock');
if (existsSync(lockPath)) {
  const lock = readFileSync(lockPath, 'utf8');
  const blocks = lock.split('\n[[package]]\n').slice(1);
  for (const block of blocks) {
    const name = block.match(/^name = "([^"]+)"/m)?.[1] ?? '';
    if (!name.startsWith('pp-')) continue;
    const locked = block.match(/^version = "([^"]+)"/m)?.[1];
    if (locked !== version) {
      fail(`Cargo.lock: ${name} = ${locked}, ожидалось ${version} (обновите через cargo check)`);
    }
  }
} else {
  fail('Cargo.lock отсутствует');
}

// --- Тег релиза -----------------------------------------------------------

if (tag) {
  const normalized = tag.startsWith('v') ? tag.slice(1) : tag;
  if (normalized !== version) {
    fail(`тег ${tag} не соответствует версии приложения ${version}`);
  }
}

// --- Локальные ассеты README ---------------------------------------------

const readmePath = join(root, 'README.md');
if (!existsSync(readmePath)) {
  fail('README.md отсутствует');
} else {
  const readme = readFileSync(readmePath, 'utf8');
  const references = new Set();
  for (const match of readme.matchAll(/\]\((docs\/[^)\s]+)\)/g)) references.add(match[1]);
  for (const match of readme.matchAll(/src="(docs\/[^"]+)"/g)) references.add(match[1]);
  for (const reference of references) {
    if (!existsSync(join(root, reference))) {
      fail(`README ссылается на отсутствующий файл: ${reference}`);
    }
  }
}

// --- README не дублирует версию ------------------------------------------
//
// Версия в README раньше зашивалась руками и отставала от релиза (`v0.4.0`
// при `0.5.0`). Теперь на странице репозитория её показывает бейдж релиза,
// который обновляется сам, а литерал `vX.Y.Z` в тексте запрещён: двух
// источников версии быть не должно (AGENTS.md §9). Исключение — `docs/roadmap.md`:
// это исторический документ с номерами прошлых версий.

if (existsSync(readmePath)) {
  const readme = readText('README.md');
  for (const match of readme.matchAll(/\bv\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?/g)) {
    fail(
      `README.md: зашитая версия ${match[0]} — версию показывает бейдж релиза, ` +
        'а единственный источник номера — Cargo.toml (AGENTS.md §9)',
    );
  }
}

// --- Отчёт ----------------------------------------------------------------

console.log('Версия приложения по источникам:');
for (const [label, value] of sources) {
  console.log(`  ${value === version ? 'OK  ' : 'FAIL'} ${label}: ${value ?? '—'}`);
}
if (tag) console.log(`  проверка тега: ${tag}`);
console.log(`Целевая версия: ${version}`);

if (versions.size > 1) {
  fail(`версии расходятся: ${[...versions].join(' / ')}`);
}

if (problems.length > 0) {
  console.error('\nПроблемы:');
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}

console.log('\nOK: версии, changelog и ссылки README согласованы.');
