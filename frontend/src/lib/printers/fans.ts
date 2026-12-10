/** Ожидающие значения вентиляторов: выбранное пользователем держится, пока принтер его не подтвердит. */

export const FAN_PRESETS = [0, 25, 50, 75, 100] as const;

/** Сколько ждать подтверждения от принтера, прежде чем вернуть его значение. */
export const FAN_PENDING_MS = 6000;

/** Допуск сравнения: принтеры округляют обороты (Bambu — шагами по ~6.7 %). */
const TOLERANCE = 4;

export interface FanPending {
  value: number;
  since: number;
}

/** Что показывать: выбранное пользователем, пока принтер не догнал или не истёк срок. */
export function shownPercent(reported: number | null, pending: FanPending | undefined, now: number): number {
  if (pending && now - pending.since < FAN_PENDING_MS) {
    if (reported === null || Math.abs(reported - pending.value) > TOLERANCE) return pending.value;
  }
  return reported ?? 0;
}

/** Ожидание снимается, когда принтер подтвердил значение или вышел срок. */
export function isSettled(reported: number | null, pending: FanPending, now: number): boolean {
  return (
    now - pending.since >= FAN_PENDING_MS ||
    (reported !== null && Math.abs(reported - pending.value) <= TOLERANCE)
  );
}

/** Длительность оборота значка, с; `null` — вентилятор стоит. */
export function spinSeconds(percent: number): number | null {
  if (percent <= 0) return null;
  return Math.max(0.35, 2.4 - (percent / 100) * 2.05);
}
