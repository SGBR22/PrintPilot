<script lang="ts">
  /** Доступ с телефона: включение, QR-код для подключения и список устройств. */
  import type { LocaleCode } from '$lib/api/types';
  import type { MobileInvite } from '$lib/api/client';
  import { configureMobile, inviteMobile, revokeMobile } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import { formatDateTime } from '$lib/format';
  import { t } from '$lib/i18n';
  import { loadMobile, mobileState } from '$lib/stores/mobile.svelte';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  const DEFAULT_PORT = 47150;
  /** Поле вокруг QR-кода, модулей: без него камера код не находит. */
  const QUIET = 4;

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const view = $derived(mobileState.view);
  const running = $derived(view?.status === 'running');

  let port = $state<number | null>(null);
  let invite = $state<MobileInvite | null>(null);
  let left = $state(0);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let revoking = $state<{ id: string; name: string } | null>(null);

  const shownPort = $derived(port ?? view?.port ?? DEFAULT_PORT);
  const box = $derived(invite ? invite.qr_size + QUIET * 2 : 0);

  $effect(() => {
    void loadMobile();
  });

  $effect(() => {
    if (!invite) return;
    const until = Date.now() + invite.expires_in * 1000;
    left = invite.expires_in;
    const timer = setInterval(() => {
      left = Math.max(0, Math.ceil((until - Date.now()) / 1000));
      if (left === 0) invite = null;
    }, 500);
    return () => clearInterval(timer);
  });

  // Телефон прислал запрос: код уже сработал.
  $effect(() => {
    if (view?.pending.length || !running) invite = null;
  });

  async function run(work: () => Promise<unknown>): Promise<void> {
    busy = true;
    error = null;
    try {
      await work();
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
      await loadMobile();
    }
  }

  const configure = (enabled: boolean) =>
    run(async () => {
      const value = Math.round(Number(shownPort));
      if (value < 1024 || value > 65_535) {
        error = t('phone.port.range');
        return;
      }
      await configureMobile(enabled, value);
      port = null;
    });
</script>

<section class="panel pp-enter">
  <header>
    <h2>{t('phone.title')} <span class="pp-chip">{t('phone.beta')}</span></h2>
    <label class="switch">
      <span>{t('phone.enable')}</span>
      <input type="checkbox" role="switch" checked={view?.enabled ?? false} disabled={busy || !view} onchange={() => void configure(!view?.enabled)} />
    </label>
  </header>
  <p class="muted">{t('phone.about')}</p>

  {#if error ?? mobileState.error}<p class="bad" role="alert">{error ?? mobileState.error}</p>{/if}

  {#if view?.enabled}
    <p class="state" role="status">
      <i class:on={running} class:off={view.status === 'port_busy' || view.status === 'failed'}></i>{t(`phone.status.${view.status}`)}
    </p>

    {#if running}
      <div class="pair">
        <div class="code">
          {#if invite}
            <!-- Всегда тёмное на белом: иначе часть камер код не читает. -->
            <svg viewBox="{-QUIET} {-QUIET} {box} {box}" role="img" aria-label={t('phone.qr')} shape-rendering="crispEdges">
              <rect x={-QUIET} y={-QUIET} width={box} height={box} fill="#fff" />
              <path d={invite.qr_path} fill="#111" />
            </svg>
            <span class="muted">{t('phone.expires', { seconds: left })}</span>
          {:else}
            <Button variant="solid" disabled={busy} onclick={() => void run(async () => (invite = await inviteMobile()))}>
              {t('phone.connect')}
            </Button>
          {/if}
        </div>
        <ol>
          <li>{t('phone.step.install')} <b>github.com/SGBR22/PrintPilot/releases</b></li>
          <li>{t('phone.step.wifi')}</li>
          <li>{t('phone.step.scan')}</li>
          <li>{t('phone.step.confirm')}</li>
        </ol>
      </div>

      <details>
        <summary>{t('phone.manual')}</summary>
        <dl>
          <div><dt>{t('phone.address')}</dt><dd>{view.addresses.join(', ') || '—'}</dd></div>
          <div><dt>{t('phone.port')}</dt><dd>{view.port}</dd></div>
          {#if invite}<div><dt>{t('phone.code')}</dt><dd>{invite.code}</dd></div>{/if}
          <div><dt>{t('phone.fingerprint')}</dt><dd class="print">{view.fingerprint?.match(/.{1,4}/g)?.join(' ') ?? '—'}</dd></div>
        </dl>
        <p class="muted">{t('phone.manual.hint')}</p>
      </details>
    {/if}
    <p class="muted">{t('phone.firewall')}</p>
  {/if}

  <label class="port">
    {t('phone.close')}
    <select
      value={settingsState.values.close_action}
      onchange={(event) => void updateSetting('close_action', event.currentTarget.value as 'ask' | 'tray' | 'quit')}
    >
      <option value="ask">{t('phone.close.ask')}</option>
      <option value="tray">{t('phone.close.tray')}</option>
      <option value="quit">{t('phone.close.quit')}</option>
    </select>
  </label>

  <form
    class="port"
    onsubmit={(event) => {
      event.preventDefault();
      void configure(view?.enabled ?? false);
    }}
  >
    <label>{t('phone.port')} <input type="number" min="1024" max="65535" value={shownPort} oninput={(event) => (port = event.currentTarget.valueAsNumber)} /></label>
    {#if port !== null && port !== view?.port}<Button type="submit" disabled={busy}>{t('phone.port.save')}</Button>{/if}
  </form>
</section>

<section class="panel pp-enter">
  <h2>{t('phone.devices')}</h2>
  {#each view?.devices ?? [] as item (item.id)}
    <div class="device">
      <span>
        <b>{item.name}</b>
        <small class="muted">
          {item.last_seen_at ? t('phone.seen', { date: formatDateTime(item.last_seen_at, locale) }) : t('phone.added', { date: formatDateTime(item.created_at, locale) })}
        </small>
      </span>
      <Button disabled={busy} onclick={() => (revoking = item)}>{t('phone.revoke')}</Button>
    </div>
  {:else}
    <p class="muted">{t('phone.devices.empty')}</p>
  {/each}
</section>

{#if revoking}
  {@const target = revoking}
  <ConfirmDialog
    title={t('phone.revoke.title', { name: target.name })}
    message={t('phone.revoke.hint')}
    confirmLabel={t('phone.revoke')}
    onconfirm={() => {
      revoking = null;
      void run(() => revokeMobile(target.id));
    }}
    oncancel={() => (revoking = null)}
  />
{/if}

<style>
  .panel {
    display: grid;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    background: var(--pp-card, var(--pp-surface));
    box-shadow: var(--pp-shadow);
    font-size: 14px;
  }

  header,
  .switch,
  .device,
  .state,
  .port,
  .port label {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
  }

  header,
  .device {
    justify-content: space-between;
  }

  h2 {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 18px;
  }

  p {
    max-width: 72ch;
  }

  .muted {
    color: var(--pp-ink-muted);
  }

  .bad {
    color: var(--pp-danger);
  }

  .state i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .state .on {
    background: var(--pp-success);
  }

  .state .off {
    background: var(--pp-danger);
  }

  .pair {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    align-items: center;
    gap: var(--pp-space-6);
  }

  .code {
    display: grid;
    place-items: center;
    align-content: center;
    gap: 10px;
    min-height: 240px;
    padding: 12px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
  }

  .code svg {
    width: 100%;
    border-radius: 8px;
  }

  ol {
    display: grid;
    gap: 10px;
    padding-left: 20px;
    list-style: decimal;
  }

  details {
    border-top: 1px solid var(--pp-line);
    padding-top: 12px;
  }

  summary {
    cursor: pointer;
  }

  dl {
    display: grid;
    gap: 6px;
    margin: 12px 0;
  }

  dl div {
    display: grid;
    grid-template-columns: 140px minmax(0, 1fr);
    gap: 12px;
  }

  dt {
    color: var(--pp-ink-muted);
  }

  dd {
    margin: 0;
    font-family: var(--pp-font-mono);
    user-select: text;
  }

  .port input {
    width: 100px;
  }

  .port input,
  .port select {
    padding: 7px 10px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    font: inherit;
  }

  .device {
    padding: 10px 0;
    border-top: 1px solid var(--pp-line);
  }

  .device span {
    display: grid;
  }

  @media (max-width: 760px) {
    .pair {
      grid-template-columns: 1fr;
    }
  }
</style>
