<script lang="ts">
  /** 3D-сборка: детали проекта, которые можно покрутить и расставить. */
  import { onMount, untrack } from 'svelte';

  import type { LabProject, PlanItem, PrintPlan, ScenePart } from '$lib/api/client';
  import { getMesh } from '$lib/api/client';
  import { formatNumber } from '$lib/format';
  import type { LocaleCode } from '$lib/i18n';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import { itemMesh, platesOf } from './plan';
  import type { createScene, ScenePiece, Selected } from './scene';

  let {
    projectId,
    plan,
    progress,
    scene = $bindable(),
    onadd,
  }: {
    projectId: string;
    plan: PrintPlan;
    progress: LabProject['progress'];
    scene: ScenePart[];
    onadd: () => void;
  } = $props();

  /** Больше одинаковых копий только мешают смотреть и тормозят телефон. */
  const MAX_PIECES = 60;
  const locale = $derived(settingsState.values.locale as LocaleCode);

  let canvas = $state<HTMLCanvasElement | null>(null);
  let view = $state.raw<ReturnType<typeof createScene> | null>(null);
  let meshes = $state.raw(new Map<string, Float32Array<ArrayBuffer> | null>());
  let failed = $state(false);
  let selected = $state<Selected | null>(null);
  let mode = $state<'translate' | 'rotate'>('translate');
  let explode = $state(0);

  const done = $derived(new Map(progress.items.map((item) => [item.id, item.done])));
  const sources = $derived(
    plan.items.map((item) => {
      const mesh = itemMesh(plan, item);
      return { item, mesh, source: mesh ? `${mesh.path}\n${mesh.plate ?? ''}` : '' };
    }),
  );
  const wanted = $derived([...new Set(sources.map(({ source }) => source).filter(Boolean))]);
  const loaded = $derived(wanted.filter((source) => meshes.has(source)).length);
  const ready = $derived(loaded === wanted.length);
  const without = $derived(ready ? sources.filter(({ source }) => !meshes.get(source)).map(({ item }) => item) : []);
  const total = $derived(sources.reduce((sum, { item, source }) => sum + (meshes.get(source) ? item.qty : 0), 0));
  const current = $derived(selected ? plan.items.find((item) => item.id === selected?.key.split('\n')[0]) : undefined);

  const nameOf = (item: PlanItem | undefined) => item?.name || t('lab.print.item.unnamed');
  const colorOf = (item: PlanItem) => platesOf(plan, item.id)[0]?.filaments[0]?.color_hex ?? null;

  $effect(() => {
    const queue = wanted.filter((source) => !untrack(() => meshes).has(source));
    let stopped = false;
    async function work(): Promise<void> {
      for (let source = queue.shift(); source && !stopped; source = queue.shift()) {
        const [path = '', plate] = source.split('\n');
        const mesh = await getMesh(projectId, path, Number(plate) || null).catch(() => null);
        if (!stopped) meshes = new Map(meshes).set(source, mesh && mesh.length > 0 ? mesh : null);
      }
    }
    void Promise.all([work(), work()]);
    return () => (stopped = true);
  });

  const pieces = $derived.by((): ScenePiece[] => {
    if (!ready) return [];
    const places = new Map(untrack(() => scene).map((part) => [`${part.item}\n${part.copy}`, part]));
    return sources
      .flatMap(({ item, source }) => {
        const mesh = meshes.get(source);
        if (!mesh) return [];
        return Array.from({ length: Math.min(item.qty, MAX_PIECES) }, (_, copy) => {
          const key = `${item.id}\n${copy}`;
          return { key, source, mesh, done: copy < (done.get(item.id) ?? 0), color: colorOf(item), place: places.get(key) };
        });
      })
      .slice(0, MAX_PIECES);
  });

  // Пересобираем, только когда изменился состав: ввод названия камеру не трогает.
  const signature = $derived(pieces.map(({ key, source, done, color }) => `${key}|${source}|${done}|${color}`).join('\n\n'));
  let shown = '';
  $effect(() => {
    const now = signature;
    if (!view || now === shown) return;
    const first = shown === '';
    shown = now;
    untrack(() => view?.show(pieces, first));
  });

  function place(key: string, { position, rotation }: Pick<ScenePart, 'position' | 'rotation'>): void {
    const [item = '', copy] = key.split('\n');
    const part = { item, copy: Number(copy), position, rotation };
    scene = [...scene.filter((other) => other.item !== part.item || other.copy !== part.copy), part];
  }

  /** Собранное руками одним промахом не теряется. */
  let resetting = $state(false);

  function reset(): void {
    resetting = false;
    scene = [];
    setExplode(0);
    view?.show(pieces.map((piece) => ({ ...piece, place: undefined })), true);
  }

  function setExplode(value: number): void {
    explode = value;
    view?.explode(value);
  }

  function setMode(next: 'translate' | 'rotate'): void {
    mode = next;
    view?.mode(next);
  }

  onMount(() => {
    let gone = false;
    void import('./scene')
      .then(({ createScene }) => {
        if (gone || !canvas) return;
        view = createScene(canvas, { onselect: (value) => (selected = value), onplace: place });
      })
      // Видеокарта без WebGL или старый телефон.
      .catch(() => (failed = true));
    return () => {
      gone = true;
      view?.dispose();
    };
  });

  const millimetres = (value: number) => formatNumber(Math.round(value * 10) / 10, locale);
</script>

<section class="lab-panel viewer" aria-label={t('lab.3d')}>
  <div class="stage">
    <canvas bind:this={canvas} aria-label={t('lab.3d.hint')}></canvas>
    {#if failed}
      <p class="cover">{t('lab.3d.failed')}</p>
    {:else if !ready}
      <p class="cover" role="status">{t('lab.3d.loading', { done: loaded, total: wanted.length })}</p>
    {:else if total === 0}
      <div class="cover">
        <p>{t(plan.items.length === 0 ? 'lab.3d.empty' : 'lab.3d.noModels')}</p>
        {#if plan.items.length === 0}<Button variant="solid" onclick={onadd}>{t('lab.add.parts')}</Button>{/if}
      </div>
    {/if}
    {#if total > 0}
      <div class="lab-tabs views" role="group" aria-label={t('lab.3d.view')}>
        <button type="button" onclick={() => view?.look('iso')}>{t('lab.3d.view.iso')}</button>
        <button type="button" onclick={() => view?.look('front')}>{t('lab.3d.view.front')}</button>
        <button type="button" onclick={() => view?.look('top')}>{t('lab.3d.view.top')}</button>
      </div>
      <p class="legend"><i class="solid"></i>{t('lab.3d.done')}<i></i>{t('lab.3d.left')}</p>
    {/if}
  </div>

  {#if total > 0}
    <div class="controls">
      <div class="current">
        {#if selected}
          <strong>{nameOf(current)}</strong>
          <span class="lab-hint">{selected.size.map(millimetres).join(' × ')} {t('lab.3d.mm')}</span>
        {:else}
          <span class="lab-hint">{t('lab.3d.hint')}</span>
        {/if}
      </div>
      {#if selected && explode === 0}
        <div class="lab-row">
          <div class="lab-tabs" role="radiogroup" aria-label={t('lab.3d.tool')}>
            <button type="button" role="radio" aria-checked={mode === 'translate'} onclick={() => setMode('translate')}>{t('lab.3d.move')}</button>
            <button type="button" role="radio" aria-checked={mode === 'rotate'} onclick={() => setMode('rotate')}>{t('lab.3d.rotate')}</button>
          </div>
          <div class="lab-tabs" role="group" aria-label={t('lab.3d.turn')}>
            {#each ['x', 'y', 'z'] as const as axis (axis)}
              <button type="button" aria-label={t('lab.3d.turn.axis', { axis: axis.toUpperCase() })} onclick={() => view?.turn(axis)}>{axis.toUpperCase()} 90°</button>
            {/each}
          </div>
          <Button onclick={() => view?.land()}>{t('lab.3d.land')}</Button>
        </div>
      {/if}
      <div class="lab-row end">
        <label class="explode"
          >{t('lab.3d.explode')}<input
            type="range"
            min="0"
            max="1"
            step="0.01"
            value={explode}
            style:--fill={`${explode * 100}%`}
            oninput={(event) => setExplode(event.currentTarget.valueAsNumber)}
          /></label
        >
        <Button onclick={() => (scene.length > 0 ? (resetting = true) : reset())}>{t('lab.3d.reset')}</Button>
      </div>
    </div>
    {#if total > MAX_PIECES}<p class="lab-hint note">{t('lab.3d.limit', { shown: MAX_PIECES, total })}</p>{/if}
    {#if without.length > 0}<p class="lab-hint note">{t('lab.3d.without', { list: without.map(nameOf).join(', ') })}</p>{/if}
  {/if}
</section>

{#if resetting}
  <ConfirmDialog
    title={t('lab.3d.reset.title')}
    message={t('lab.3d.reset.text')}
    confirmLabel={t('lab.3d.reset')}
    onconfirm={reset}
    oncancel={() => (resetting = false)}
  />
{/if}

<style>
  .viewer {
    padding: 0;
    overflow: hidden;
  }

  .stage {
    position: relative;
    height: clamp(340px, 62vh, 760px);
    background: radial-gradient(75% 90% at 50% 38%, var(--pp-surface-opaque, var(--pp-surface)), var(--pp-surface-2) 78%);
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    outline: none;
    touch-action: none;
    cursor: grab;
  }

  canvas:active {
    cursor: grabbing;
  }

  .cover {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
    color: var(--pp-ink-soft);
    text-align: center;
    text-wrap: balance;
  }

  .views {
    position: absolute;
    top: 14px;
    right: 14px;
    background: var(--pp-surface-opaque, var(--pp-surface));
  }

  .legend {
    position: absolute;
    bottom: 14px;
    left: 18px;
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--pp-ink-soft);
    font-size: 13px;
    pointer-events: none;
  }

  .legend i {
    width: 12px;
    height: 12px;
    border: 1px solid var(--pp-ink-muted);
    border-radius: 3px;
  }

  .legend i:not(:first-child) {
    margin-left: 10px;
  }

  .legend .solid {
    background: var(--pp-ink-muted);
  }

  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-3) var(--pp-space-5);
    padding: var(--pp-space-4) var(--pp-space-5);
    border-top: 1px solid var(--pp-line);
  }

  .current {
    display: grid;
    flex: 1 1 200px;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .end {
    margin-left: auto;
  }

  .explode {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
  }

  .explode input {
    width: 130px;
  }

  .note {
    padding: 0 var(--pp-space-5) var(--pp-space-4);
  }
</style>
