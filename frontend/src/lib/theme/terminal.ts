/** Экран «Терминала»: печатает по буквам то, что принтеры сообщают на самом деле. */
import type { PrinterSnapshot } from '$lib/api/printers';
import { fleetStatus } from '$lib/dashboard/overview';
import { t } from '$lib/i18n';
import { duration, stateLabel } from '$lib/printers/format';

const COLUMNS = 40;
const ROWS = 17;
const CHARS_PER_SECOND = 46;
/** Через столько секунд экран гаснет и печатается заново. */
const PAGE_SECONDS = 48;

const cut = (text: string, max: number) => (text.length > max ? `${text.slice(0, max - 1)}…` : text);
const degrees = (now: number | null, goal: number | null) =>
  now === null ? '—' : `${Math.round(now)}${goal ? `/${Math.round(goal)}` : ''}°`;

export function screenLines(snapshots: readonly PrinterSnapshot[]): string[] {
  if (snapshots.length === 0) return ['', t('scene.term.none')];
  const lines: string[] = [];
  for (const snapshot of snapshots) {
    const tm = snapshot.telemetry;
    const status = fleetStatus(snapshot);
    const state = status === 'offline' ? t('scene.term.offline') : stateLabel(tm.state).toUpperCase();
    lines.push('', `${cut(snapshot.printer.name.toUpperCase(), 20)} · ${state}`);
    if (status === 'offline') continue;
    if (tm.job && status === 'printing') lines.push(`  ${t('scene.term.file')} ${cut(tm.job, 30)}`);
    lines.push(
      `  ${t('scene.term.nozzle')} ${degrees(tm.nozzle_celsius, tm.nozzle_target_celsius)}  ` +
        `${t('scene.term.bed')} ${degrees(tm.bed_celsius, tm.bed_target_celsius)}`,
    );
    if (status !== 'printing') continue;
    if (tm.current_layer !== null) lines.push(`  ${t('scene.term.layer')} ${tm.current_layer}/${tm.total_layers ?? '—'}`);
    if (tm.progress_percent !== null) {
      const done = Math.round(tm.progress_percent / 5);
      lines.push(`  ${'█'.repeat(done)}${'░'.repeat(20 - done)} ${Math.round(tm.progress_percent)}%`);
    }
    if (tm.remaining_minutes !== null) lines.push(`  ${t('scene.term.left')} ${duration(tm.remaining_minutes)}`);
  }
  return lines.slice(0, ROWS - 2);
}

/** Рисует экран; `source` читается каждый раз, поэтому значения всегда свежие. */
export function terminalScreen(source: () => readonly PrinterSnapshot[]) {
  const width = 1280;
  const height = 960;
  const step = height / (ROWS + 1);
  let begun: number | null = null;
  return {
    width,
    height,
    draw(ctx: CanvasRenderingContext2D, time: number): void {
      begun ??= time - 4;
      const age = (time - begun) % PAGE_SECONDS;
      let left = Math.floor(age * CHARS_PER_SECOND);
      ctx.fillStyle = '#000';
      ctx.fillRect(0, 0, width, height);
      ctx.fillStyle = '#fff';
      ctx.textBaseline = 'middle';
      const font = getComputedStyle(document.documentElement).getPropertyValue('--pp-font-mono') || 'monospace';
      ctx.font = `600 ${step * 0.82}px ${font}`;
      ctx.fillText('PRINTPILOT//MONITOR', 30, step * 0.9);
      const clock = new Date().toLocaleTimeString('ru-RU');
      ctx.fillText(clock, width - 30 - ctx.measureText(clock).width, step * 0.9);
      ctx.fillRect(30, step * 1.6, width - 60, 3);
      ctx.font = `500 ${Math.min(step * 0.74, (width - 60) / COLUMNS / 0.6)}px ${font}`;
      let row = 0;
      for (const line of screenLines(source())) {
        if (left <= 0) break;
        ctx.fillText(line.slice(0, left), 30, step * (2.1 + row));
        left -= line.length + 6;
        row += 1;
      }
      if (time % 1 < 0.55) ctx.fillRect(30, step * (2.75 + row) - step * 0.35, step * 0.42, step * 0.7);
    },
  };
}
