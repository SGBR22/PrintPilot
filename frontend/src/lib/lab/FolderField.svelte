<script lang="ts">
  /** Путь к папке: в программе — системное окно выбора, в браузере — ввод. */
  import { pickFolder } from '$lib/api/endpoint';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import { isDesktopShell } from '$lib/updater/client';

  let { value, onchange }: { value: string; onchange: (value: string) => void } = $props();

  async function pick(): Promise<void> {
    const folder = await pickFolder().catch(() => null);
    if (folder) onchange(folder);
  }
</script>

<div class="lab-row">
  <input
    class="lab-input"
    {value}
    maxlength="500"
    spellcheck="false"
    placeholder={t('lab.folder.placeholder')}
    aria-label={t('lab.folder')}
    onchange={(event) => onchange(event.currentTarget.value.trim())}
  />
  {#if isDesktopShell()}<Button onclick={pick}>{t('lab.folder.pick')}</Button>{/if}
</div>
