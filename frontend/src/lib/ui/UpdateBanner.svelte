<script lang="ts">
  /**
   * Уведомление о доступном обновлении.
   *
   * Появляется над содержимым раздела, когда сервер обновлений сообщил
   * о новой версии, и ведёт пользователя к установке: показывает пару
   * версий, прогресс загрузки и кнопки действий.
   */

  import type { LocaleCode } from '$lib/api/types';
  import { formatMegabytes, formatPercent } from '$lib/format';
  import { t } from '$lib/i18n';
  import { downloadRatio } from '$lib/updater/logic';
  import { settingsState } from '$lib/stores/settings.svelte';
  import {
    dismissUpdateNotice,
    installAndRestart,
    updaterState,
  } from '$lib/stores/updater.svelte';
  import Button from '$lib/ui/Button.svelte';

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const stage = $derived(updaterState.stage);
  const busy = $derived(stage === 'downloading' || stage === 'installing');
  const ratio = $derived(downloadRatio(updaterState.progress));
  const total = $derived(updaterState.progress.total);

  function progressLabel(): string {
    const done = formatMegabytes(updaterState.progress.downloaded, locale, t('unit.megabyte'));
    const all = total === null ? null : formatMegabytes(total, locale, t('unit.megabyte'));
    return all === null
      ? t('updates.progressUnknown', { done })
      : t('updates.progress', { done, total: all });
  }
</script>

<section class="banner" data-state={stage} role="status" aria-live="polite">
  <div class="banner__text">
    <span class="pp-label">{t('updates.banner.label')}</span>
    {#if stage === 'restart-required'}
      <p class="banner__title">{t('updates.restarting')}</p>
    {:else}
      <p class="banner__title">
        {t('updates.banner.available', { version: updaterState.available?.version ?? '' })}
      </p>
      <p class="banner__meta">
        {t('updates.versionPair', {
          current: updaterState.available?.currentVersion ?? '',
          next: updaterState.available?.version ?? '',
        })}
      </p>
    {/if}
  </div>

  {#if busy}
    <div class="banner__progress">
      <span class="banner__bar" aria-hidden="true">
        <span class="banner__fill" style="width: {(ratio ?? 0) * 100}%"></span>
      </span>
      <span class="banner__progressText">
        {stage === 'installing' ? t('updates.installing') : progressLabel()}
        {#if ratio !== null && stage === 'downloading'}
          · {formatPercent(ratio * 100, locale)}
        {/if}
      </span>
    </div>
  {:else if stage === 'restart-required'}
    <span class="banner__meta">{t('updates.wait')}</span>
  {:else}
    <div class="banner__actions">
      <Button variant="solid" onclick={() => void installAndRestart()}>
        {t('updates.install')}
      </Button>
      <button type="button" class="banner__later" onclick={dismissUpdateNotice}>
        {t('updates.banner.dismiss')}
      </button>
    </div>
  {/if}
</section>

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: var(--pp-space-5);
    flex-wrap: wrap;
    padding: var(--pp-space-3) var(--pp-space-6);
    border-bottom: 1px solid var(--pp-line-strong);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-surface-2);
  }

  .banner__text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .banner__title {
    font-size: 15px;
    font-weight: 550;
    letter-spacing: -0.01em;
  }

  .banner__meta {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .banner__actions {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    margin-left: auto;
  }

  .banner__later {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .banner__later:hover {
    color: var(--pp-ink);
  }

  .banner__progress {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    margin-left: auto;
    min-width: 260px;
    flex: 1 1 320px;
    max-width: 460px;
  }

  .banner__bar {
    display: block;
    flex: 1 1 auto;
    height: 3px;
    background: var(--pp-line);
    border-radius: 999px;
    overflow: hidden;
  }

  .banner__fill {
    display: block;
    height: 100%;
    background: var(--pp-ink);
    transition: width var(--pp-transition);
  }

  .banner__progressText {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    color: var(--pp-ink-soft);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  @media (max-width: 760px) {
    .banner {
      padding: var(--pp-space-3) var(--pp-space-4);
      gap: var(--pp-space-3);
    }

    .banner__progress {
      min-width: 0;
      flex-basis: 100%;
    }
  }
</style>
