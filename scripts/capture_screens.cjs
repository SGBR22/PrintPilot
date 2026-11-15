#!/usr/bin/env node
// Captures UI screenshots through headless Edge/Chrome using the DevTools protocol.
// No dependencies: needs Node >= 22 (global WebSocket/fetch) and a Chromium-based browser.
//
// Usage:
//   node scripts/capture_screens.cjs --url http://127.0.0.1:8765 --out docs/screenshots/ui_v0.4 \
//        [--screens dashboard,spools,printers,ops,history,settings] \
//        [--nav "window.switchTab('{s}')"] [--viewports 1440x900,1280x800,1024x768,390x844] \
//        [--themes light,dark] [--wait 900]
//
// Run it against a server started with an isolated data directory
// (PRINT_PILOT_DATA_DIR=<tmp> PRINT_PILOT_SEED_DEMO_DATA=1) so the working DB is never opened.

const { spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

function args() {
  const out = {};
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i += 2) out[argv[i].replace(/^--/, '')] = argv[i + 1];
  return out;
}
const opt = args();
const url = opt.url || 'http://127.0.0.1:8765';
const outDir = path.resolve(opt.out || 'docs/screenshots/capture');
const screens = (opt.screens || 'dashboard,spools,printers,ops,history,settings').split(',');
const nav = opt.nav || "window.switchTab('{s}')";
const viewports = (opt.viewports || '1440x900,1280x800,1024x768,390x844').split(',').map(v => v.split('x').map(Number));
const themes = (opt.themes || 'light,dark').split(',');
const waitMs = Number(opt.wait || 900);

const candidates = [
  process.env.BROWSER_PATH,
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
].filter(Boolean);
const browserPath = candidates.find(p => fs.existsSync(p));
if (!browserPath) { console.error('No Chromium-based browser found; set BROWSER_PATH'); process.exit(2); }

const sleep = ms => new Promise(r => setTimeout(r, ms));

async function main() {
  fs.mkdirSync(outDir, { recursive: true });
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'pp-capture-'));
  const port = 9300 + Math.floor(Math.random() * 500);
  const child = spawn(browserPath, [
    '--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`,
    '--no-first-run', '--disable-gpu', '--hide-scrollbars', 'about:blank',
  ], { stdio: 'ignore' });

  let ws;
  try {
    let target;
    for (let i = 0; i < 50 && !target; i++) {
      await sleep(200);
      try {
        const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
        target = list.find(t => t.type === 'page');
      } catch { /* browser still starting */ }
    }
    if (!target) throw new Error('Browser DevTools endpoint did not start');
    ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
    let id = 0;
    const pending = new Map();
    ws.onmessage = ev => {
      const msg = JSON.parse(ev.data);
      if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
    };
    const send = (method, params = {}) => new Promise(res => {
      const mid = ++id; pending.set(mid, res); ws.send(JSON.stringify({ id: mid, method, params }));
    });
    const evaluate = expression => send('Runtime.evaluate', { expression, awaitPromise: true });

    await send('Page.enable');
    let count = 0;
    for (const [w, h] of viewports) {
      for (const theme of themes) {
        await send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: w < 768 });
        await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
        await send('Page.navigate', { url });
        await sleep(waitMs + 600);
        await evaluate(`localStorage.setItem('printpilot_theme', '${theme}')`);
        await send('Page.navigate', { url });
        await sleep(waitMs + 600);
        for (const s of screens) {
          await evaluate(nav.replaceAll('{s}', s));
          await sleep(waitMs);
          const shot = await send('Page.captureScreenshot', { format: 'webp', quality: 82 });
          if (!shot.result || !shot.result.data) throw new Error(`Screenshot failed: ${JSON.stringify(shot.error)}`);
          const file = path.join(outDir, `${s}-${theme}-${w}x${h}.webp`);
          fs.writeFileSync(file, Buffer.from(shot.result.data, 'base64'));
          count++;
        }
      }
    }
    console.log(`Saved ${count} screenshots to ${outDir}`);
  } finally {
    try { ws && ws.close(); } catch { /* ignore */ }
    child.kill();
    await sleep(300);
    fs.rmSync(profile, { recursive: true, force: true, maxRetries: 3 });
  }
}

main().catch(err => { console.error(err); process.exit(1); });
