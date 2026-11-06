const fs = require('node:fs');
const path = require('node:path');

const vendorDir = path.resolve('src/print_pilot/static/vendor');
const assets = [
  ['node_modules/lucide/dist/umd/lucide.min.js', 'lucide.min.js'],
  ['node_modules/animejs/lib/anime.min.js', 'anime.min.js'],
  ['node_modules/chart.js/dist/chart.umd.js', 'chart.umd.js'],
];

fs.mkdirSync(vendorDir, { recursive: true });
for (const [source, target] of assets) {
  fs.copyFileSync(path.resolve(source), path.join(vendorDir, target));
}
