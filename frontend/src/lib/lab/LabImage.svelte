<script lang="ts">
  /** Картинка из папки проекта; без неё — контуры слоёв, свои у каждого проекта. */
  import { getProjectImage } from '$lib/api/client';

  import { contours } from './model';

  let {
    projectId,
    path,
    seed = '',
    alt = '',
    fit = 'cover',
  }: { projectId: string; path: string; seed?: string; alt?: string; fit?: 'cover' | 'contain' } = $props();

  let src = $state<string | null>(null);

  $effect(() => {
    const [id, file] = [projectId, path];
    src = null;
    if (!file) return;
    let current = true;
    let url: string | undefined;
    getProjectImage(id, file).then(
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
  <svg viewBox="0 0 320 200" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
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
