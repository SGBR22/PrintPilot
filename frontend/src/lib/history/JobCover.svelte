<script lang="ts" module>
  /** Картинки уже показанных заданий: при прокрутке и обновлении не качаем их снова. */
  // shortcut: адреса живут до закрытия программы, до 500 картинок; ограничить, если история станет длиннее.
  const covers = new Map<string, Promise<string | null>>();
</script>

<script lang="ts">
  /**
   * Обложка задания: картинка пластины из слайсера. Если её нет, рисуются витки
   * цветов этого задания — видно, что это не модель.
   */
  import type { PrintJob } from '$lib/api/client';
  import { getJobPreview } from '$lib/api/client';

  let { job }: { job: PrintJob } = $props();

  let host: HTMLElement;
  let src = $state<string | null>(null);

  const colors = $derived(job.filaments.map((filament) => filament.color_hex ?? 'var(--pp-ink-muted)'));

  $effect(() => {
    const { id, has_preview } = job;
    if (!has_preview) return;
    let current = true;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting) return;
        observer.disconnect();
        let cover = covers.get(id);
        if (!cover) {
          cover = getJobPreview(id).then(URL.createObjectURL, () => {
            covers.delete(id);
            return null;
          });
          covers.set(id, cover);
        }
        void cover.then((url) => {
          if (current) src = url;
        });
      },
      { rootMargin: '300px' },
    );
    observer.observe(host);
    return () => {
      current = false;
      observer.disconnect();
    };
  });
</script>

<span class="cover" data-result={job.result} bind:this={host}>
  {#if src}
    <img {src} alt="" decoding="async" />
  {:else}
    <svg viewBox="0 0 120 120" aria-hidden="true">
      <circle class="edge" cx="60" cy="60" r="32" />
      {#each [46, 39, 32, 25, 18] as radius, index (radius)}
        <circle
          cx="60"
          cy="60"
          r={radius}
          style:stroke={colors.length > 0 ? colors[index % colors.length] : 'var(--pp-line-strong)'}
        />
      {/each}
      <circle class="hub" cx="60" cy="60" r="8" />
    </svg>
  {/if}
</span>

<style>
  /* Стол принтера: сетка в цвет темы, свет сверху. */
  .cover {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    overflow: hidden;
    background:
      radial-gradient(90% 80% at 50% 20%, color-mix(in srgb, var(--pp-surface) 70%, transparent), transparent),
      repeating-linear-gradient(0deg, var(--pp-line) 0 1px, transparent 1px 22px),
      repeating-linear-gradient(90deg, var(--pp-line) 0 1px, transparent 1px 22px), var(--pp-surface-2);
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    padding: 6px;
    object-fit: contain;
    animation: show 300ms var(--pp-ease) both;
  }

  svg {
    width: min(62%, 150px);
    aspect-ratio: 1;
  }

  circle {
    fill: none;
    stroke-width: 5;
  }

  /* Подложка: белый пластик виден и на светлой теме. */
  .edge {
    stroke: var(--pp-line-strong);
    stroke-width: 36;
  }

  .hub {
    fill: var(--pp-surface);
    stroke: var(--pp-line-strong);
    stroke-width: 1.5;
  }

  [data-result='failed'] :is(img, svg),
  [data-result='cancelled'] :is(img, svg) {
    filter: grayscale(0.85);
    opacity: 0.55;
  }

  @keyframes show {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }
</style>
