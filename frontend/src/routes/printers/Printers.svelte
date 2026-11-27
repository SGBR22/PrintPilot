<script lang="ts">
  import { t, tList } from '$lib/i18n';
  import StubPanel from '$lib/ui/StubPanel.svelte';
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">FLEET</span>
    <h1 class="pp-page__title">{t('printers.title')}</h1>
    <p class="pp-page__subtitle">{t('printers.subtitle')}</p>
  </header>

  <StubPanel
    title={t('printers.title')}
    description={t('printers.subtitle')}
    planned={tList('printers')}
  />
</div>
