<script lang="ts">
  /** Схема проекта: картинка с увеличением или плитка файла, который открывает система. */
  import type { ProjectFile } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';

  import Icon from './Icon.svelte';
  import LabImage from './LabImage.svelte';
  import { fileName, isImage } from './model';

  let {
    projectId,
    label,
    path,
    files,
    onchange,
    onopen,
  }: {
    projectId: string;
    label: string;
    path: string;
    files: ProjectFile[];
    onchange: (path: string) => void;
    /** Нет на телефоне: файл открывается программой на компьютере. */
    onopen?: (path: string) => void;
  } = $props();

  let zoomed = $state(false);

  // Выбранный файл остаётся в списке, даже если папка сейчас недоступна.
  const options = $derived([
    ...new Set([
      ...(path ? [path] : []),
      ...files.filter((file) => ['image', 'document', 'scheme'].includes(file.kind)).map((file) => file.path),
    ]),
  ]);
</script>

{#if path || options.length > 0}
  <figure>
    {#if path && isImage(path)}
      <button type="button" class="view" title={t('lab.scheme.zoom')} aria-label={`${t('lab.scheme.zoom')}: ${label}`} onclick={() => (zoomed = true)}>
        <LabImage {projectId} {path} alt={label} fit="contain" />
      </button>
    {:else if path}
      <div class="file">
        <Icon name="scheme" size={32} />
        <span>{fileName(path)}</span>
        {#if onopen}<Button onclick={() => onopen(path)}>{t('lab.scheme.openFile')}</Button>{/if}
      </div>
    {/if}
    <figcaption>
      <span>{label}</span>
      <select class="lab-input lab-input--quiet" value={path} aria-label={label} onchange={(event) => onchange(event.currentTarget.value)}>
        <option value="">{path ? t('lab.scheme.none') : t('lab.scheme.pick')}</option>
        {#each options as option (option)}<option value={option}>{option}</option>{/each}
      </select>
    </figcaption>
  </figure>
{/if}

{#if zoomed}
  <dialog class="zoom" aria-label={label} {@attach (node) => node.showModal()} onclose={() => (zoomed = false)}>
    <button type="button" class="full" aria-label={t('lab.close')} onclick={() => (zoomed = false)}>
      <LabImage {projectId} {path} alt={label} fit="contain" />
    </button>
  </dialog>
{/if}

<style>
  figure {
    display: grid;
    gap: 8px;
    margin: 0 0 var(--pp-space-4);
  }

  .view {
    display: block;
    width: 100%;
    height: clamp(220px, 34vh, 420px);
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: #fff;
    cursor: zoom-in;
  }

  .file {
    display: grid;
    justify-items: center;
    gap: 10px;
    padding: var(--pp-space-6);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    overflow-wrap: anywhere;
  }

  figcaption {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  figcaption span {
    flex: none;
  }

  .zoom {
    width: 100vw;
    max-width: none;
    height: 100vh;
    max-height: none;
    padding: 24px;
    border: 0;
    background: transparent;
  }

  .zoom::backdrop {
    background: rgba(10, 10, 10, 0.86);
  }

  .full {
    display: block;
    width: 100%;
    height: 100%;
    cursor: zoom-out;
  }

  .full :global(img) {
    border-radius: var(--pp-radius);
  }
</style>
