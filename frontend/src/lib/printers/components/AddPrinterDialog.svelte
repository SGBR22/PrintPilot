<script lang="ts">
  import { untrack } from 'svelte';

  import {
    checkPrinter,
    discoverPrinters,
    getPrinterCertificate,
    loginPrinterCloud,
    savePrinter,
  } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type {
    CloudResult,
    DiscoveredPrinter,
    Printer,
    PrinterInput,
    PrinterProtocol,
    PrinterSnapshot,
  } from '$lib/api/printers';
  import { t, type TranslationKey } from '$lib/i18n';

  import { bambuModelName } from '../format';

  let {
    editing,
    reauth = false,
    onclose,
    onsaved,
  }: {
    editing?: PrinterSnapshot;
    /** Повторный вход в облако: поля аккаунта показываются заново. */
    reauth?: boolean;
    onclose: () => void;
    onsaved: (printer: Printer) => void;
  } = $props();

  type Mode = 'bambu' | 'cloud' | 'klipper';

  // Поля формы инициализируются один раз при открытии: дальше это локальное
  // состояние, и последующие обновления снапшота не должны перезаписывать ввод.
  const initial = untrack(() => {
    const connection = editing?.printer.connection;
    const mode: Mode =
      connection?.type === 'cloud'
        ? 'cloud'
        : connection?.protocol === 'klipper'
          ? 'klipper'
          : 'bambu';
    return {
      mode,
      name: editing?.printer.name ?? '',
      serial: editing?.printer.serial ?? '',
      model: editing?.printer.model ?? '',
      address: connection?.type === 'local' ? connection.address : '',
      port: connection?.type === 'local' && connection.port ? connection.port : 7125,
      accountId: connection?.type === 'cloud' && !reauth ? connection.account_id : '',
    };
  });

  let mode = $state<Mode>(initial.mode);
  let name = $state(initial.name);
  let serial = $state(initial.serial);
  let model = $state(initial.model);
  let address = $state(initial.address);
  let originalAddress = $state(initial.address);
  let port = $state<number | null>(initial.port);
  let apiKey = $state('');
  let accessCode = $state('');
  let cameraCode = $state('');
  let pin = $state('');
  let trusted = $state(false);
  let account = $state('');
  let password = $state('');
  let code = $state('');
  let china = $state(false);
  let cloud = $state<CloudResult>();
  let accountId = $state(initial.accountId);
  let busy = $state(false);
  let phase = $state<'' | 'checking' | 'saving' | 'signing_in' | 'discovering'>('');
  let error = $state('');
  let found = $state<DiscoveredPrinter[] | null>(null);

  async function discover() {
    found = null;
    await operation('discovering', async () => {
      found = await discoverPrinters();
    });
  }

  function pick(device: DiscoveredPrinter) {
    address = device.address;
    serial = device.serial;
    if (device.model) model = bambuModelName(device.model);
    if (!name.trim() && device.name) name = device.name;
    pin = '';
    trusted = false;
    found = null;
  }

  const PROTOCOLS: { mode: Mode; labelKey: TranslationKey; hintKey: TranslationKey }[] = [
    { mode: 'bambu', labelKey: 'printers.connection_bambu_lan', hintKey: 'printers.protocol_hint_bambu' },
    { mode: 'cloud', labelKey: 'printers.connection_bambu_cloud', hintKey: 'printers.protocol_hint_cloud' },
    { mode: 'klipper', labelKey: 'printers.connection_klipper', hintKey: 'printers.protocol_hint_klipper' },
  ];

  const protocol: PrinterProtocol = $derived(mode === 'klipper' ? 'klipper' : 'bambu');
  const isBambuLan = $derived(mode === 'bambu');
  const addressChanged = $derived(address !== originalAddress);
  const needsPin = $derived(
    isBambuLan && !editing ? true : isBambuLan && (addressChanged || Boolean(accessCode)),
  );

  async function operation(step: Exclude<typeof phase, ''>, action: () => Promise<void>) {
    busy = true;
    phase = step;
    error = '';
    try {
      await action();
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
      phase = '';
    }
  }

  function input(): PrinterInput {
    const common = { name, serial, model: model || null };
    if (mode === 'cloud') {
      return { ...common, connection: { type: 'cloud', account_id: accountId } };
    }
    return {
      ...common,
      connection: {
        type: 'local',
        address,
        protocol,
        port: mode === 'klipper' ? (port ?? 7125) : null,
      },
      access_code: isBambuLan && accessCode ? accessCode : undefined,
      tls_pin: isBambuLan && trusted ? pin : undefined,
      api_key: mode === 'klipper' && apiKey ? apiKey : undefined,
      camera_access_code: mode !== 'klipper' && cameraCode ? cameraCode : undefined,
    };
  }

  async function signIn(byCode = false) {
    try {
      cloud = await loginPrinterCloud(
        cloud?.status === 'verify'
          ? { step: 'verify', challenge: cloud.challenge, code }
          : { step: 'login', account, password: byCode ? '' : password, china },
      );
      if (cloud.status === 'ready' && editing) {
        const device = cloud.devices.find(
          (item) => item.serial.toUpperCase() === serial.toUpperCase(),
        );
        if (device) accountId = cloud.account_id;
        else {
          cloud = undefined;
          error = t('printers.wrong_account');
        }
      }
    } finally {
      password = '';
      code = '';
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (needsPin && !trusted) {
      if (!pin) {
        await operation('checking', async () => {
          const certificate = await getPrinterCertificate(address);
          pin = certificate.fingerprint;
          // Серийный номер Bambu записан в CN сертификата: подставляем, если поле пустое.
          if (!serial.trim() && certificate.serial) serial = certificate.serial;
        });
        return;
      }
      return;
    }
    const data = input();
    let verified = false;
    await operation('checking', async () => {
      await checkPrinter(data);
      verified = true;
    });
    if (!verified) return;
    await operation('saving', async () => {
      const saved = await savePrinter(data, editing?.printer.id);
      accessCode = '';
      apiKey = '';
      onsaved(saved);
    });
  }
</script>

<div class="overlay" role="presentation" onclick={(event) => { if (event.target === event.currentTarget && !busy) onclose(); }}>
  <form class="wizard" onsubmit={submit} aria-label={t('printers.wizard_title')}>
    <header class="wizard__head">
      <div>
        <span class="pp-label">{editing ? t('printers.edit') : t('printers.add')}</span>
        <h2>{editing ? editing.printer.name : t('printers.wizard_title')}</h2>
      </div>
      <button type="button" class="wizard__close" aria-label={t('printers.cancel')} onclick={onclose} disabled={busy}>×</button>
    </header>

    <p class="wizard__hint">{t('printers.method_hint')}</p>

    {#if !editing}
      <div class="protocols" role="radiogroup" aria-label={t('printers.method')}>
        {#each PROTOCOLS as option (option.mode)}
          <button
            type="button"
            role="radio"
            aria-checked={mode === option.mode}
            class="protocol"
            class:is-active={mode === option.mode}
            onclick={() => { mode = option.mode; pin = ''; trusted = false; error = ''; }}
          >
            <span class="protocol__label">{t(option.labelKey)}</span>
            <span class="protocol__hint">{t(option.hintKey)}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if mode === 'cloud' && !accountId}
      {#if cloud?.status === 'verify'}
        <label>{t(cloud.method === 'totp' ? 'printers.totp' : cloud.method === 'sms' ? 'printers.sms_code' : 'printers.email_code')}
          <input bind:value={code} autocomplete="one-time-code" inputmode="numeric" maxlength="6" />
        </label>
        <div class="row">
          <button type="button" class="primary" disabled={busy || code.length !== 6} onclick={() => operation('signing_in', () => signIn())}>{t('printers.verify')}</button>
          <button type="button" class="ghost" disabled={busy} onclick={() => { cloud = undefined; error = ''; }}>{t('printers.reset_login')}</button>
        </div>
      {:else if cloud?.status === 'ready'}
        {#if cloud.devices.length === 0}<p class="muted">{t('printers.no_devices')}</p>{/if}
        <ul class="devices">
          {#each cloud.devices as device (device.serial)}
            <li>
              <button type="button" class="ghost" onclick={() => {
                if (cloud?.status !== 'ready') return;
                accountId = cloud.account_id;
                name = device.name;
                serial = device.serial;
                model = device.model ?? '';
              }}>{device.name} · {device.serial}</button>
            </li>
          {/each}
        </ul>
      {:else}
        <label>{t('printers.account')}<input bind:value={account} autocomplete="username" /></label>
        <label>{t('printers.password')}<input type="password" bind:value={password} autocomplete="current-password" /></label>
        <label class="checkbox"><input type="checkbox" bind:checked={china} />{t('printers.china')}</label>
        <div class="row">
          <button type="button" class="primary" disabled={busy || !account || !password} onclick={() => operation('signing_in', () => signIn())}>{t('printers.login')}</button>
          <button type="button" class="ghost" disabled={busy || !account} onclick={() => operation('signing_in', () => signIn(true))}>{t('printers.email_login')}</button>
        </div>
      {/if}
    {:else}
      {#if isBambuLan && !editing}
        <div class="discover">
          <button type="button" class="ghost" disabled={busy} onclick={discover}>{t('printers.discover')}</button>
          <span class="muted">{t('printers.discover_hint')}</span>
        </div>
        {#if found}
          {#if found.length === 0}
            <p class="muted">{t('printers.discover_empty')}</p>
          {:else}
            <ul class="devices">
              {#each found as device (device.serial)}
                <li>
                  <button type="button" class="ghost" onclick={() => pick(device)}>
                    {device.name ?? 'Bambu Lab'}{device.model ? ` (${bambuModelName(device.model)})` : ''} · {device.address}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      {/if}
      <div class="fields">
        <label>{t('printers.name')}<input bind:value={name} maxlength="128" required /></label>
        {#if mode !== 'cloud'}
          <label>{t('printers.address')}<input bind:value={address} required placeholder="192.168.1.20" oninput={() => { pin = ''; trusted = false; }} /></label>
          {#if mode === 'klipper'}
            <label>{t('printers.port')}<input type="number" min="1" max="65535" bind:value={port} /></label>
            <label>{t('printers.api_key')}<input type="password" autocomplete="off" bind:value={apiKey} /></label>
          {/if}
          <label>{t('printers.serial')}<input
              bind:value={serial}
              maxlength="64"
              required={isBambuLan}
              pattern="[A-Za-z0-9]+"
              placeholder={mode === 'klipper' ? t('printers.serial_hint') : t('printers.serial_auto')}
            /></label>
        {:else}
          <label>{t('printers.serial')}<input bind:value={serial} maxlength="64" readonly /></label>
        {/if}
        <label>{t('printers.model')}<input bind:value={model} maxlength="80" /></label>
        {#if isBambuLan}
          <label>{t('printers.access_code')}<input type="password" autocomplete="off" bind:value={accessCode} required={!editing} /></label>
          {#if pin}
            <p class="pin"><span class="pp-label">SHA-256</span><code>{pin}</code></p>
            <label class="checkbox"><input type="checkbox" bind:checked={trusted} />{t('printers.trust')}</label>
          {/if}
        {/if}
        {#if mode !== 'klipper'}
          <label>
            {t('printers.camera_access_code')}
            <input type="password" autocomplete="off" bind:value={cameraCode} />
          </label>
        {/if}
      </div>
    {/if}

    {#if phase}<p class="status" role="status">{t(`printers.${phase}`)}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <footer class="wizard__foot">
      <button type="button" class="ghost" disabled={busy} onclick={onclose}>{t('printers.cancel')}</button>
      {#if mode !== 'cloud' || accountId}
        <button type="submit" class="primary" disabled={busy || (needsPin && Boolean(pin) && !trusted)}>
          {t(needsPin && !pin ? 'printers.inspect' : 'printers.save')}
        </button>
      {/if}
    </footer>
  </form>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    padding: var(--pp-space-4);
    background: color-mix(in srgb, var(--pp-bg) 70%, transparent);
    backdrop-filter: blur(2px);
    overflow: auto;
  }

  .wizard {
    width: min(720px, 100%);
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    padding: var(--pp-space-5);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-lg);
  }

  .discover {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .wizard__head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--pp-space-3);
  }

  .wizard__head h2 {
    font-size: 22px;
    font-weight: 500;
  }

  .wizard__close {
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    font-family: var(--pp-font-data);
    font-size: 16px;
  }

  .wizard__close:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .wizard__hint {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .protocols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 190px), 1fr));
    gap: var(--pp-space-2);
  }

  .protocol {
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: start;
    padding: var(--pp-space-3);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    transition: border-color var(--pp-transition), background var(--pp-transition);
  }

  .protocol:hover:not(:disabled) {
    border-color: var(--pp-line-strong);
  }

  .protocol.is-active {
    border-color: var(--pp-accent);
    background: var(--pp-accent-soft);
  }

  .protocol__label {
    font-family: var(--pp-label-font);
    font-size: 12px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .protocol__hint {
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
    gap: var(--pp-space-3);
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  label.checkbox {
    flex-direction: row;
    align-items: center;
    gap: var(--pp-space-2);
    font-size: 12px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--pp-ink);
  }

  input {
    font-family: var(--pp-font-ui);
    font-size: 14px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--pp-ink);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    padding: 7px 10px;
  }

  input:focus {
    border-color: var(--pp-accent);
    outline: none;
  }

  .pin {
    display: flex;
    flex-direction: column;
    gap: 2px;
    grid-column: 1 / -1;
  }

  .pin code {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .row,
  .wizard__foot {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .wizard__foot {
    justify-content: flex-end;
    padding-block-start: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
  }

  .primary,
  .ghost {
    padding: 8px 16px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    transition: background var(--pp-transition), border-color var(--pp-transition), color var(--pp-transition);
  }

  .primary {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .primary:hover:not(:disabled) {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
  }

  .ghost:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  :disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .devices {
    display: grid;
    gap: 2px;
  }

  .devices button {
    width: 100%;
    text-align: start;
  }

  .muted,
  .status {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-danger);
    font-size: var(--pp-text-small);
  }
</style>
