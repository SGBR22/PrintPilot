<script lang="ts">
  import { routeHref } from '$app/router';
  import { t } from '$lib/i18n';
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">404</span>
    <h1 class="pp-page__title">{t('notFound.title')}</h1>
    <p class="pp-page__subtitle">{t('notFound.description')}</p>
  </header>

  <div>
    <a class="back" href={routeHref('dashboard')}>{t('notFound.back')}</a>
  </div>
</div>

<style>
  .back {
    display: inline-flex;
    padding: var(--pp-space-2) var(--pp-space-4);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    font-family: var(--pp-label-font);
    font-size: 12px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .back:hover {
    border-color: var(--pp-ink);
  }
</style>
