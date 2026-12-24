<script lang="ts">
  /** Модели чата и речи: скачать, выбрать, найти на ПК, стереть с диска. */
  import type { AssistantModel, AssistantStatus } from '$lib/api/client';
  import { installAssistant, removeModel, searchModels, selectModel } from '$lib/api/client';
  import { device } from '$lib/device';
  import { t, type TranslationKey } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  let {
    status,
    busy = false,
    onchange,
  }: { status: AssistantStatus; busy?: boolean; onchange: () => Promise<void> } = $props();

  let folder = $state('');
  let found = $state<number | null>(null);
  let working = $state(false);
  let doomed = $state<AssistantModel | null>(null);
  let error = $state<string | null>(null);

  const gb = (bytes: number) => (bytes / 1024 ** 3).toFixed(1);
  const loading = $derived(status.phase === 'downloading' || status.phase === 'starting');
  const locked = $derived(busy || working || loading);
  const groups = $derived([
    {
      title: t('assistant.models.chat'),
      models: status.models,
      chosen: status.model,
      ready: status.engine_ready,
      recommended: status.recommended,
    },
    {
      title: t('assistant.models.voice'),
      models: status.voices,
      chosen: status.voice,
      ready: status.voice_engine_ready,
      recommended: status.voices[0]?.id,
    },
  ]);

  function note(model: AssistantModel): string {
    const key = `assistant.note.${model.id}` as TranslationKey;
    const text = t(key);
    return text === key ? '' : text;
  }

  async function run(work: () => Promise<unknown>): Promise<void> {
    error = null;
    working = true;
    try {
      await work();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      working = false;
    }
    await onchange();
  }

  async function search(): Promise<void> {
    found = null;
    await run(async () => {
      found = (await searchModels(folder.trim() || undefined)).found;
    });
  }
</script>

<section class="models" aria-label={t('assistant.models')}>
  {#if status.phase === 'downloading'}
    <div class="download" role="status">
      <div class="download__bar">
        <span style:transform="scaleX({status.total ? status.done / status.total : 0})"></span>
      </div>
      <span class="pp-muted">
        {t('assistant.setup.downloading', { done: gb(status.done), total: gb(status.total) })}
      </span>
    </div>
  {:else if status.phase === 'failed'}
    <p class="error" role="alert">{status.message}</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <div class="groups">
    {#each groups as group (group.title)}
      <div class="group">
        <h3>{group.title}</h3>
        <ul>
          {#each group.models as model, index (model.id)}
            <li class="row" class:is-chosen={model.id === group.chosen && group.ready} style:--i={index}>
              <div class="row__text">
                <span class="row__name">
                  {model.label}
                  {#if model.id === group.recommended}
                    <span class="badge">{t('assistant.setup.recommended')}</span>
                  {/if}
                </span>
                <span class="pp-muted row__note">
                  {t('assistant.models.size', { gb: gb(model.size) })}{note(model) ? ` · ${note(model)}` : ''}
                  {#if model.source}
                    · <span title={t('assistant.models.foreignHint')}>
                      {t('assistant.models.foreign', { source: model.source })}
                    </span>
                  {/if}
                  {#if !model.installed && status.vram_mib && model.min_vram_mib > status.vram_mib}
                    · {t('assistant.models.heavy')}
                  {/if}
                </span>
              </div>
              <div class="row__actions">
                {#if !model.installed || !group.ready}
                  <Button disabled={locked} onclick={() => run(() => installAssistant(model.id))}>
                    {model.installed ? t('assistant.models.enable') : t(device.phone ? 'm.assistant.download' : 'assistant.models.download')}
                  </Button>
                {:else if model.id === group.chosen}
                  <span class="used">{t('assistant.models.used')}</span>
                {:else}
                  <Button disabled={locked} onclick={() => run(() => selectModel(model.id))}>
                    {t('assistant.models.use')}
                  </Button>
                {/if}
                {#if model.installed && !model.source}
                  <Button disabled={locked} onclick={() => (doomed = model)}>
                    {t('assistant.models.remove')}
                  </Button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  </div>

  {#if !device.phone}
    <form
      class="search"
      onsubmit={(event) => {
        event.preventDefault();
        void search();
      }}
    >
      <input
        bind:value={folder}
        placeholder={t('assistant.models.folder')}
        aria-label={t('assistant.models.folder')}
      />
      <Button type="submit" disabled={locked}>{t('assistant.models.search')}</Button>
      {#if found !== null}
        <span role="status">{t('assistant.models.found', { count: found })}</span>
      {/if}
    </form>
    <p class="pp-muted hint">{t('assistant.models.searchHint')}</p>
  {/if}
</section>

{#if doomed}
  <ConfirmDialog
    title={t('assistant.models.removeTitle', { name: doomed.label })}
    message={t('assistant.models.removeHint', { gb: gb(doomed.size) })}
    confirmLabel={t('assistant.models.remove')}
    busyLabel={t('assistant.models.removing')}
    busy={working}
    onconfirm={() => {
      const id = doomed?.id;
      if (id) void run(() => removeModel(id)).then(() => (doomed = null));
    }}
    oncancel={() => (doomed = null)}
  />
{/if}

<style>
  .models {
    display: grid;
    gap: 14px;
  }

  .models p,
  .models h3,
  .models ul {
    margin: 0;
    padding: 0;
  }

  .groups {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr));
    gap: 20px;
  }

  h3 {
    font-size: 0.95rem;
    font-weight: 600;
    margin-bottom: 6px;
  }

  ul {
    list-style: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 10px;
    border-bottom: 1px solid var(--pp-line);
    animation: row-in 320ms var(--pp-ease-out) both;
    animation-delay: calc(min(var(--i), 8) * 25ms);
    transition: background var(--pp-transition);
  }

  .row:last-child {
    border-bottom: 0;
  }

  .row.is-chosen {
    background: var(--pp-accent-soft);
    border-radius: var(--pp-radius-sm);
  }

  @keyframes row-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  .row__text {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }

  .row__name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .row__note {
    font-size: 0.8rem;
    overflow-wrap: anywhere;
  }

  .row__actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }

  .badge {
    padding: 1px 8px;
    border-radius: 999px;
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
    font-size: 0.72rem;
    font-weight: 500;
  }

  .used {
    padding-inline: 8px;
    font-size: 0.82rem;
    font-weight: 600;
  }

  .download {
    display: grid;
    gap: 6px;
  }

  .download__bar {
    height: 6px;
    border-radius: 999px;
    background: var(--pp-line);
    overflow: hidden;
  }

  .download__bar span {
    display: block;
    height: 100%;
    background: var(--pp-accent);
    transform-origin: left;
    transition: transform 900ms linear;
  }

  .search {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .search input {
    flex: 1 1 220px;
    min-width: 0;
    max-width: 420px;
    padding: 8px 10px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-bg);
    color: inherit;
    font: inherit;
  }

  .hint {
    font-size: 0.8rem;
  }

  .error {
    color: var(--pp-danger);
  }
</style>
