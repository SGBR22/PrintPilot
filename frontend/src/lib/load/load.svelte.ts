/**
 * Показ нагрузки. Выключен — ничего не измеряется; включён — раз в две секунды
 * и только пока окно на виду. Выбор у каждого устройства свой.
 */
import { getLoad } from '$lib/api/client';

export interface LoadSample {
  /** Доля процессора от всех ядер, %. `null` здесь и ниже — данных нет. */
  app_cpu: number | null;
  app_memory: number | null;
  system_cpu?: number | null;
  system_memory: number | null;
  total_memory: number | null;
  /** Только телефон. */
  phone?: {
    temperature: number | null;
    watts: number | null;
    plugged: boolean;
    thermal: number;
    /** Сколько элементов сейчас движется на экране. */
    moving: number;
  };
}

/** Счётчики Android; `current` — мкА, у части телефонов мА. */
export interface PhoneCounters {
  cpu_ms: number;
  at_ms: number;
  cores: number;
  app_memory: number;
  system_memory: number;
  total_memory: number;
  temperature_tenths?: number | null;
  voltage_mv?: number | null;
  current?: number | null;
  plugged: boolean;
  thermal: number;
}

const KEY = 'pp.load';
const EVERY_MS = 2_000;
/** Прошлый замер старше — доля получилась бы средней за минуты. */
const STALE_MS = 10_000;
/** Ток меньше 10 мА при включённом экране невозможен: значит, число в мА. */
const MICROAMPS_FROM = 10_000;

export function phoneSample(now: PhoneCounters, before: PhoneCounters | null, moving: number): LoadSample {
  const passed = before ? now.at_ms - before.at_ms : 0;
  const cpu = before && passed > 0 && passed < STALE_MS ? ((now.cpu_ms - before.cpu_ms) / passed / now.cores) * 100 : null;
  const current = now.current ? Math.abs(now.current) : null;
  const amps = current === null ? null : current / (current >= MICROAMPS_FROM ? 1e6 : 1e3);
  return {
    app_cpu: cpu,
    app_memory: now.app_memory,
    system_memory: now.system_memory,
    total_memory: now.total_memory,
    phone: {
      temperature: now.temperature_tenths == null ? null : now.temperature_tenths / 10,
      watts: now.plugged || amps === null || !now.voltage_mv ? null : (amps * now.voltage_mv) / 1_000,
      plugged: now.plugged,
      thermal: now.thermal,
      moving,
    },
  };
}

function saved(): boolean {
  try {
    return localStorage.getItem(KEY) === '1';
  } catch {
    return false;
  }
}

export const loadState = $state<{ on: boolean; sample: LoadSample | null }>({ on: saved(), sample: null });

export function showLoad(on: boolean): void {
  loadState.on = on;
  try {
    localStorage.setItem(KEY, on ? '1' : '0');
  } catch {
    // Хранилище закрыто: выбор доживёт до перезапуска.
  }
}

/** Запускает замеры, возвращает остановку. Телефон передаёт свой источник. */
export function watchLoad(read: () => Promise<LoadSample> = getLoad): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;

  async function tick(): Promise<void> {
    if (stopped || document.hidden) return;
    const sample = await read().catch(() => null);
    if (stopped) return;
    loadState.sample = sample;
    clearTimeout(timer);
    timer = setTimeout(() => void tick(), EVERY_MS);
  }
  function wake(): void {
    clearTimeout(timer);
    void tick();
  }

  document.addEventListener('visibilitychange', wake);
  void tick();
  return () => {
    stopped = true;
    clearTimeout(timer);
    document.removeEventListener('visibilitychange', wake);
    loadState.sample = null;
  };
}
