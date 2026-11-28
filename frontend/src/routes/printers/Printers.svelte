<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '$lib/api/errors';
  import { getLocale, t, type TranslationKey } from '$lib/i18n';
  import { checkPrinter, deletePrinter, getPrinterCertificate, loginPrinterCloud, savePrinter, watchPrinters } from '$lib/api/client';
  import type { CloudResult, PrinterInput, PrinterSnapshot } from '$lib/api/printers';

  let printers = $state<PrinterSnapshot[]>([]);
  let selectedId = $state('');
  let selected = $derived(printers.find(({ printer }) => printer.id === selectedId));
  let online = $state(false);
  let form = $state(false);
  let editing = $state('');
  let mode = $state<'local' | 'cloud'>('local');
  let name = $state('');
  let serial = $state('');
  let model = $state('');
  let address = $state('');
  let originalAddress = $state('');
  let accessCode = $state('');
  let pin = $state('');
  let trustedPin = $state(false);
  let account = $state('');
  let accountId = $state('');
  let password = $state('');
  let code = $state('');
  let china = $state(false);
  let cloud = $state<CloudResult>();
  let busy = $state(false);
  let error = $state('');
  let phase = $state<'' | 'checking' | 'saving' | 'signing_in'>('');
  let removing = $state(false);

  onMount(() => {
    const controller = new AbortController();
    void watchPrinters(controller.signal, (result) => {
      online = result !== null;
      if (result) printers = result;
    });
    return () => controller.abort();
  });

  function open(snapshot?: PrinterSnapshot, reauth = false) {
    const printer = snapshot?.printer;
    const connection = printer?.connection;
    editing = printer?.id ?? '';
    mode = reauth ? 'cloud' : connection?.type ?? 'local';
    name = printer?.name ?? '';
    serial = printer?.serial ?? '';
    model = printer?.model ?? '';
    address = connection?.type === 'local' ? connection.address : '';
    originalAddress = address;
    accountId = !reauth && connection?.type === 'cloud' ? connection.account_id : '';
    china = connection?.type === 'cloud' && connection.account_id.startsWith('china:');
    accessCode = password = code = pin = '';
    trustedPin = false;
    error = phase = '';
    cloud = undefined;
    form = true;
  }

  async function operation(step: Exclude<typeof phase, ''>, action: () => Promise<void>) {
    busy = true;
    phase = step;
    error = '';
    try { await action(); }
    catch (cause) { error = errorMessage(cause); }
    finally { busy = false; phase = ''; }
  }

  function input(): PrinterInput {
    return {
      name, serial, model: model || null,
      connection: mode === 'local' ? { type: 'local', address } : { type: 'cloud', account_id: accountId },
      access_code: mode === 'local' && accessCode ? accessCode : undefined,
      tls_pin: mode === 'local' && trustedPin ? pin : undefined,
    };
  }

  async function signIn(byCode = false) {
    try {
      cloud = await loginPrinterCloud(cloud?.status === 'verify'
        ? { step: 'verify', challenge: cloud.challenge, code }
        : { step: 'login', account, password: byCode ? '' : password, china });
      if (cloud.status === 'ready' && editing) {
        const device = cloud.devices.find((item) => item.serial.toUpperCase() === serial.toUpperCase());
        if (device) accountId = cloud.account_id;
        else { cloud = undefined; error = t('printers.wrong_account'); }
      }
    } finally {
      password = code = '';
    }
  }

  async function submit() {
    // Новый принтер, смена адреса или новый код доступа требуют заново
    // получить отпечаток сертификата и подтвердить доверие к нему.
    const addressChanged = mode === 'local' && address !== originalAddress;
    if (mode === 'local' && !trustedPin && (!editing || addressChanged || accessCode)) {
      if (!pin) {
        await operation('checking', async () => { pin = await getPrinterCertificate(address); });
        return;
      }
      return;
    }
    const data = input();
    if (!editing || data.access_code || (data.connection.type === 'cloud' && cloud?.status === 'ready')) {
      let verified = false;
      await operation('checking', async () => { await checkPrinter(data); verified = true; });
      if (!verified) return;
    }
    await operation('saving', async () => {
      const saved = await savePrinter(data, editing || undefined);
      selectedId = saved.id;
      accessCode = password = code = '';
      form = false;
    });
  }

  const states: Record<string, TranslationKey> = {
    IDLE: 'printers.state_idle',
    RUNNING: 'printers.state_running',
    PREPARE: 'printers.state_prepare',
    PAUSE: 'printers.state_pause',
    FINISH: 'printers.state_finish',
    FAILED: 'printers.state_failed',
  };
  const printState = (value: string | null) => value ? (states[value] ? t(states[value]) : value) : '—';

  const measure = (value: number | null, suffix = '') => value === null ? '—' : `${value}${suffix}`;
</script>

<section class="pp-page">
  <header class="pp-page__header">
    <h1 class="pp-page__title">{t('printers.title')}</h1>
    <p class="pp-page__subtitle">{t('printers.subtitle')}</p>
    <div class="actions"><button type="button" onclick={() => open()} disabled={busy}>{t('printers.add')}</button></div>
  </header>

  {#if !online}<p role="status">{t('printers.offline')}</p>{/if}

  {#if form}
    <form class="panel editor" onsubmit={(event) => { event.preventDefault(); void submit(); }}>
      <h2>{t(editing ? 'printers.edit' : 'printers.add')}</h2>
      {#if !editing}
        <label>{t('printers.method')}
          <select bind:value={mode} disabled={busy}>
            <option value="local">{t('printers.local')}</option>
            <option value="cloud">Bambu Cloud</option>
          </select>
        </label>
      {/if}

      {#if mode === 'cloud' && !accountId}
        {#if cloud?.status === 'verify'}
          <label>{t(cloud.method === 'totp' ? 'printers.totp' : cloud.method === 'sms' ? 'printers.sms_code' : 'printers.email_code')}
            <input bind:value={code} autocomplete="one-time-code" inputmode="numeric" maxlength="6" />
          </label>
          <button type="button" disabled={busy || code.length !== 6} onclick={() => operation('signing_in', () => signIn())}>{t('printers.verify')}</button>
          <button type="button" disabled={busy} onclick={() => { cloud = undefined; error = ''; }}>{t('printers.reset_login')}</button>
        {:else if cloud?.status === 'ready'}
          {#if !cloud.devices.length}<p>{t('printers.no_devices')}</p>{/if}
          {#each cloud.devices as device (device.serial)}
            <button type="button" onclick={() => {
              if (cloud?.status !== 'ready') return;
              accountId = cloud.account_id;
              name = device.name; serial = device.serial; model = device.model ?? '';
            }}>{device.name} · {device.serial}</button>
          {/each}
        {:else}
          <label>{t('printers.account')}<input bind:value={account} autocomplete="username" /></label>
          <label>{t('printers.password')}<input type="password" bind:value={password} autocomplete="current-password" /></label>
          <label class="inline"><input type="checkbox" bind:checked={china} />{t('printers.china')}</label>
          <button type="button" disabled={busy || !account || !password} onclick={() => operation('signing_in', () => signIn())}>{t('printers.login')}</button>
          <button type="button" disabled={busy || !account} onclick={() => operation('signing_in', () => signIn(true))}>{t('printers.email_login')}</button>
        {/if}
      {:else}
        <label>{t('printers.name')}<input bind:value={name} maxlength="128" required /></label>
        <label>{t('printers.model')}<input bind:value={model} maxlength="80" /></label>
        <label>{t('printers.serial')}<input bind:value={serial} maxlength="64" required readonly={mode === 'cloud'} /></label>
        {#if mode === 'local'}
          <label>{t('printers.address')}
            <input bind:value={address} required oninput={() => { pin = ''; trustedPin = false; }} />
          </label>
          <label>{t('printers.access_code')}<input type="password" autocomplete="off" bind:value={accessCode} required={!editing} /></label>
          {#if pin}
            <p class="pin"><code>{pin}</code></p>
            <label class="inline"><input type="checkbox" bind:checked={trustedPin} />{t('printers.trust')}</label>
          {/if}
        {/if}
        <button type="submit" disabled={busy || (!!pin && !trustedPin)}>
          {t(
            mode === 'local' && !pin && (!editing || address !== originalAddress || accessCode)
              ? 'printers.inspect'
              : 'printers.save',
          )}
        </button>
      {/if}
      {#if phase}<p role="status">{t(`printers.${phase}`)}</p>{/if}
      {#if error}<p role="alert" class="error">{error}</p>{/if}
      <button type="button" disabled={busy} onclick={() => { form = false; accessCode = password = code = ''; }}>{t('printers.cancel')}</button>
    </form>
  {/if}

  {#if online && !printers.length && !form}<p>{t('printers.empty')}</p>{/if}

  <div class="workspace" class:has-detail={!!selected}>
  <div class="fleet">
    {#each printers as snapshot (snapshot.printer.id)}
      {@const data = snapshot.telemetry}
      <button class="panel printer" type="button" aria-pressed={selectedId === snapshot.printer.id}
        onclick={() => { selectedId = snapshot.printer.id; removing = false; error = ''; }}>
        <span class="machine" class:open-frame={/^(A1|P1P)/i.test(snapshot.printer.model ?? '')} aria-hidden="true"></span>
        <strong>{snapshot.printer.name}</strong>
        <span>{snapshot.printer.model ?? 'Bambu Lab'} · {t(`printers.${snapshot.connection}`)}</span>
        <span>{printState(data.state)} · {measure(data.progress_percent, '%')} · {measure(data.remaining_minutes, ' ' + t('printers.minutes'))}</span>
        <span>{t('printers.nozzle')} {measure(data.nozzle_celsius, ' °C')} · {t('printers.bed')} {measure(data.bed_celsius, ' °C')}</span>
        {#if snapshot.stale || !online}<span>{t('printers.stale')}</span>{/if}
      </button>
    {/each}
  </div>

  {#if selected}
    {@const data = selected.telemetry}
    <article class="panel detail">
      <header>
        <h2>{selected.printer.name}</h2>
        <p>{selected.printer.serial} · {t(`printers.${selected.connection}`)}</p>
        {#if selected.stale || !online}<p class="error">{t('printers.stale')}</p>{/if}
        <p>{t('printers.last_report')} {selected.received_at ? new Date(selected.received_at).toLocaleString(getLocale()) : '—'}</p>
      </header>
      <h3>{data.job ?? t('printers.current_job')}</h3>
      <div class="progress">
        <strong>{measure(data.progress_percent, '%')}</strong>
        {#if data.progress_percent !== null}
          <div class="segments" role="meter" aria-valuemin="0" aria-valuemax="100"
            aria-valuenow={data.progress_percent} aria-label={t('printers.progress')}>
            {#each Array(20) as _, index (index)}
              <span class:filled={data.progress_percent >= (index + 1) * 5}></span>
            {/each}
          </div>
        {/if}
      </div>
      <dl>
        <dt>{t('printers.state')}</dt><dd>{printState(data.state)}</dd>
        <dt>{t('printers.remaining')}</dt><dd>{measure(data.remaining_minutes, ' ' + t('printers.minutes'))}</dd>
        <dt>{t('printers.layers')}</dt><dd>{measure(data.current_layer)} / {measure(data.total_layers)}</dd>
        <dt>{t('printers.nozzle')}</dt><dd>{measure(data.nozzle_celsius, ' °C')} / {measure(data.nozzle_target_celsius, ' °C')}</dd>
        <dt>{t('printers.bed')}</dt><dd>{measure(data.bed_celsius, ' °C')} / {measure(data.bed_target_celsius, ' °C')}</dd>
        <dt>{t('printers.chamber')}</dt><dd>{measure(data.chamber_celsius, ' °C')}</dd>
        <dt>{t('printers.speed')}</dt><dd>{measure(data.speed_percent, '%')}</dd>
        <dt>{t('printers.fans')}</dt><dd>{measure(data.part_fan_level)} / {measure(data.auxiliary_fan_level)} / {measure(data.chamber_fan_level)}</dd>
        <dt>{t('printers.errors')}</dt><dd>{[data.print_error, ...(data.hms_codes ?? [])].filter((value) => value !== null && value !== 0).map((value) => '0x' + value?.toString(16)).join(', ') || '—'}</dd>
      </dl>
      <div class="actions">
        <button type="button" disabled={busy} onclick={() => open(selected)}>{t('printers.edit')}</button>
        {#if selected.printer.connection.type === 'cloud' && selected.connection === 'authentication_required'}
          <button type="button" disabled={busy} onclick={() => open(selected, true)}>{t('printers.login')}</button>
        {/if}
        {#if removing}
          <button type="button" disabled={busy} onclick={() => operation('saving', async () => {
            await deletePrinter(selectedId); selectedId = ''; removing = false;
          })}>{t('printers.confirm_delete')}</button>
          <button type="button" onclick={() => { removing = false; }}>{t('printers.cancel')}</button>
        {:else}
          <button type="button" disabled={busy} onclick={() => { removing = true; }}>{t('printers.delete')}</button>
        {/if}
      </div>
      {#if error && !form}<p role="alert" class="error">{error}</p>{/if}
    </article>
  {/if}
  </div>
</section>

<style>
  .workspace { display: grid; gap: 1rem; align-items: start; }
  .fleet { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 19rem), 1fr)); gap: 1rem; }
  @media (min-width: 960px) {
    .workspace.has-detail { grid-template-columns: minmax(16rem, 1fr) minmax(0, 2.35fr); }
    .has-detail .fleet { grid-template-columns: minmax(0, 1fr); }
  }
  .panel { border: 1px solid var(--pp-line-strong); background: var(--pp-surface); padding: 1rem; }
  .printer { display: grid; gap: .45rem; text-align: left; background: transparent; color: inherit; }
  .printer[aria-pressed='true'] { border-color: var(--pp-accent, #dc2832); }
  .editor { display: grid; gap: .8rem; max-inline-size: 36rem; }
  label { display: grid; gap: .25rem; }
  .inline, .actions { display: flex; align-items: center; gap: .6rem; flex-wrap: wrap; }
  .machine { display: block; position: relative; width: 2.6rem; height: 2.8rem; border: 2px solid; border-radius: .25rem; }
  .machine::before { content: ''; position: absolute; inset: .45rem .3rem .35rem; border: 1px solid; border-block-end-width: .3rem; }
  .machine.open-frame { border-inline-start-color: transparent; }
  .machine.open-frame::before { border-inline-start: 0; }
  button:not(.printer), input:not([type='checkbox']), select {
    padding: .55rem .75rem;
    border: 1px solid var(--pp-line-strong);
    background: var(--pp-surface);
    color: var(--pp-ink);
  }
  button:not(:disabled):hover { border-color: var(--pp-accent); }
  button:disabled { opacity: .55; }
  .pin { overflow-wrap: anywhere; }
  .error { font-weight: 650; }
  .detail { min-inline-size: 0; }
  .detail header { margin-block-end: 1rem; }
  .detail header p { color: var(--pp-ink-muted); }
  .detail header .error { color: var(--pp-ink); }
  .detail h3, .progress strong { font-family: var(--pp-font-mono); }
  .detail h3 { overflow-wrap: anywhere; }
  .progress { display: grid; align-items: center; grid-template-columns: auto 1fr; gap: 1rem; }
  .progress strong { font-size: 2.5rem; font-variant-numeric: tabular-nums; }
  .segments { display: grid; grid-template-columns: repeat(20, 1fr); gap: .22rem; }
  .segments span { height: 1.25rem; background: var(--pp-line-strong); }
  .segments .filled { background: var(--pp-accent); }
  @media (prefers-reduced-motion: no-preference) {
    .segments span { transition: background var(--pp-transition); }
  }
  dl { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: .5rem; }
  dd { margin: 0; font-variant-numeric: tabular-nums; }
</style>
