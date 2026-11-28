#!/usr/bin/env node
/**
 * Проверка согласованности механизма обновления.
 *
 * Проверяет, что канал обновлений, ключ подписи и права оболочки описаны
 * ровно один раз и указывают на этот репозиторий: опечатка в адресе канала
 * ломает обновление у всех установленных копий, а несовпадение владельца
 * репозитория означало бы, что обновления качает кто-то другой.
 *
 * Использование:
 *   node scripts/check-updater.mjs
 */

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
/** Фиксированный тег релиза-канала: по нему приложение находит `latest.json`. */
const CHANNEL_TAG = 'latest';

const problems = [];
const fail = (message) => problems.push(message);

const readJson = (relativePath) => JSON.parse(readFileSync(join(root, relativePath), 'utf8'));
const readText = (relativePath) => readFileSync(join(root, relativePath), 'utf8');

// --- Конфигурация Tauri ---------------------------------------------------

const config = readJson('src-tauri/tauri.conf.json');
const updater = config?.plugins?.updater ?? {};
const pubkey = typeof updater.pubkey === 'string' ? updater.pubkey.trim() : '';
const endpoints = Array.isArray(updater.endpoints) ? updater.endpoints : [];

if (pubkey.length < 100) {
  fail('plugins.updater.pubkey пуст или слишком короткий: приложение не сможет проверить подпись');
}

if (endpoints.length !== 1) {
  fail(`ожидается ровно один адрес канала обновлений, найдено ${endpoints.length}`);
}

const endpointPattern =
  /^https:\/\/github\.com\/([^/]+)\/([^/]+)\/releases\/download\/([^/]+)\/latest\.json$/;
let channelOwner;
let channelRepo;

for (const endpoint of endpoints) {
  if (typeof endpoint !== 'string' || !endpoint.startsWith('https://')) {
    fail(`адрес канала должен быть https: ${String(endpoint)}`);
    continue;
  }
  const match = endpoint.match(endpointPattern);
  if (!match) {
    fail(
      `адрес канала должен иметь вид https://github.com/<owner>/<repo>/releases/download/${CHANNEL_TAG}/latest.json: ${endpoint}`,
    );
    continue;
  }
  channelOwner = match[1];
  channelRepo = match[2];
  if (match[3] !== CHANNEL_TAG) {
    fail(`канал должен указывать на тег ${CHANNEL_TAG}, найден ${match[3]}`);
  }
}

if (config?.app?.security?.csp && !/connect-src[^;]*/.test(config.app.security.csp)) {
  fail('CSP без connect-src: проверьте, что обновление не блокируется политикой');
}

if (Array.isArray(config?.bundle?.targets) && !config.bundle.targets.includes('nsis')) {
  fail('сборка NSIS обязательна: автообновление Windows работает только с установленной копией');
}

// --- Владелец канала совпадает с репозиторием ----------------------------

if (channelOwner && channelRepo) {
  let remote = '';
  try {
    remote = execFileSync('git', ['remote', 'get-url', 'origin'], {
      cwd: root,
      encoding: 'utf8',
    }).trim();
  } catch {
    remote = '';
  }
  const remoteMatch = remote.match(/github\.com[:/]([^/]+)\/([^/\s]+?)(?:\.git)?$/);
  if (!remoteMatch) {
    console.log('! git origin не найден: проверка владельца канала пропущена');
  } else {
    const [, remoteOwner, remoteRepo] = remoteMatch;
    if (remoteOwner !== channelOwner || remoteRepo !== channelRepo) {
      fail(
        `канал обновлений указывает на ${channelOwner}/${channelRepo}, а репозиторий — ${remoteOwner}/${remoteRepo}`,
      );
    }
  }
}

// --- Права оболочки и зависимость плагина --------------------------------

const capabilities = readJson('src-tauri/capabilities/default.json');
const permissions = Array.isArray(capabilities.permissions) ? capabilities.permissions : [];
if (!permissions.includes('updater:default')) {
  fail('capabilities/default.json должен разрешать updater:default');
}
if (!permissions.some((permission) => String(permission).startsWith('process:allow-restart'))) {
  fail('capabilities/default.json должен разрешать process:allow-restart для перезапуска после обновления');
}

if (!readText('src-tauri/Cargo.toml').includes('tauri-plugin-updater')) {
  fail('src-tauri/Cargo.toml: не подключён tauri-plugin-updater');
}
if (!readText('frontend/package.json').includes('@tauri-apps/plugin-updater')) {
  fail('frontend/package.json: не подключён @tauri-apps/plugin-updater');
}

// --- Релизный оверлей с артефактами обновления ---------------------------

const releaseOverlayPath = 'src-tauri/tauri.release.conf.json';
if (!existsSync(join(root, releaseOverlayPath))) {
  fail(`${releaseOverlayPath} отсутствует: релизная сборка не создаст артефакты обновления`);
} else {
  const overlay = readJson(releaseOverlayPath);
  if (overlay?.bundle?.createUpdaterArtifacts !== true) {
    fail(`${releaseOverlayPath}: ожидается bundle.createUpdaterArtifacts = true`);
  }
}

// В базовом конфиге артефактов быть не должно: иначе обычная сборка без ключей
// начнёт падать, а ключи нужны только релизу.
if (config?.bundle?.createUpdaterArtifacts === true) {
  fail(
    'createUpdaterArtifacts должен быть только в tauri.release.conf.json: базовая сборка не должна требовать ключ подписи',
  );
}

// --- Отчёт ----------------------------------------------------------------

if (channelOwner && channelRepo) {
  console.log(`Канал обновлений: ${channelOwner}/${channelRepo} (тег ${CHANNEL_TAG})`);
}
console.log(`Адресов канала: ${endpoints.length}; ключ подписи: ${pubkey.length} символов`);

if (problems.length > 0) {
  console.error('\nПроблемы механизма обновления:');
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}

console.log('\nOK: механизм обновления настроен согласованно.');
