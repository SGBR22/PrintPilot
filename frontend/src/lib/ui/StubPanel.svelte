<script lang="ts">
  import { t } from '$lib/i18n';

  let {
    title,
    description,
    planned,
  }: {
    title: string;
    description?: string;
    planned: readonly string[];
  } = $props();
</script>

<section class="stub">
  <div class="stub__head">
    <span class="stub__badge">{t('stub.badge')}</span>
    <h2 class="stub__title">{title}</h2>
    <p class="stub__description">{description ?? t('stub.description')}</p>
  </div>

  <div class="stub__planned">
    <span class="pp-label">{t('stub.planned')}</span>
    <ul>
      {#each planned as item (item)}
        <li>
          <span class="marker" aria-hidden="true"></span>
          {item}
        </li>
      {/each}
    </ul>
  </div>
</section>

<style>
  .stub {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-6);
    padding: var(--pp-space-6);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-surface);
  }

  .stub__head {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    max-width: 62ch;
  }

  .stub__badge {
    align-self: flex-start;
    padding: 3px 8px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius-sm);
    color: var(--pp-accent);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .stub__title {
    font-size: 22px;
    font-weight: 500;
  }

  .stub__description {
    color: var(--pp-ink-muted);
  }

  .stub__planned {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
  }

  li {
    display: flex;
    align-items: baseline;
    gap: var(--pp-space-3);
    padding-bottom: var(--pp-space-2);
    border-bottom: 1px solid var(--pp-line);
    color: var(--pp-ink-soft);
  }

  .marker {
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }
</style>
