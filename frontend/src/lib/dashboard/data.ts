/**
 * Производные показатели для виджетов главной страницы.
 *
 * Все расчёты выполняются над уже загруженным складом: процеты остатка
 * приходят из ядра (`remaining_percent`), а здесь только группировка
 * и фильтрация. Никаких демонстрационных значений: пустой склад даёт пустые
 * списки, а не «похожие на правду» числа.
 */

import type { LowStockThreshold, MaterialType, Spool, SpoolSummary } from '$lib/api/types';

/** Один материал в распределении остатков. */
export interface MaterialSlice {
  material: MaterialType;
  /** Суммарный фактический остаток, г. */
  remaining: number;
  /** Суммарная номинальная масса, г. */
  nominal: number;
  /** Сколько катушек этого материала. */
  count: number;
  /** Доля остатка материала от всего склада, %. */
  share: number;
}

/**
 * Распределение фактических остатков по типам материалов.
 *
 * Сортировка по убыванию остатка: первые строки — то, чего больше всего.
 * Материалы без катушек в список не попадают.
 */
export function materialBreakdown(spools: readonly Spool[]): MaterialSlice[] {
  const totals = new Map<MaterialType, { remaining: number; nominal: number; count: number }>();
  for (const spool of spools) {
    const current = totals.get(spool.material) ?? { remaining: 0, nominal: 0, count: 0 };
    totals.set(spool.material, {
      remaining: current.remaining + spool.remaining_weight_g,
      nominal: current.nominal + spool.nominal_weight_g,
      count: current.count + 1,
    });
  }

  const remainingTotal = spools.reduce((sum, spool) => sum + spool.remaining_weight_g, 0);
  return [...totals.entries()]
    .map(([material, value]) => ({
      material,
      remaining: value.remaining,
      nominal: value.nominal,
      count: value.count,
      share: remainingTotal > 0 ? (value.remaining / remainingTotal) * 100 : 0,
    }))
    .sort((a, b) => b.remaining - a.remaining || a.material.localeCompare(b.material));
}

/** Катушка ниже порога: сравнение по проценту или по массе. */
export function isBelowThreshold(spool: Spool, threshold: LowStockThreshold): boolean {
  const value = Number.isFinite(threshold.value) ? Math.max(0, threshold.value) : 0;
  if (threshold.unit === 'grams') {
    return spool.remaining_weight_g < value;
  }
  return spool.remaining_percent < value;
}

/**
 * Катушки, которые заканчиваются: сначала самые пустые.
 *
 * Порядок по проценту, затем по остатку — пользователю важнее «что кончится
 * раньше», а не самая маленькая катушка.
 */
export function lowStockSpools(
  spools: readonly Spool[],
  threshold: LowStockThreshold,
): Spool[] {
  return spools
    .filter((spool) => isBelowThreshold(spool, threshold))
    .sort(
      (a, b) =>
        a.remaining_percent - b.remaining_percent ||
        a.remaining_weight_g - b.remaining_weight_g ||
        a.name.localeCompare(b.name),
    );
}

/** Катушка по идентификатору; `undefined`, если её удалили. */
export function findSpool(spools: readonly Spool[], id: string | undefined): Spool | undefined {
  if (!id) return undefined;
  return spools.find((spool) => spool.id === id);
}

/** Подпись катушки: производитель и наименование без дублирования. */
export function spoolTitle(spool: Spool): string {
  const manufacturer = spool.manufacturer.trim();
  const name = spool.name.trim();
  if (manufacturer === '') return name;
  if (name.toLowerCase().startsWith(manufacturer.toLowerCase())) return name;
  return `${manufacturer} ${name}`;
}

/** Заполненность склада в процентах от номинальной массы. */
export function fillPercent(summary: SpoolSummary): number {
  if (!Number.isFinite(summary.remaining_percent)) return 0;
  return Math.min(100, Math.max(0, summary.remaining_percent));
}
