<script lang="ts" module>
  import type { ChatReply, ChatTurn, ShowSpools } from '$lib/api/client';
  import { confirmAssistant } from '$lib/api/client';

  export type Card = ChatReply['pending'][number] & {
    state: 'waiting' | 'running' | 'done' | 'failed';
    result?: string;
  };
  type Message = ChatTurn & {
    steps?: ChatReply['steps'];
    cards?: Card[];
    spools?: ShowSpools;
    episode?: number | null;
    /** Оценка ответа; `asking` — ждём, как было правильно. */
    rating?: 'good' | 'asking' | 'bad';
    /** Только что пришёл: слова появляются по очереди. */
    fresh?: boolean;
  };

  // Переписка живёт, пока открыто приложение: переход на другой экран её не теряет.
  // Ответ тоже продолжает идти, поэтому и признак занятости общий.
  export const chat = $state<{ messages: Message[]; think: boolean; busy: boolean }>({
    messages: [],
    think: false,
    busy: false,
  });
  let answering: AbortController | null = null;

  // Подтверждение уходит в ядро напрямую: модель в нём не участвует.
  export async function decide(card: Card, approve: boolean): Promise<void> {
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
  }

  /** Ctrl+Пробел на другом экране: открыть помощника и сразу слушать. */
  export const voice = $state({ armed: false });
</script>

<script lang="ts">
  /**
   * Встроенный ИИ-помощник: модели, чат и самообучение.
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
    getAssistant,
    rateAnswer,
    selectModel,
    stopAssistant,
    transcribeVoice,
  } from '$lib/api/client';
  import { pieces } from '$lib/assistant/reply';
  import SpoolCards from '$lib/assistant/SpoolCards.svelte';
  import type { Recording } from '$lib/assistant/wav';
  import { VOICE_RATE, startRecording } from '$lib/assistant/wav';
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';
  import { changesState, revision } from '$lib/stores/changes.svelte';
  import type { TranslationKey } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import MemoryPanel from './MemoryPanel.svelte';
  import ModelPanel from './ModelPanel.svelte';

  let status = $state<AssistantStatus | null>(null);
  let showModels = $state(false);
  let correction = $state('');
  let draft = $state('');
  const busy = $derived(chat.busy);
  let error = $state<string | null>(null);
  let log = $state<HTMLElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let recording: Recording | null = null;
  let memoryVersion = $state(0);
  let listening = $state<'idle' | 'starting' | 'recording' | 'recognizing'>('idle');

  const model = $derived(status?.engine_ready ? status.model : null);
  const voiceReady = $derived(Boolean(status?.voice_engine_ready && status.voice));
  const examples = [1, 2, 3, 4].map((index) => `assistant.example.${index}` as TranslationKey);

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

  /** Выбор в списке: скачанная модель включается сразу, остальные — в панели моделей. */
  async function choose(event: Event & { currentTarget: HTMLSelectElement }): Promise<void> {
    const id = event.currentTarget.value;
    const item = [...(status?.models ?? []), ...(status?.voices ?? [])].find((one) => one.id === id);
    if (!item?.installed) {
      showModels = true;
      event.currentTarget.value = event.currentTarget.dataset.current ?? '';
      return;
    }
    error = null;
    try {
      await selectModel(id);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
    await refresh();
  }

  /** Новый чат: останавливает ответ и стирает переписку. */
  function clearChat(): void {
    answering?.abort();
    chat.messages = [];
    draft = '';
    error = null;
  }

  async function rate(message: Message, good: boolean, text?: string): Promise<void> {
    if (message.episode == null) return;
    message.rating = good ? 'good' : 'bad';
    correction = '';
    try {
      await rateAnswer(message.episode, good, text);
      memoryVersion += 1;
    } catch (cause) {
      message.rating = undefined;
      error = cause instanceof Error ? cause.message : String(cause);
    }
  }

  async function send(): Promise<void> {
    const text = draft.trim();
    if (!text || busy || !model) return;
    error = null;
    draft = '';
    for (const message of chat.messages) message.fresh = false;
    chat.messages.push({ role: 'user', content: text });
    chat.busy = true;
    const current = new AbortController();
    answering = current;
    void refresh();
    await scrollDown();
    try {
      // Модели уходит только текст: шаги агента — для показа.
      const history = chat.messages.slice(-40).map(({ role, content }) => ({
        role,
        content: content.slice(0, 4000),
      }));
      const reply = await chatAssistant(model, history, chat.think, current.signal);
      // Чат очистили, пока шёл ответ: он уже не нужен.
      if (current.signal.aborted) return;
      chat.messages.push({
        role: 'assistant',
        content: reply.reply,
        steps: reply.steps,
        cards: reply.pending.map((item) => ({ ...item, state: 'waiting' })),
        spools: reply.actions.find((action) => action.kind === 'show_spools'),
        episode: reply.episode,
        fresh: true,
      });
      memoryVersion += 1;
      for (const action of reply.actions) {
        if (action.kind === 'navigate') navigate(action.screen as RouteId);
      }
    } catch (cause) {
      // Ответа нет: вопрос возвращается в поле, чтобы поправить и отправить снова.
      if (chat.messages.length > 0) {
        chat.messages.pop();
        draft ||= text;
        if (!current.signal.aborted) error = cause instanceof Error ? cause.message : String(cause);
      }
    } finally {
      chat.busy = false;
      answering = null;
      await refresh();
      await scrollDown();
    }
  }

  async function startVoice(): Promise<void> {
    if (listening !== 'idle' || busy || !model || !voiceReady) return;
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

  async function unload(): Promise<void> {
    await stopAssistant().catch((cause) => console.warn('[assistant] stop failed', cause));
    await refresh();
  }

  async function scrollDown(): Promise<void> {
    await tick();
    log?.scrollTo({ top: log.scrollHeight, behavior: 'smooth' });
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
    <span class="pp-label">{t(device.phone ? 'm.assistant.kicker' : 'assistant.kicker')}</span>
    <h1 class="pp-page__title">{t('assistant.title')}</h1>
    <p class="pp-page__subtitle">{t('assistant.subtitle')}</p>
  </header>
  {#if device.phone}
    <p class="note">{t(changesState.online ? 'm.assistant.where' : 'm.assistant.offline')}</p>
  {/if}

  {#if status && !status.supported}
    <p class="note">{t('assistant.unsupported')}</p>
  {:else if status}
    <div class="pp-split desk">
    {#if !model}
      <section class="surface setup">
        <h2>{t('assistant.setup.title')}</h2>
        <p class="muted">{t(device.phone ? 'm.assistant.setup' : 'assistant.setup.text')}</p>
        <p class="muted">
          {status.vram_mib
            ? t(device.phone ? 'm.assistant.vram' : 'assistant.setup.vram', { gb: (status.vram_mib / 1024).toFixed(1) })
            : t('assistant.setup.novram')}
        </p>
        <ModelPanel {status} onchange={refresh} />
      </section>
    {:else}
      <section class="chat surface" class:is-busy={busy}>
        <div class="chat__bar">
          <label class="pick">
            <span class="muted">{t('assistant.model')}</span>
            <select value={model} data-current={model} disabled={busy} onchange={choose}>
              <optgroup label={t(device.phone ? 'm.assistant.here' : 'assistant.models.here')}>
                {#each status.models.filter((item) => item.installed) as item (item.id)}
                  <option value={item.id}>{item.label}</option>
                {/each}
              </optgroup>
              <optgroup label={t('assistant.models.more')}>
                {#each status.models.filter((item) => !item.installed) as item (item.id)}
                  <option value={item.id}>{item.label}</option>
                {/each}
              </optgroup>
            </select>
          </label>
          <label class="pick">
            <span class="muted">{t('assistant.voice.model')}</span>
            <select
              value={voiceReady ? status.voice : ''}
              data-current={voiceReady ? status.voice : ''}
              disabled={busy || listening !== 'idle'}
              onchange={choose}
            >
              {#if !voiceReady}<option value="">{t('assistant.voice.off')}</option>{/if}
              <optgroup label={t(device.phone ? 'm.assistant.here' : 'assistant.models.here')}>
                {#each status.voices.filter((item) => item.installed) as item (item.id)}
                  <option value={item.id}>{item.label}</option>
                {/each}
              </optgroup>
              <optgroup label={t('assistant.models.more')}>
                {#each status.voices.filter((item) => !item.installed) as item (item.id)}
                  <option value={item.id}>{item.label}</option>
                {/each}
              </optgroup>
            </select>
          </label>
          <label class="think" title={t('assistant.think.hint')}>
            <input type="checkbox" bind:checked={chat.think} />
            {t('assistant.think')}
          </label>
          <span class="spacer"></span>
          <Button onclick={() => (showModels = !showModels)}>{t('assistant.models')}</Button>
          {#if status.running}
            <Button onclick={unload} disabled={busy}>{t('assistant.unload')}</Button>
          {/if}
          <Button onclick={clearChat} disabled={chat.messages.length === 0}>{t('assistant.clear')}</Button>
        </div>

        {#if showModels || status.phase === 'downloading'}
          <div class="drawer"><ModelPanel {status} {busy} onchange={refresh} /></div>
        {/if}

        <div class="chat__log" bind:this={log} aria-live="polite">
          {#if chat.messages.length === 0}
            <div class="welcome">
              <h2>{t('assistant.greeting')}</h2>
              <div class="examples">
                {#each examples as example, index (example)}
                  <button
                    type="button"
                    class="example"
                    style:--i={index}
                    disabled={busy}
                    onclick={() => {
                      draft = t(example);
                      void send();
                    }}>{t(example)}</button
                  >
                {/each}
              </div>
              <p class="muted">{t('assistant.readonly')}</p>
            </div>
          {/if}
          {#each chat.messages as message, index (index)}
            <div class="msg" class:is-wide={message.spools} data-role={message.role}>
              {#if message.role === 'assistant'}
                <p class:is-fresh={message.fresh}>
                  {#each pieces(message.content) as piece, order (order)}<span
                      class="word"
                      class:is-bold={piece.bold}
                      style:--i={Math.min(order, 60)}>{piece.text}</span
                    >{/each}
                </p>
              {:else}
                <p>{message.content}</p>
              {/if}
              {#if message.spools}<SpoolCards action={message.spools} />{/if}
              {#each message.cards ?? [] as card (card.id)}
                <div class="card" data-state={card.state}>
                  <p class="card__summary">{card.summary}</p>
                  {#if card.state === 'waiting' || card.state === 'running'}
                    <div class="card__buttons">
                      <Button
                        variant="solid"
                        onclick={() => void decide(card, true).then(scrollDown)}
                        disabled={card.state === 'running'}
                      >
                        {t('assistant.allow')}
                      </Button>
                      <Button onclick={() => void decide(card, false).then(scrollDown)} disabled={card.state === 'running'}>
                        {t('assistant.deny')}
                      </Button>
                    </div>
                  {:else}
                    <p class="muted">{card.result}</p>
                  {/if}
                </div>
              {/each}
              {#if message.steps?.length || message.episode}
                <div class="steps">
                  {#each message.steps ?? [] as step, stepIndex (stepIndex)}
                    <span class="step" class:is-failed={!step.ok} style:--i={stepIndex}>
                      {toolLabel(step.tool)}
                    </span>
                  {/each}
                  {#if message.episode && message.rating !== 'asking'}
                    <span class="rate">
                      <button
                        type="button"
                        aria-pressed={message.rating === 'good'}
                        title={t('assistant.good')}
                        aria-label={t('assistant.good')}
                        onclick={() => rate(message, true)}
                      >
                        <svg viewBox="0 0 24 24" aria-hidden="true">
                          <path d="M7 11v9H4v-9z M7 11l4-8a2.5 2.5 0 0 1 2.5 2.5V9H19a2 2 0 0 1 2 2.3l-1.2 7A2 2 0 0 1 17.8 20H7" />
                        </svg>
                      </button>
                      <button
                        type="button"
                        aria-pressed={message.rating === 'bad'}
                        title={t('assistant.bad')}
                        aria-label={t('assistant.bad')}
                        onclick={() => (message.rating = 'asking')}
                      >
                        <svg viewBox="0 0 24 24" aria-hidden="true" class="is-down">
                          <path d="M7 11v9H4v-9z M7 11l4-8a2.5 2.5 0 0 1 2.5 2.5V9H19a2 2 0 0 1 2 2.3l-1.2 7A2 2 0 0 1 17.8 20H7" />
                        </svg>
                      </button>
                    </span>
                    {#if message.rating}
                      <span class="muted learned" role="status">
                        {t(message.rating === 'good' ? 'assistant.learned.good' : 'assistant.learned.bad')}
                      </span>
                    {/if}
                  {/if}
                </div>
              {/if}
              {#if message.rating === 'asking'}
                <form
                  class="correct"
                  onsubmit={(event) => {
                    event.preventDefault();
                    void rate(message, false, correction);
                  }}
                >
                  <label>
                    {t('assistant.correct')}
                    <input
                      bind:value={correction}
                      maxlength="300"
                      placeholder={t('assistant.correct.placeholder')}
                    />
                  </label>
                  <div class="card__buttons">
                    <Button variant="solid" type="submit" disabled={correction.trim() === ''}>
                      {t('assistant.correct.save')}
                    </Button>
                    <Button onclick={() => rate(message, false)}>{t('assistant.correct.skip')}</Button>
                  </div>
                </form>
              {/if}
            </div>
          {/each}
          {#if busy}
            <div class="thinking" role="status">
              <!-- Слой за слоем, как печать: помощник строит ответ. -->
              <span class="layers" aria-hidden="true"><i></i><i></i><i></i><i></i></span>
              {status.phase === 'starting' ? t('assistant.setup.starting') : t('assistant.thinking')}
            </div>
          {/if}
        </div>

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
        <form
          class="chat__input"
          class:is-listening={listening === 'recording'}
          onsubmit={(event) => {
            event.preventDefault();
            void send();
          }}
        >
          {#if listening === 'recording' || listening === 'recognizing'}
            <div class="listening" role="status">
              <span class="wave" class:is-still={listening === 'recognizing'} aria-hidden="true">
                {#each [0, 1, 2, 3, 4, 5, 6] as bar (bar)}<i style:--i={bar}></i>{/each}
              </span>
              {t(listening === 'recording' ? 'assistant.voice.recording' : 'assistant.voice.recognizing')}
            </div>
          {:else}
            <textarea
              bind:value={draft}
              rows="2"
              maxlength="4000"
              placeholder={t('assistant.placeholder')}
              onkeydown={onKey}
              aria-label={t('assistant.placeholder')}
            ></textarea>
          {/if}
          {#if voiceReady}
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
          {#if busy}
            <Button onclick={() => answering?.abort()}>{t('assistant.stop')}</Button>
          {:else}
            <Button variant="solid" type="submit" disabled={draft.trim() === ''}>
              {t('assistant.send')}
            </Button>
          {/if}
        </form>
      </section>
    {/if}
    <aside class="pp-split__side"><MemoryPanel version={memoryVersion + revision('assistant')} /></aside>
    </div>
  {/if}
</div>

<style>
  .assistant {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .desk {
    flex: 1;
  }

  @media (min-width: 1500px) {
    .desk .chat {
      height: calc(100vh - 210px);
    }

    .desk .chat__log {
      max-height: none;
    }
  }

  .surface {
    padding: 18px 20px;
    background: var(--pp-surface);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius-lg);
    box-shadow: var(--pp-shadow);
  }

  .setup {
    display: grid;
    gap: 12px;
  }

  h2 {
    margin: 0;
    font-size: 1.1rem;
  }

  .chat {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 14px;
    min-height: 460px;
  }

  .chat__bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--pp-line);
  }

  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.85rem;
  }

  select {
    max-width: 190px;
    padding: 7px 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font: inherit;
    font-weight: 600;
  }

  option,
  optgroup {
    background: var(--pp-surface);
    color: var(--pp-ink);
  }

  .think {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.85rem;
    cursor: pointer;
  }

  .think input {
    accent-color: var(--pp-accent);
  }

  .spacer {
    flex: 1;
  }

  .drawer {
    max-height: 46vh;
    overflow-y: auto;
    animation: rise 320ms var(--pp-ease-out) both;
  }

  .chat__log {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 12px;
    min-height: 220px;
    max-height: 60vh;
    overflow-y: auto;
  }

  /* Одно движение на весь чат: короткий подъём с проявлением, без отскоков. */
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(14px);
    }
  }

  .welcome {
    display: grid;
    gap: 16px;
    margin: auto;
    max-width: 620px;
    text-align: center;
    animation: rise 420ms var(--pp-ease-out) both;
  }

  .welcome h2 {
    font-family: var(--pp-font-display);
    font-size: clamp(24px, 3vw, 34px);
    font-weight: var(--pp-title-weight);
    letter-spacing: var(--pp-title-tracking);
  }

  .examples {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }

  .example {
    padding: 9px 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    animation: rise 420ms var(--pp-ease-out) both;
    animation-delay: calc(80ms + var(--i) * 60ms);
    transition:
      background var(--pp-transition),
      color var(--pp-transition),
      border-color var(--pp-transition);
  }

  .example:hover:not(:disabled) {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .msg {
    max-width: min(78%, 68ch);
    align-self: flex-start;
    padding: 11px 15px;
    border-radius: var(--pp-radius-lg);
    border-bottom-left-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    animation: rise 320ms var(--pp-ease-out) both;
  }

  /* Карточкам нужна ширина, а короткий ответ сжал бы пузырь. */
  .msg.is-wide {
    width: 100%;
  }

  .msg[data-role='user'] {
    align-self: flex-end;
    border-radius: var(--pp-radius-lg);
    border-bottom-right-radius: var(--pp-radius-sm);
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .msg p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    line-height: 1.5;
  }

  .word.is-bold {
    font-weight: 650;
  }

  @keyframes word-in {
    from {
      opacity: 0;
    }
  }

  .is-fresh .word {
    animation: word-in 260ms var(--pp-ease-out) both;
    animation-delay: calc(var(--i) * 12ms);
  }

  .steps {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }

  .step {
    padding: 1px 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-size: 0.72rem;
    animation: rise 320ms var(--pp-ease-out) both;
    animation-delay: calc(120ms + var(--i) * 60ms);
  }

  .step.is-failed {
    text-decoration: line-through;
  }

  .rate {
    display: inline-flex;
    gap: 2px;
  }

  .rate button {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 999px;
    color: var(--pp-ink-muted);
    transition:
      background var(--pp-transition),
      color var(--pp-transition),
      transform var(--pp-motion-press) var(--pp-ease);
  }

  .rate button:hover {
    background: var(--pp-line);
    color: var(--pp-ink);
  }

  .rate button:active {
    transform: scale(0.92);
  }

  .rate button[aria-pressed='true'] {
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .rate svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.7;
    stroke-linejoin: round;
  }

  .rate .is-down {
    transform: rotate(180deg);
  }

  .learned {
    font-size: 0.78rem;
    animation: word-in 260ms var(--pp-ease-out) both;
  }

  .card,
  .correct {
    display: grid;
    gap: 10px;
    margin-top: 10px;
    padding: 12px 14px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    color: var(--pp-ink);
    animation: rise 320ms var(--pp-ease-out) 120ms both;
    transition: border-color var(--pp-transition);
  }

  .correct {
    border-color: var(--pp-line-strong);
    animation-delay: 0ms;
  }

  .correct label {
    display: grid;
    gap: 6px;
    font-size: 0.85rem;
  }

  .correct input {
    width: 100%;
    padding: 8px 10px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-bg);
    color: inherit;
    font: inherit;
  }

  .card[data-state='done'],
  .card[data-state='failed'] {
    border-color: var(--pp-line);
  }

  .card[data-state='failed'] .muted {
    color: var(--pp-danger);
  }

  .card__summary {
    font-weight: 600;
  }

  .card__buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .thinking,
  .listening {
    display: flex;
    align-items: center;
    gap: 12px;
    color: var(--pp-ink-muted);
    animation: rise 320ms var(--pp-ease-out) both;
  }

  .layers {
    display: grid;
    gap: 3px;
    width: 26px;
  }

  .layers i {
    height: 3px;
    border-radius: 2px;
    background: var(--pp-accent);
    transform-origin: left;
    animation: layer 1.8s var(--pp-ease-out) infinite both;
  }

  .layers i:nth-child(4) {
    animation-delay: 0ms;
  }

  .layers i:nth-child(3) {
    animation-delay: 180ms;
    transform-origin: right;
  }

  .layers i:nth-child(2) {
    animation-delay: 360ms;
  }

  .layers i:nth-child(1) {
    animation-delay: 540ms;
    transform-origin: right;
  }

  @keyframes layer {
    0% {
      transform: scaleX(0);
    }
    35%,
    70% {
      transform: scaleX(1);
      opacity: 1;
    }
    100% {
      transform: scaleX(1);
      opacity: 0;
    }
  }

  .chat__input {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-bg);
    transition: border-color var(--pp-transition);
  }

  .chat__input:focus-within {
    border-color: var(--pp-accent);
  }

  .chat__input.is-listening {
    border-color: var(--pp-danger);
  }

  textarea {
    flex: 1;
    min-width: 0;
    padding: 6px 8px;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    resize: none;
  }

  textarea:focus {
    outline: none;
  }

  .listening {
    flex: 1;
    min-height: 48px;
    padding-inline: 8px;
  }

  .wave {
    display: flex;
    align-items: center;
    gap: 3px;
    height: 26px;
  }

  .wave i {
    width: 3px;
    height: 100%;
    border-radius: 2px;
    background: var(--pp-danger);
    animation: wave 900ms ease-in-out infinite alternate;
    animation-delay: calc(var(--i) * -170ms);
  }

  .wave.is-still i {
    background: var(--pp-ink-muted);
    animation-duration: 2.4s;
  }

  @keyframes wave {
    from {
      transform: scaleY(0.2);
    }
    to {
      transform: scaleY(1);
    }
  }

  .mic {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    color: inherit;
    touch-action: none;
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

  .mic.is-on::after {
    content: '';
    position: absolute;
    inset: -1px;
    border: 1px solid var(--pp-danger);
    border-radius: inherit;
    animation: ring 1.4s var(--pp-ease-out) infinite;
  }

  @keyframes ring {
    to {
      opacity: 0;
      transform: scale(1.6);
    }
  }

  .mic:disabled {
    opacity: 0.5;
  }

  .muted {
    margin: 0;
    color: var(--pp-ink-muted);
  }

  .error {
    margin: 0;
    color: var(--pp-danger);
  }

  .note {
    color: var(--pp-ink-muted);
  }

  @media (max-width: 700px) {
    .msg {
      max-width: 92%;
    }

    .msg.is-wide {
      max-width: 100%;
    }
  }
</style>
