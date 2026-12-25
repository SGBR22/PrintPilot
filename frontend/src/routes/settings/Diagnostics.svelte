<script lang="ts">
  /**
   * Диагностика ядра.
   *
   * Раньше эти сведения занимали главную страницу, хотя относятся к работе
   * программы, а не мастерской. Здесь сохранена вся прежняя функциональность:
   * состояние ядра, файл базы, платформа и журнал событий.
   */

  import type { LocaleCode } from '$lib/api/types';
  import { formatDateTime, formatDuration, formatNumber, shortenPath } from '$lib/format';
  import { t } from '$lib/i18n';
  import { loadState, showLoad } from '$lib/load/load.svelte';
  import { rows } from '$lib/load/text';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { refreshSystem, systemState } from '$lib/stores/system.svelte';
  import Button from '$lib/ui/Button.svelte';
  import Card from '$lib/ui/Card.svelte';

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const health = $derived(systemState.health);
  const system = $derived(systemState.system);
  const offline = $derived(systemState.status === 'offline');

  function duration(milliseconds: number): string {
    return formatDuration(milliseconds, {
      day: t('unit.day'),
      hour: t('unit.hour'),
      minute: t('unit.minute'),
      second: t('unit.second'),
    });
  }

  function lastSync(): string {
    if (!systemState.lastSyncAt) return '—';
    return formatDateTime(new Date(systemState.lastSyncAt).toISOString(), locale);
  }
</script>

<div class="diag">
  <p class="diag__subtitle">{t('diagnostics.subtitle')}</p>

  <div class="diag__actions">
    <Button onclick={() => void refreshSystem()}>{t('dashboard.refresh')}</Button>
    <span class="pp-label">{t('dashboard.updated')} · {lastSync()}</span>
  </div>

  {#if offline}
    <div class="offline" role="alert">
      <div class="offline__text">
        <h2>{t('dashboard.offline.title')}</h2>
        <p>{systemState.error ?? t('dashboard.offline.hint')}</p>
      </div>
      <Button variant="solid" onclick={() => void refreshSystem()}>
        {t('dashboard.refresh')}
      </Button>
    </div>
  {/if}

  <div class="pp-grid">
    <Card label={t('diagnostics.core.label')} title={t('diagnostics.core.title')} accent>
      <dl class="rows">
        <div>
          <dt>{t('diagnostics.core.version')}</dt>
          <dd class="pp-value">{health?.version ?? '—'}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.core.uptime')}</dt>
          <dd class="pp-value">{health ? duration(health.uptime_ms) : '—'}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.core.started')}</dt>
          <dd class="pp-value">{formatDateTime(health?.started_at, locale)}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.core.mode')}</dt>
          <dd class="pp-value">
            {system
              ? system.is_desktop
                ? t('diagnostics.core.mode.desktop')
                : t('diagnostics.core.mode.server')
              : '—'}
          </dd>
        </div>
      </dl>
    </Card>

    <Card label={t('diagnostics.db.label')} title={t('diagnostics.db.title')}>
      <dl class="rows">
        <div>
          <dt>{t('diagnostics.db.path')}</dt>
          <dd class="pp-value pp-value--path" title={health?.db.path ?? ''}>
            {health ? shortenPath(health.db.path, 32) : '—'}
          </dd>
        </div>
        <div>
          <dt>{t('diagnostics.db.journal')}</dt>
          <dd class="pp-value">{health?.db.journal_mode.toUpperCase() ?? '—'}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.db.migrations')}</dt>
          <dd class="pp-value">
            {health ? formatNumber(health.db.migrations_applied, locale) : '—'}
          </dd>
        </div>
        <div>
          <dt>{t('diagnostics.db.events')}</dt>
          <dd class="pp-value">{health ? formatNumber(health.db.events, locale) : '—'}</dd>
        </div>
      </dl>
    </Card>

    <Card label={t('diagnostics.system.label')} title={t('diagnostics.system.title')}>
      <dl class="rows">
        <div>
          <dt>{t('diagnostics.system.platform')}</dt>
          <dd class="pp-value">{system ? `${system.os} · ${system.arch}` : '—'}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.system.build')}</dt>
          <dd class="pp-value">{system?.build_target ?? '—'}</dd>
        </div>
        <div>
          <dt>{t('diagnostics.system.dataDir')}</dt>
          <dd class="pp-value pp-value--path" title={system?.data_dir ?? ''}>
            {system ? shortenPath(system.data_dir, 32) : '—'}
          </dd>
        </div>
        <div>
          <dt>{t('diagnostics.system.logDir')}</dt>
          <dd class="pp-value pp-value--path" title={system?.log_dir ?? ''}>
            {system ? shortenPath(system.log_dir, 32) : '—'}
          </dd>
        </div>
      </dl>
    </Card>
  </div>

  <Card label={t('diagnostics.system.label')} title={t('load.title')}>
    <label class="switch">
      <input type="checkbox" checked={loadState.on} onchange={() => showLoad(!loadState.on)} />
      <span>{t('load.toggle')}<small>{t('load.toggle.hint')}</small></span>
    </label>
    {#if loadState.on}
      <dl class="rows">
        {#each rows(loadState.sample) as [name, value] (name)}
          <div><dt>{name}</dt><dd class="pp-value">{value}</dd></div>
        {/each}
      </dl>
    {/if}
    <p class="empty">{t('load.hint.desktop')}</p>
  </Card>

  <Card label={t('diagnostics.events.label')} title={t('diagnostics.events.title')}>
    {#if systemState.events.length === 0}
      <p class="empty">{t('diagnostics.events.empty')}</p>
    {:else}
      <ul class="events">
        {#each systemState.events as event (event.id)}
          <li>
            <span class="events__time pp-mono">{formatDateTime(event.created_at, locale)}</span>
            <span class="events__kind pp-label">{event.kind}</span>
            <span class="events__message">{event.message}</span>
          </li>
        {/each}
      </ul>
    {/if}
    <span class="pp-label">
      {t('diagnostics.events.total')}: {formatNumber(systemState.eventTotal, locale)}
    </span>
  </Card>
</div>

<style>
  .diag {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-5);
  }

  .diag__subtitle {
    color: var(--pp-ink-muted);
    max-width: 62ch;
  }

  .diag__actions {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex-wrap: wrap;
  }

  .offline {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding: var(--pp-space-4) var(--pp-space-5);
    border: 1px solid var(--pp-danger);
    border-radius: var(--pp-radius);
    background: var(--pp-danger-soft);
  }

  .offline__text {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-1);
  }

  .offline__text h2 {
    font-size: 16px;
    color: var(--pp-danger);
  }

  .offline__text p {
    color: var(--pp-ink-soft);
    font-size: var(--pp-text-small);
  }

  .switch {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    cursor: pointer;
  }

  .switch small {
    display: block;
    color: var(--pp-ink-muted);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: 0;
  }

  .rows > div {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding: var(--pp-space-2) 0;
    border-bottom: 1px solid var(--pp-line);
  }

  .rows > div:last-child {
    padding-bottom: 0;
    border-bottom: 0;
  }

  dt {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
    flex: none;
  }

  dd {
    margin: 0;
    text-align: right;
    min-width: 0;
  }

  .events {
    display: flex;
    flex-direction: column;
  }

  .events li {
    display: grid;
    grid-template-columns: 150px 132px 1fr;
    gap: var(--pp-space-3);
    align-items: baseline;
    padding: 9px 0 7px;
    border-bottom: 1px solid var(--pp-line);
    font-size: var(--pp-text-small);
  }

  .events li:last-child {
    border-bottom: 0;
  }

  .events__time {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .events__kind {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .events__message {
    color: var(--pp-ink-soft);
  }

  .empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  @media (max-width: 760px) {
    .events li {
      grid-template-columns: 1fr;
      gap: var(--pp-space-1);
    }
  }
</style>
