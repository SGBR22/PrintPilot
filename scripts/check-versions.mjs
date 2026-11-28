#!/usr/bin/env node
/**
 * Проверка согласованности версии приложения и ссылок README на локальные ассеты.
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
 */

import { existsSync, readFileSync } from 'node:fs';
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

console.log('\nOK: версии и ссылки README согласованы.');
