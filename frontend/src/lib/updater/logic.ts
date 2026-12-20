/**
 * Чистая логика обновлений: разбор списка изменений, оценка ошибок, прогресс.
 *
 * Здесь нет ни Tauri, ни состояния — только функции, которые можно проверить
 * тестами без запуска приложения.
 */

/** Вид ошибки обновления, приведённый к понятным пользователю сообщениям. */
export type UpdateErrorKind =
  | 'offline'
  | 'signature'
  | 'server'
  | 'install'
  | 'unsupported'
  | 'unknown';

/** Прогресс загрузки: сколько байт получено и сколько всего (если известно). */
export interface DownloadProgress {
  downloaded: number;
  total: number | null;
}

/**
 * Разбирает `notes` из манифеста обновления в список строк.
 *
 * В манифест попадает markdown из тела релиза: заголовки, списки, пустые
 * строки. Для интерфейса нужен короткий список пунктов, поэтому маркеры
 * списков срезаются, а служебная разметка (`#`, `**`) убирается.
 */
export function describeReleaseNotes(body: string | null | undefined): string[] {
  if (!body) return [];
  const lines = body
    .split(/\r?\n/)
    .map((line) =>
      line
        .trim()
        .replace(/^#{1,6}\s+/, '')
        .replace(/^[-*•]\s+/, '')
        .replace(/\*\*(.+?)\*\*/g, '$1')
        .replace(/`([^`]+)`/g, '$1')
        .trim(),
    )
    .filter((line) => line !== '');
  return lines;
}

/** Доля загрузки 0…1 или `null`, если общий размер неизвестен. */
export function downloadRatio(progress: DownloadProgress): number | null {
  if (!progress.total || progress.total <= 0) return null;
  const ratio = progress.downloaded / progress.total;
  return Math.min(1, Math.max(0, ratio));
}

/**
 * Приводит ошибку плагина к виду, по которому выбирается сообщение.
 *
 * Плагин не отдаёт машинный код ошибки, поэтому различаем случаи по тексту.
 * Классификация намеренно консервативная: всё неопознанное — `unknown`,
 * чтобы интерфейс не обещал «нет интернета» там, где причина другая.
 */
export function classifyUpdateError(error: unknown): UpdateErrorKind {
  const message = describeError(error).toLowerCase();

  if (
    /signature|minisign|verify|подпис|invalid public key|signature verification failed/.test(
      message,
    )
  ) {
    return 'signature';
  }
  if (
    /error sending request|dns|failed to fetch|network|connect|timed? ?out|unreachable|proxy|offline/.test(
      message,
    )
  ) {
    return 'offline';
  }
  if (/status|http|404|500|502|503|bad gateway|rate limit/.test(message)) {
    return 'server';
  }
  if (/install|installer|extract|permission denied|access is denied/.test(message)) {
    return 'install';
  }
  if (/not (supported|found)|unsupported|updater is not enabled|not available in this environment/.test(message)) {
    return 'unsupported';
  }
  return 'unknown';
}

/** Текст ошибки для журнала и подсказки, без пустых значений. */
export function describeError(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object' && 'message' in error) {
    return String((error as { message?: unknown }).message ?? '');
  }
  return String(error ?? '');
}

/** Сравнение версий вида `0.2.0-alpha`: возвращает `true`, если `next` новее. */
export function isNewerVersion(next: string, current: string): boolean {
  const parse = (value: string): { numbers: number[]; prerelease: string } => {
    const [main = '', prerelease = ''] = value.trim().replace(/^v/, '').split('-');
    return {
      numbers: main.split('.').map((part) => Number.parseInt(part, 10) || 0),
      prerelease,
    };
  };

  const left = parse(next);
  const right = parse(current);
  const length = Math.max(left.numbers.length, right.numbers.length);

  for (let index = 0; index < length; index += 1) {
    const a = left.numbers[index] ?? 0;
    const b = right.numbers[index] ?? 0;
    if (a !== b) return a > b;
  }

  // При равных числах версия без суффикса считается новее предварительной.
  if (left.prerelease === right.prerelease) return false;
  if (left.prerelease === '') return true;
  if (right.prerelease === '') return false;
  return left.prerelease > right.prerelease;
}

/**
 * Крупное обновление: сменилась первая или вторая цифра версии (0.6.x → 0.7.0, 0.x → 1.0).
 * О нём сообщаем даже при выключенной автопроверке.
 */
export function isMajorUpdate(next: string, current: string): boolean {
  const head = (value: string) =>
    value.trim().replace(/^v/, '').split('-')[0]!.split('.').slice(0, 2).map((part) => Number.parseInt(part, 10) || 0);
  const [a0, a1] = head(next);
  const [b0, b1] = head(current);
  return a0! > b0! || (a0 === b0 && a1! > b1!);
}
