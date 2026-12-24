/**
 * Обыск виджетов в «Убежище»: раз открытая доска ещё полчаса после ухода с неё
 * открывается сразу. Память живёт до закрытия программы.
 */
export const SEARCH_TTL_MS = 30 * 60_000;

let seenAt = -Infinity;

export function isSearched(now: number = Date.now()): boolean {
  return now - seenAt < SEARCH_TTL_MS;
}

export function markSearched(now: number = Date.now()): void {
  seenAt = now;
}
