<script lang="ts">
  /** Путь к папке: в программе — системное окно выбора, в браузере — ввод. */
  import { pickFolder } from '$lib/api/endpoint';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import { isDesktopShell } from '$lib/updater/client';

  import { errorText } from './model';

  let { value, onchange }: { value: string; onchange: (value: string) => void } = $props();

  let error = $state<string | null>(null);

  async function pick(): Promise<void> {
    error = null;
    try {
      const folder = await pickFolder();
      if (folder) onchange(folder);
    } catch (cause) {
      error = errorText(cause);
    }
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
  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
</div>
