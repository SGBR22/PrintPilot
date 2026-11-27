<script lang="ts">
  import { t, tList } from '$lib/i18n';
  import StubPanel from '$lib/ui/StubPanel.svelte';
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">STOCK</span>
    <h1 class="pp-page__title">{t('materials.title')}</h1>
    <p class="pp-page__subtitle">{t('materials.subtitle')}</p>
  </header>

  <StubPanel
    title={t('materials.title')}
    description={t('materials.subtitle')}
    planned={tList('materials')}
  />
</div>
