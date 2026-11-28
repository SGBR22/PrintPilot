<script lang="ts">
  import type { Snippet } from 'svelte';

  import Sidebar from './Sidebar.svelte';
  import TopBar from './TopBar.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { updateBannerVisible } from '$lib/stores/updater.svelte';
  import UpdateBanner from '$lib/ui/UpdateBanner.svelte';

  let { children }: { children?: Snippet } = $props();

  const collapsed = $derived(settingsState.values.sidebar_collapsed);
  const showUpdate = $derived(updateBannerVisible());
</script>

<div class="shell" class:is-collapsed={collapsed}>
  <Sidebar />
  <div class="workspace">
    <TopBar />
    {#if showUpdate}
      <UpdateBanner />
    {/if}
    <main class="workspace__content pp-scroll">
      {@render children?.()}
    </main>
  </div>
</div>

<style>
  .shell {
    display: flex;
    height: 100%;
    background: var(--pp-bg);
    color: var(--pp-ink);
  }

  .workspace {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-width: 0;
    height: 100%;
  }

  .workspace__content {
    flex: 1 1 auto;
    min-height: 0;
  }
</style>
