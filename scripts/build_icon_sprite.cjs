#!/usr/bin/env node
// Builds static/icons/sprite.svg from the icons PrintPilot actually uses.
// Source geometry: Lucide (ISC license, https://lucide.dev) read from the vendored bundle;
// the brand mark (pp-logo) is original. Stroke weight and joins are set by CSS (.pp-icon),
// so one sprite serves every size. Run: node scripts/build_icon_sprite.cjs
// Add a name to ICONS and re-run to extend the sprite. The old vendor bundle is removed in stage 9.

const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const bundle = path.join(root, 'src/print_pilot/static/vendor/lucide.min.js');
const outFile = path.join(root, 'src/print_pilot/static/icons/sprite.svg');

const ICONS = [
  // navigation and shell
  'layout-dashboard', 'cpu', 'disc-3', 'clipboard-list', 'settings', 'sliders-horizontal', 'history',
  'panel-left-close', 'panel-left-open', 'command', 'search', 'bell', 'sun', 'moon', 'monitor',
  'chevron-down', 'chevron-up', 'chevron-left', 'chevron-right', 'arrow-left', 'arrow-right', 'ellipsis',
  // actions
  'plus', 'x', 'check', 'edit-3', 'trash-2', 'refresh-cw', 'archive', 'archive-restore', 'scale',
  'link-2', 'file-up', 'download', 'upload', 'copy', 'external-link', 'log-in', 'send', 'key',
  // status and data
  'check-circle-2', 'alert-triangle', 'alert-circle', 'info', 'activity', 'gauge', 'zap', 'wifi', 'wifi-off',
  'clock', 'calendar', 'thermometer', 'flame', 'layers', 'box', 'printer', 'camera', 'scan-line',
  'file-code', 'wrench', 'pie-chart', 'table', 'layout-grid', 'list', 'filter', 'calculator',
  'shield-check', 'loader-2', 'inbox', 'cloud', 'network', 'radio', 'database', 'fan', 'package-search',
];

const m = { exports: {} };
new Function('module', 'exports', fs.readFileSync(bundle, 'utf8')).call(m.exports, m, m.exports);
const icons = m.exports.icons || {};
const pascal = name => name.split('-').map(p => p[0].toUpperCase() + p.slice(1)).join('');
const attrs = obj => Object.entries(obj).map(([k, v]) => `${k}="${String(v).replace(/"/g, '&quot;')}"`).join(' ');

const missing = [];
const symbols = [];
for (const name of ICONS) {
  const def = icons[pascal(name)];
  if (!def) { missing.push(name); continue; }
  const children = def[2].map(([tag, a]) => `<${tag} ${attrs(a)}/>`).join('');
  symbols.push(`<symbol id="pp-${name}" viewBox="0 0 24 24">${children}</symbol>`);
}

// Brand mark: a stack of two layers with a nozzle tip. Filled shapes, uses currentColor.
const logo = `<symbol id="pp-logo" viewBox="0 0 32 32">
<path d="M16 3.5 28 9.4 16 15.3 4 9.4z" fill="currentColor"/>
<path d="M4 15.2 16 21.1 28 15.2" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>
<path d="M13.2 24.6h5.6L16 29.2z" fill="currentColor"/>
</symbol>`;

fs.mkdirSync(path.dirname(outFile), { recursive: true });
const svg = `<svg xmlns="http://www.w3.org/2000/svg" style="display:none">\n${symbols.join('\n')}\n${logo}\n</svg>\n`;
fs.writeFileSync(outFile, svg);
console.log(`sprite.svg: ${symbols.length + 1} symbols, ${Buffer.byteLength(svg)} bytes`);
if (missing.length) { console.error('Missing in Lucide bundle:', missing.join(', ')); process.exit(1); }
