<script lang="ts">
  /** Картинка из папки проекта; без неё — контуры слоёв, свои у каждого проекта. */
  import { getPlateImage, getProjectImage } from '$lib/api/client';

  import { contours } from './model';

  let {
    projectId,
    path,
    plate,
    seed = '',
    alt = '',
    fit = 'cover',
  }: {
    projectId: string;
    path: string;
    /** Задана — картинка пластины из файла печати, а не сам файл. */
    plate?: number | null;
    seed?: string;
    alt?: string;
    fit?: 'cover' | 'contain';
  } = $props();

  let src = $state<string | null>(null);
  let drawing = $state<SVGElement | null>(null);
  let near = $state(false);

  // Пятьдесят пластин сразу не нужны: картинка грузится, когда до неё докрутили.
  $effect(() => {
    if (near || !drawing) return;
    const observer = new IntersectionObserver(([entry]) => entry?.isIntersecting && (near = true), { rootMargin: '300px' });
    observer.observe(drawing);
    return () => observer.disconnect();
  });

  $effect(() => {
    const [id, file, number] = [projectId, path, plate];
    src = null;
    if (!file || !near) return;
    let current = true;
    let url: string | undefined;
    (number === undefined ? getProjectImage(id, file) : getPlateImage(id, file, number)).then(
      (blob) => {
        if (!current) return;
        url = URL.createObjectURL(blob);
        src = url;
      },
      // Файл убрали из папки: остаётся рисунок.
      () => {},
    );
    return () => {
      current = false;
      if (url) URL.revokeObjectURL(url);
    };
  });
</script>

{#if src}
  <img {src} {alt} style:object-fit={fit} decoding="async" />
{:else}
  <svg bind:this={drawing} viewBox="0 0 320 200" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
    {#each contours(seed || projectId) as d, index (index)}
      <path {d} style:opacity={0.95 - index * 0.06} />
    {/each}
  </svg>
{/if}

<style>
  img,
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }

  img {
    animation: show 260ms var(--pp-ease) both;
  }

  svg {
    background: radial-gradient(80% 100% at 50% 40%, var(--pp-accent-soft), transparent 75%), var(--pp-surface-2);
  }

  path {
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }

  @keyframes show {
    from {
      opacity: 0;
    }
  }
</style>
