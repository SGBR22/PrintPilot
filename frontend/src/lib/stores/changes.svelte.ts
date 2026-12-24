/**
 * Правки с других устройств. Ядро присылает номера изменений по темам, экран
 * читает `revision(тема)` в `$effect` и перечитывает свои данные.
 */
import { type ChangeTopic, type Revisions, watchChanges } from '$lib/api/client';

export const changesState = $state({
  /** Поток открыт: связь с ядром есть. */
  online: false,
  counts: {} as Partial<Record<ChangeTopic, number>>,
});

let last: Revisions | null = null;

/** Темы, изменившиеся между снимками; после перезапуска ядра — все известные. */
export function changedTopics(before: Revisions | null, after: Revisions): ChangeTopic[] {
  if (!before) return [];
  const topics = Object.keys(after.topics) as ChangeTopic[];
  return before.epoch === after.epoch ? topics.filter((topic) => before.topics[topic] !== after.topics[topic]) : topics;
}

/** Растёт при каждом изменении темы. */
export function revision(topic: ChangeTopic): number {
  return changesState.counts[topic] ?? 0;
}

export function startChangeStream(): () => void {
  const controller = new AbortController();
  let failed = false;
  void watchChanges(controller.signal, (value) => {
    changesState.online = value !== null;
    if (!value) {
      failed = true;
      return;
    }
    // Экраны открылись без связи и остались пустыми: перечитать всё.
    const topics = last || !failed ? changedTopics(last, value) : changedTopics({ epoch: '', topics: {} }, value);
    for (const topic of topics) changesState.counts[topic] = revision(topic) + 1;
    last = value;
  });
  return () => {
    controller.abort();
    changesState.online = false;
  };
}
