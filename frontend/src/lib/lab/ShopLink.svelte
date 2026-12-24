<script lang="ts">
  /** Ссылка на магазин: открывается в браузере, а не внутри программы. */
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';

  import { shopUrl } from './plan';

  let { url }: { url: string } = $props();

  const href = $derived(shopUrl(url));
  let failed = $state(false);

  function open(event: MouseEvent): void {
    if (!device.openUrl) return;
    event.preventDefault();
    failed = false;
    device.openUrl(href).catch(() => (failed = true));
  }
</script>

<a class="lab-link" {href} target="_blank" rel="noopener noreferrer" onclick={open}>{t('lab.parts.shop')}</a>
{#if failed}<span class="lab-error" role="alert">{t('lab.parts.shopFailed')}</span>{/if}
