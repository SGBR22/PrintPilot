#!/usr/bin/env node
/**
 * Синхронизация версии приложения из единственного источника.
 *
 * Источник истины — `Cargo.toml` (`[workspace.package].version`): именно эту
 * версию получают ядро (`env!("CARGO_PKG_VERSION")`), оболочка Tauri и
 * установщик (Tauri берёт её из `src-tauri/Cargo.toml`, где указан
 * `version.workspace = true`).
 *
 * Скрипт переносит значение в `package.json` и `frontend/package.json`, чтобы
 * npm-пакеты и релизные артефакты не расходились с ядром. Обратной записи в
 * Cargo.toml нет: путь «package.json → Cargo.toml» запрещён, иначе источников
 * версии снова станет два.
 *
 * Использование:
 *   node scripts/sync-version.mjs            # записать версию из Cargo.toml
 *   node scripts/sync-version.mjs --check    # только проверить (для CI)
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const checkOnly = process.argv.includes('--check');

/** Читает версию из `[workspace.package]` в Cargo.toml. */
function readCargoVersion() {
  const manifest = readFileSync(join(root, 'Cargo.toml'), 'utf8');
  const section = manifest.match(/\[workspace\.package\]([\s\S]*?)(?:\n\[|$)/);
  const version = section?.[1].match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
  if (!version) {
    console.error('Не удалось найти [workspace.package].version в Cargo.toml');
    process.exit(1);
  }
  return version;
}

const version = readCargoVersion();
const targets = ['package.json', 'frontend/package.json'];
const pending = [];

for (const relativePath of targets) {
  const path = join(root, relativePath);
  const original = readFileSync(path, 'utf8');
  const parsed = JSON.parse(original);
  if (parsed.version === version) continue;
  pending.push({ relativePath, path, parsed, previous: parsed.version });
}

if (pending.length === 0) {
  console.log(`Версия ${version} уже синхронизирована во всех package.json.`);
  process.exit(0);
}

if (checkOnly) {
  console.error('Версии расходятся с Cargo.toml:');
  for (const item of pending) {
    console.error(`  - ${item.relativePath}: ${item.previous ?? '—'} → ${version}`);
  }
  console.error('Запустите: npm run versions:sync');
  process.exit(1);
}

for (const item of pending) {
  item.parsed.version = version;
  writeFileSync(item.path, `${JSON.stringify(item.parsed, null, 2)}\n`, 'utf8');
  console.log(`  ${item.relativePath}: ${item.previous ?? '—'} → ${version}`);
}

console.log(`\nВерсия ${version} записана. Обновите lockfile: npm install && npm install --prefix frontend`);
