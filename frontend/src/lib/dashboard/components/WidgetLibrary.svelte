<script lang="ts">
  /**
   * Библиотека виджетов.
   *
   * Панель справа: название, описание, схема композиции, допустимые размеры
   * и кнопка добавления. Список строится по реестру типов, поэтому новый
   * виджет появляется здесь без правки страницы.
   */

  import { t } from '$lib/i18n';
  import { WIDGET_LIBRARY } from '$lib/dashboard/registry';
  import { countWidgets, MAX_WIDGETS } from '$lib/dashboard/layout';
  import { currentState, dashboardState } from '$lib/stores/dashboard.svelte';
  import Button from '$lib/ui/Button.svelte';
  import type { WidgetKind } from '$lib/api/types';

  import WidgetPreview from './WidgetPreview.svelte';

  let {
    onadd,
    onclose,
  }: {
    onadd: (kind: WidgetKind) => void;
    onclose: () => void;
  } = $props();

  const profile = $derived(
    currentState().profiles.find((item) => item.id === currentState().activeProfileId),
  );
  const total = $derived(profile?.widgets.length ?? 0);
  const atLimit = $derived(total >= MAX_WIDGETS);
</script>

<aside class="pp-drawer" aria-label={t('dashboard.library.title')}>
  <header class="pp-drawer__head">
    <div>
      <span class="pp-label">{t('kicker.library')}</span>
      <h2>{t('dashboard.library.title')}</h2>
      <p>{t('dashboard.library.hint')}</p>
    </div>
    <button
      type="button"
      class="pp-widget__tool"
      aria-label={t('dashboard.library.close')}
      title={t('dashboard.library.close')}
      onclick={onclose}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M5 5l14 14 M19 5L5 19" />
      </svg>
    </button>
  </header>

  <div class="pp-drawer__list pp-scroll">
    {#each WIDGET_LIBRARY as definition, position (definition.kind)}
      {@const info = dashboardState.limits[definition.kind]}
      {@const count = countWidgets(currentState(), definition.kind)}
      <article class="pp-lib-card" style="--enter: {position}">
        <WidgetPreview kind={definition.kind} />

        <div class="pp-lib-card__body">
          <span class="pp-lib-card__title">{t(definition.titleKey)}</span>
          <span class="pp-lib-card__desc">{t(definition.descriptionKey)}</span>

          <div class="pp-lib-card__foot">
            <span class="pp-w-caption">
              {t('dashboard.library.sizes', {
                minW: info.min_width,
                maxW: info.max_width,
                minH: info.min_height,
                maxH: info.max_height,
              })}
            </span>
            <span class="pp-w-caption">
              {t('dashboard.library.added', { count })}
            </span>
            <Button
              variant="ghost"
              disabled={atLimit}
              onclick={() => onadd(definition.kind)}
            >
              + {t('dashboard.library.add')}
            </Button>
          </div>
        </div>
      </article>
    {/each}

    {#if atLimit}
      <p class="pp-w-caption">{t('dashboard.library.limit', { max: MAX_WIDGETS })}</p>
    {/if}
  </div>
</aside>
