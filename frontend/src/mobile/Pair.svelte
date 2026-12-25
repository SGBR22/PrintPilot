<script lang="ts">
  /** Первый запуск: подключение к компьютеру по QR-коду или вручную. */
  import { errorMessage, isApiError } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { call, haptic, type Host, openReleases, scanCode, stopScan } from './native';

  let { onpaired }: { onpaired: (host: Host) => void } = $props();

  const model = /Android [\d.]+; ([^;)]+?)(?: Build|\)|;)/.exec(navigator.userAgent)?.[1] ?? '';

  let name = $state(model.length > 1 ? model : t('m.pair.phone'));
  let step = $state<'start' | 'scan' | 'manual' | 'check' | 'wait'>('start');
  let error = $state('');
  let busy = $state(false);
  let address = $state('');
  let port = $state('47150');
  let code = $state('');
  let fingerprint = $state('');

  // Камера показывает картинку под страницей: на время она прозрачна.
  $effect(() => {
    document.documentElement.toggleAttribute('data-scan', step === 'scan');
    return () => document.documentElement.removeAttribute('data-scan');
  });

  async function scan(): Promise<void> {
    error = '';
    step = 'scan';
    try {
      const link = await scanCode();
      if (step !== 'scan') return;
      step = 'start';
      if (link) await pair(link);
    } catch {
      step = 'start';
      error = t('m.pair.no_camera');
    }
  }

  function cancelScan(): void {
    step = 'start';
    stopScan();
  }

  /** Системная «Назад»: true — шаг назад сделан здесь. */
  export function back(): boolean {
    if (step === 'start') return false;
    if (step === 'scan') stopScan();
    // Ожидание не прерывается: ответ с компьютера уже в пути.
    if (step !== 'wait') step = step === 'check' ? 'manual' : 'start';
    error = '';
    return true;
  }

  async function pair(link: string): Promise<void> {
    const from = step;
    error = '';
    step = 'wait';
    haptic('tick');
    try {
      const host = await call<Host>('pair', { invite: link, deviceName: name.trim().slice(0, 40) || t('m.pair.phone') });
      haptic('confirm');
      onpaired(host);
    } catch (cause) {
      haptic('reject');
      step = from === 'check' ? 'manual' : 'start';
      error = isApiError(cause) && cause.code === 'network' ? t('m.pair.unreachable') : errorMessage(cause);
    }
  }

  async function peek(): Promise<void> {
    busy = true;
    error = '';
    try {
      fingerprint = await call<string>('peek', { address: address.trim(), port: Number(port) });
      step = 'check';
    } catch {
      error = t('m.pair.unreachable');
    } finally {
      busy = false;
    }
  }

  const link = $derived(`printpilot://pair?v=1&a=${address.trim()}&p=${Number(port)}&f=${fingerprint}&c=${code.trim().toUpperCase()}`);
</script>

{#if step === 'scan'}
  <div class="scan">
    <p>{t('m.pair.aim')}</p>
    <div class="frame" aria-hidden="true"><i></i></div>
    <!-- Камера занята или её нет: плагин об этом молчит, поэтому выход всегда на виду. -->
    <div class="ways">
      <button type="button" class="m-button" onclick={() => (cancelScan(), (step = 'manual'))}>{t('m.pair.manual')}</button>
      <button type="button" class="m-button" onclick={cancelScan}>{t('printers.cancel')}</button>
    </div>
  </div>
{:else}
  <main class="pair">
    <header class="rise">
      <svg viewBox="0 0 120 120" aria-hidden="true">
        <circle cx="60" cy="60" r="46" /><circle cx="60" cy="60" r="30" /><circle cx="60" cy="60" r="11" />
        <path d="M60 14v16M60 90v16M14 60h16M90 60h16" />
      </svg>
      <h1>PrintPilot</h1>
      <p>{t('m.pair.lead')}</p>
    </header>

    {#if step === 'wait'}
      <section class="m-card wait rise" role="status">
        <span class="spinner" aria-hidden="true"></span>
        <strong>{t('m.pair.confirm')}</strong>
        <p>{t('m.pair.confirm_hint', { name })}</p>
      </section>
    {:else if step === 'start'}
      <section class="rise" style:--i="1">
        <ol>
          <li><b>1</b><span>{t('m.pair.step1')}</span></li>
          <li><b>2</b><span>{t('m.pair.step2')}</span></li>
          <li><b>3</b><span>{t('m.pair.step3')}</span></li>
        </ol>
      </section>
      <label class="field rise" style:--i="2">{t('m.pair.name')}<input bind:value={name} maxlength="40" autocomplete="off" /></label>
    {:else if step === 'manual'}
      <form
        class="m-card fields rise"
        onsubmit={(event) => {
          event.preventDefault();
          void peek();
        }}
      >
        <p>{t('m.pair.manual_hint')}</p>
        <label class="field">{t('phone.address')}<input bind:value={address} inputmode="decimal" placeholder="192.168.1.10" required autocomplete="off" /></label>
        <label class="field">{t('phone.port')}<input bind:value={port} inputmode="numeric" pattern="[0-9]+" required autocomplete="off" /></label>
        <label class="field">{t('phone.code')}<input bind:value={code} autocapitalize="characters" pattern="[A-Za-z0-9]+" required autocomplete="off" /></label>
        <button type="submit" class="m-button is-main" disabled={busy}>{t('m.pair.next')}</button>
      </form>
    {:else}
      <section class="m-card fields rise">
        <strong>{t('m.pair.check')}</strong>
        <code>{fingerprint.match(/.{1,4}/g)?.join(' ')}</code>
        <p>{t('m.pair.check_hint')}</p>
        <button type="button" class="m-button is-main" onclick={() => void pair(link)}>{t('m.pair.same')}</button>
        <button type="button" class="m-button" onclick={() => ((step = 'start'), (error = t('m.pair.different_done')))}>{t('m.pair.different')}</button>
      </section>
    {/if}

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <footer>
      {#if step === 'start'}
        <button type="button" class="m-button is-main" onclick={() => void scan()}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4M8 8h3v3H8zM13 13h3v3h-3zM13 8h3M8 13v3" /></svg>
          {t('m.pair.scan')}
        </button>
        <button type="button" class="m-link" onclick={() => ((step = 'manual'), (error = ''))}>{t('m.pair.manual')}</button>
      {:else if step === 'manual'}
        <button type="button" class="m-link" onclick={() => ((step = 'start'), (error = ''))}>{t('m.back')}</button>
      {/if}
      <button type="button" class="m-link" onclick={openReleases}>{t('m.pair.no_app')}</button>
    </footer>
  </main>
{/if}

<style>
  .pair {
    display: flex;
    flex-direction: column;
    gap: 24px;
    height: 100%;
    max-width: 480px;
    margin: 0 auto;
    padding: calc(var(--safe-top) + 32px) 24px calc(max(var(--safe-bottom), var(--keyboard)) + 16px);
    overflow-y: auto;
  }

  header {
    display: grid;
    justify-items: start;
    gap: 10px;
  }

  header svg {
    width: 88px;
    margin-left: -8px;
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 3;
    animation: spin 40s linear infinite;
  }

  h1 {
    font: var(--pp-title-weight) 42px / 1.05 var(--pp-font-display);
    letter-spacing: var(--pp-title-tracking);
  }

  p {
    color: var(--pp-ink-soft);
  }

  ol {
    display: grid;
    gap: 16px;
  }

  li {
    display: grid;
    grid-template-columns: 32px 1fr;
    align-items: center;
    gap: 14px;
  }

  li b {
    display: grid;
    place-items: center;
    height: 32px;
    border: 1px solid var(--pp-accent);
    border-radius: 50%;
    color: var(--pp-accent);
    font-weight: 500;
  }

  .field {
    display: grid;
    gap: 6px;
    color: var(--pp-ink-soft);
    font-size: 14px;
  }

  .field input {
    min-height: 48px;
    padding: 0 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface);
    color: var(--pp-ink);
    font: inherit;
    font-size: 16px;
  }

  .fields,
  .wait {
    display: grid;
    gap: 14px;
  }

  .wait {
    justify-items: center;
    padding-block: 32px;
    text-align: center;
  }

  code {
    font: 14px/1.7 var(--pp-font-mono);
    word-spacing: 4px;
  }

  .error {
    color: var(--pp-danger);
  }

  footer {
    display: grid;
    gap: 4px;
    margin-top: auto;
  }

  footer svg {
    width: 22px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
  }

  .spinner {
    width: 44px;
    height: 44px;
    border: 3px solid var(--pp-line-strong);
    border-top-color: var(--pp-accent);
    border-radius: 50%;
    animation: spin 0.9s linear infinite;
  }

  .rise {
    animation: m-rise 480ms calc(var(--i, 0) * 70ms) var(--pp-ease-out) both;
  }

  .scan {
    display: grid;
    align-content: space-between;
    justify-items: center;
    height: 100%;
    padding: calc(var(--safe-top) + 40px) 24px calc(var(--safe-bottom) + 32px);
  }

  .scan p {
    padding: 10px 18px;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.65);
    color: #fff;
  }

  .scan .m-button {
    background: rgb(0 0 0 / 0.65);
    color: #fff;
  }

  .frame {
    position: relative;
    width: min(68vw, 300px);
    aspect-ratio: 1;
    border: 3px solid #fff;
    border-radius: 28px;
    box-shadow: 0 0 0 100vmax rgb(0 0 0 / 0.45);
  }

  .frame i {
    position: absolute;
    inset: 10% 8% auto;
    height: 2px;
    background: var(--pp-accent);
    animation: sweep 2.2s ease-in-out infinite alternate;
  }

  .ways {
    z-index: 1;
    display: grid;
    gap: 10px;
    width: min(100%, 320px);
  }

  .scan p,
  .scan button {
    z-index: 1;
  }

  @keyframes sweep {
    to {
      transform: translateY(min(52vw, 232px));
    }
  }

  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
</style>
