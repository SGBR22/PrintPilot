<script lang="ts">
  import type { Snippet } from 'svelte';

  import Sidebar from './Sidebar.svelte';
  import TitleBar from './TitleBar.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { updateBannerVisible } from '$lib/stores/updater.svelte';
  import UpdateBanner from '$lib/ui/UpdateBanner.svelte';
  import { frameState } from '$lib/window/frame.svelte';

  let { children }: { children?: Snippet } = $props();

  const collapsed = $derived(settingsState.values.sidebar_collapsed);
  const showUpdate = $derived(updateBannerVisible());
</script>

{#if frameState.custom}
  <TitleBar />
{/if}
<div class="shell" class:is-collapsed={collapsed} class:has-titlebar={frameState.custom}>
  <Sidebar />
  <div class="workspace">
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
    background: var(--pp-wallpaper), var(--pp-bg);
    background-attachment: fixed;
    color: var(--pp-ink);
  }

  .shell.has-titlebar {
    height: calc(100% - 38px);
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
