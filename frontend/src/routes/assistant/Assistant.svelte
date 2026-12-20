<script lang="ts" module>
  import type { ChatReply, ChatTurn } from '$lib/api/client';

  type Card = ChatReply['pending'][number] & {
    state: 'waiting' | 'running' | 'done' | 'failed';
    result?: string;
  };
  type Message = ChatTurn & { steps?: ChatReply['steps']; cards?: Card[] };

  // Переписка живёт, пока открыто приложение: переход на другой экран её не теряет.
  const chat = $state<{ messages: Message[] }>({ messages: [] });

  /** Ctrl+Пробел на другом экране: открыть помощника и сразу слушать. */
  export const voice = $state({ armed: false });
</script>

<script lang="ts">
  /**
   * Встроенный ИИ-помощник: установка модели и чат.
   *
   * Модель работает в ядре на этом ПК; экран только показывает переписку
   * и шаги агента.
   */

  import { onDestroy, onMount, tick } from 'svelte';

  import { navigate } from '$app/router.svelte';
  import type { RouteId } from '$app/router';
  import type { AssistantStatus } from '$lib/api/client';
  import {
    chatAssistant,
    confirmAssistant,
    getAssistant,
    installAssistant,
    installVoice,
    stopAssistant,
    transcribeVoice,
  } from '$lib/api/client';
  import type { Recording } from '$lib/assistant/wav';
  import { VOICE_RATE, startRecording } from '$lib/assistant/wav';
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import MemoryPanel from './MemoryPanel.svelte';

  let status = $state<AssistantStatus | null>(null);
  let choice = $state<string | null>(null);
  let draft = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);
  let log = $state<HTMLElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let recording: Recording | null = null;
  let memoryVersion = $state(0);
  let listening = $state<'idle' | 'starting' | 'recording' | 'recognizing'>('idle');

  const gb = (bytes: number) => (bytes / 1024 ** 3).toFixed(1);
  const installed = $derived(status?.models.filter((model) => model.installed) ?? []);
  const model = $derived(
    installed.find((item) => item.id === status?.running) ??
      installed.find((item) => item.id === status?.recommended) ??
      installed[0] ??
      null,
  );
  const selected = $derived(choice ?? status?.recommended ?? null);

  async function refresh(): Promise<void> {
    try {
      status = await getAssistant();
    } catch (cause) {
      console.warn('[assistant] status failed', cause);
    }
    clearTimeout(timer);
    // Пока идёт скачивание или загрузка, состояние меняется каждую секунду.
    if (status && (status.phase === 'downloading' || status.phase === 'starting' || busy)) {
      timer = setTimeout(() => void refresh(), 1000);
    }
  }

  async function install(): Promise<void> {
    if (!selected) return;
    error = null;
    try {
      await installAssistant(selected);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
    await refresh();
  }

  async function send(): Promise<void> {
    const text = draft.trim();
    if (!text || busy || !model) return;
    error = null;
    draft = '';
    chat.messages.push({ role: 'user', content: text });
    busy = true;
    void refresh();
    await scrollDown();
    try {
      // Модели уходит только текст: шаги агента — для показа.
      const history = chat.messages.slice(-40).map(({ role, content }) => ({ role, content }));
      const reply = await chatAssistant(model.id, history);
      chat.messages.push({
        role: 'assistant',
        content: reply.reply,
        steps: reply.steps,
        cards: reply.pending.map((item) => ({ ...item, state: 'waiting' })),
      });
      if (reply.steps.some((step) => step.tool === 'remember' && step.ok)) memoryVersion += 1;
      for (const action of reply.actions) {
        if (action.kind === 'navigate') navigate(action.screen as RouteId);
      }
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busy = false;
      await refresh();
      await scrollDown();
    }
  }

  // Подтверждение уходит в ядро напрямую: модель в нём не участвует.
  async function decide(card: Card, approve: boolean): Promise<void> {
    if (card.state !== 'waiting') return;
    card.state = 'running';
    try {
      const { message } = await confirmAssistant(card.id, approve);
      card.state = 'done';
      card.result = message;
    } catch (cause) {
      card.state = 'failed';
      card.result = cause instanceof Error ? cause.message : String(cause);
    }
    // Итог видит и модель: он уходит в историю как реплика помощника.
    chat.messages.push({ role: 'assistant', content: card.result ?? '' });
    await scrollDown();
  }

  async function startVoice(): Promise<void> {
    if (listening !== 'idle' || busy || !model || !status?.voice_installed) return;
    error = null;
    listening = 'starting';
    try {
      recording = await startRecording();
      listening = 'recording';
    } catch (cause) {
      console.warn('[assistant] microphone failed', cause);
      error = t('assistant.voice.denied');
      listening = 'idle';
    }
  }

  async function stopVoice(): Promise<void> {
    if (listening !== 'recording' || !recording) return;
    const current = recording;
    recording = null;
    listening = 'recognizing';
    try {
      const wav = await current.stop();
      // Короче трети секунды — случайное нажатие.
      if (wav.length < 44 + VOICE_RATE * 2 * 0.3) return;
      const { text } = await transcribeVoice(wav);
      if (text.trim() === '') {
        error = t('assistant.voice.empty');
        return;
      }
      draft = text.trim();
      listening = 'idle';
      await send();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      listening = 'idle';
    }
  }

  function isVoiceKey(event: KeyboardEvent): boolean {
    return event.code === 'Space' && event.ctrlKey;
  }

  function onWindowKeyDown(event: KeyboardEvent): void {
    if (!isVoiceKey(event)) return;
    event.preventDefault();
    if (!event.repeat) void startVoice();
  }

  function onWindowKeyUp(event: KeyboardEvent): void {
    if (event.code === 'Space' || event.key === 'Control') void stopVoice();
  }

  async function enableVoice(): Promise<void> {
    error = null;
    try {
      await installVoice();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
    await refresh();
  }

  async function unload(): Promise<void> {
    await stopAssistant().catch((cause) => console.warn('[assistant] stop failed', cause));
    await refresh();
  }

  async function scrollDown(): Promise<void> {
    await tick();
    log?.scrollTo({ top: log.scrollHeight });
  }

  function onKey(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
  }

  function toolLabel(tool: string): string {
    const key = `assistant.tool.${tool}` as TranslationKey;
    const label = t(key);
    return label === key ? tool : label;
  }

  onMount(() => {
    void refresh().then(async () => {
      await scrollDown();
      if (voice.armed) {
        voice.armed = false;
        await startVoice();
      }
    });
  });
  onDestroy(() => {
    clearTimeout(timer);
    void recording?.stop();
  });
</script>

<svelte:window onkeydown={onWindowKeyDown} onkeyup={onWindowKeyUp} />

<div class="pp-page assistant">
  <header class="pp-page__header">
    <span class="pp-label">{t('assistant.kicker')}</span>
    <h1 class="pp-page__title">{t('assistant.title')}</h1>
    <p class="pp-page__subtitle">{t('assistant.subtitle')}</p>
  </header>

  {#if status && !status.supported}
    <p class="note">{t('assistant.unsupported')}</p>
  {:else if status && !model}
    <section class="setup surface">
      <h2>{t('assistant.setup.title')}</h2>
      <p class="muted">{t('assistant.setup.text')}</p>
      <p class="muted">
        {status.vram_mib
          ? t('assistant.setup.vram', { gb: (status.vram_mib / 1024).toFixed(0) })
          : t('assistant.setup.novram')}
      </p>
      <div class="models" role="radiogroup" aria-label={t('assistant.model')}>
        {#each status.models as item (item.id)}
          <label class="model" class:is-selected={selected === item.id}>
            <input
              type="radio"
              name="model"
              value={item.id}
              checked={selected === item.id}
              disabled={status.phase === 'downloading'}
              onchange={() => (choice = item.id)}
            />
            <span class="model__name">{item.label}</span>
            <span class="muted">{gb(item.size)} ГБ</span>
            {#if item.id === status.recommended}
              <span class="badge">{t('assistant.setup.recommended')}</span>
            {/if}
          </label>
        {/each}
      </div>
      {#if status.phase === 'downloading'}
        <progress max={status.total || 1} value={status.done}></progress>
        <p class="muted">
          {t('assistant.setup.downloading', { done: gb(status.done), total: gb(status.total) })}
        </p>
      {:else}
        <div><Button variant="solid" onclick={install}>{t('assistant.setup.install')}</Button></div>
      {/if}
      {#if status.phase === 'failed'}
        <p class="error" role="alert">{status.message}</p>
      {/if}
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
    </section>
  {:else if status && model}
    <section class="chat surface">
      <div class="chat__bar">
        <span class="muted">{t('assistant.model')}: {model.label}</span>
        <span class="spacer"></span>
        {#if status.phase === 'downloading'}
          <span class="muted">
            {t('assistant.setup.downloading', { done: gb(status.done), total: gb(status.total) })}
          </span>
        {:else if !status.voice_installed}
          <Button onclick={enableVoice}>{t('assistant.voice.install')}</Button>
        {/if}
        <Button onclick={() => (chat.messages = [])} disabled={busy || chat.messages.length === 0}>
          {t('assistant.clear')}
        </Button>
        <Button onclick={unload} disabled={busy || !status.running}>{t('assistant.unload')}</Button>
      </div>
      <div class="chat__log" bind:this={log} aria-live="polite">
        {#if chat.messages.length === 0}
          <p class="muted empty">{t('assistant.empty')}</p>
          <p class="muted empty">{t('assistant.readonly')}</p>
        {/if}
        {#each chat.messages as message, index (index)}
          <div class="msg" data-role={message.role}>
            <p>{message.content}</p>
            {#each message.cards ?? [] as card (card.id)}
              <div class="card" data-state={card.state}>
                <p class="card__summary">{card.summary}</p>
                {#if card.state === 'waiting' || card.state === 'running'}
                  <div class="card__buttons">
                    <Button onclick={() => decide(card, true)} disabled={card.state === 'running'}>
                      {t('assistant.allow')}
                    </Button>
                    <Button onclick={() => decide(card, false)} disabled={card.state === 'running'}>
                      {t('assistant.deny')}
                    </Button>
                  </div>
                {:else}
                  <p class="muted">{card.result}</p>
                {/if}
              </div>
            {/each}
            {#if message.steps?.length}
              <div class="steps">
                {#each message.steps as step, stepIndex (stepIndex)}
                  <span class="step" class:is-failed={!step.ok}>{toolLabel(step.tool)}</span>
                {/each}
              </div>
            {/if}
          </div>
        {/each}
        {#if listening === 'recording'}
          <p class="recording" role="status">{t('assistant.voice.recording')}</p>
        {:else if listening === 'recognizing'}
          <p class="muted" role="status">{t('assistant.voice.recognizing')}</p>
        {/if}
        {#if busy}
          <p class="muted">
            {status.phase === 'starting' ? t('assistant.setup.starting') : t('assistant.thinking')}
          </p>
        {/if}
      </div>
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      <form
        class="chat__input"
        onsubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <textarea
          bind:value={draft}
          rows="2"
          maxlength="4000"
          placeholder={t('assistant.placeholder')}
          onkeydown={onKey}
          aria-label={t('assistant.placeholder')}
        ></textarea>
        {#if status.voice_installed}
          <button
            type="button"
            class="mic"
            class:is-on={listening === 'recording'}
            disabled={busy || listening === 'recognizing'}
            title={t('assistant.voice.hold')}
            aria-label={t('assistant.voice.hold')}
            onpointerdown={() => void startVoice()}
            onpointerup={() => void stopVoice()}
            onpointerleave={() => void stopVoice()}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M5 11a7 7 0 0 0 14 0 M12 18v3" />
            </svg>
          </button>
        {/if}
        <Button variant="solid" type="submit" disabled={busy || draft.trim() === ''}>
          {t('assistant.send')}
        </Button>
      </form>
    </section>
    <MemoryPanel version={memoryVersion} />
  {/if}
</div>

<style>
  .assistant {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .surface {
    background: var(--pp-surface);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    padding: 20px;
  }

  .setup {
    display: grid;
    gap: 12px;
    max-width: 560px;
  }

  .setup h2 {
    margin: 0;
    font-size: 1.1rem;
  }

  .models {
    display: grid;
    gap: 8px;
  }

  .model {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    cursor: pointer;
  }

  .model.is-selected {
    border-color: var(--pp-accent);
  }

  .model__name {
    font-weight: 600;
  }

  .badge {
    margin-left: auto;
    font-size: 0.75rem;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  progress {
    width: 100%;
  }

  .chat {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 12px;
    min-height: 420px;
  }

  .chat__bar {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .spacer {
    flex: 1;
  }

  .chat__log {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 10px;
    overflow-y: auto;
    max-height: 60vh;
  }

  .msg {
    max-width: 78%;
    padding: 10px 14px;
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-2);
  }

  .msg[data-role='user'] {
    align-self: flex-end;
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .msg p {
    margin: 0;
    white-space: pre-wrap;
  }

  .steps {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 6px;
  }

  .step {
    font-size: 0.72rem;
    padding: 1px 8px;
    border-radius: 999px;
    border: 1px solid var(--pp-line);
    opacity: 0.8;
  }

  .card {
    display: grid;
    gap: 8px;
    margin-top: 8px;
    padding: 10px 12px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
  }

  .card[data-state='done'],
  .card[data-state='failed'] {
    border-color: var(--pp-line);
  }

  .card[data-state='failed'] .muted {
    color: var(--pp-danger);
    opacity: 1;
  }

  .card__summary {
    font-weight: 600;
  }

  .card__buttons {
    display: flex;
    gap: 8px;
  }

  .step.is-failed {
    text-decoration: line-through;
  }

  .recording {
    margin: 0;
    color: var(--pp-danger);
    font-weight: 600;
  }

  .mic {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 999px;
    border: 1px solid var(--pp-line);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .mic svg {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
  }

  .mic.is-on {
    border-color: var(--pp-danger);
    color: var(--pp-danger);
  }

  .mic:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .chat__input {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }

  textarea {
    flex: 1;
    resize: vertical;
    font: inherit;
    padding: 10px 12px;
    border-radius: var(--pp-radius);
    border: 1px solid var(--pp-line);
    background: transparent;
    color: inherit;
  }

  .muted {
    opacity: 0.7;
    margin: 0;
  }

  .empty {
    max-width: 60ch;
  }

  .error {
    color: var(--pp-danger);
    margin: 0;
  }

  .note {
    opacity: 0.8;
  }
</style>
