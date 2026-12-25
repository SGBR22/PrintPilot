<script lang="ts">
  import { onMount, untrack } from 'svelte';

  import MainLayout from '$app/layout/MainLayout.svelte';
  import { initRouter, routerState } from '$app/router.svelte';
  import { loadState, watchLoad } from '$lib/load/load.svelte';
  import { revision, startChangeStream } from '$lib/stores/changes.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import { startSystemPolling } from '$lib/stores/system.svelte';
  import { loadSettings, settingsState } from '$lib/stores/settings.svelte';
  import { checkForUpdates } from '$lib/stores/updater.svelte';
  import Dashboard from '$routes/dashboard/Dashboard.svelte';
  import AmsChanges from '$routes/ams-import/AmsChanges.svelte';
  import AmsImport from '$routes/ams-import/AmsImport.svelte';
  import Assistant, { voice } from '$routes/assistant/Assistant.svelte';
  import PendingActions from '$routes/assistant/PendingActions.svelte';
  import History from '$routes/history/History.svelte';
  import Lab from '$routes/lab/Lab.svelte';
  import LabProject from '$routes/lab/Project.svelte';
  import { navigate } from '$app/router.svelte';
  import Materials from '$routes/materials/Materials.svelte';
  import NotFound from '$routes/NotFound.svelte';
  import Printers from '$routes/printers/Printers.svelte';
  import PhoneRequest from '$routes/settings/PhoneRequest.svelte';
  import SettingsScreen from '$routes/settings/Settings.svelte';
  import CinemaStage from '$lib/theme/cinema/CinemaStage.svelte';
  import { themeState } from '$lib/theme/theme-state.svelte';
  import HideoutStage from '$lib/theme/HideoutStage.svelte';
  import SceneStage from '$lib/theme/SceneStage.svelte';
  import { CINEMA_PALETTES, resolveEffects } from '$lib/theme/effects';
  import { liteState, watchSmoothness } from '$lib/theme/lite.svelte';
  import ToonStage from '$lib/theme/ToonStage.svelte';
  import WhatsNewDialog from '$lib/ui/WhatsNewDialog.svelte';

  const palette = $derived(settingsState.values.palette);
  const fx = $derived(resolveEffects(palette, settingsState.values.theme_effects));
  const motion = $derived(fx.motion && !liteState.on);
  const quality = $derived(fx.quality);

  $effect(() => {
    void palette;
    return watchSmoothness(quality);
  });

  $effect(() => (loadState.on ? watchLoad() : undefined));

  $effect(() => {
    if (revision('spools') > 0 && untrack(() => spoolsState.loaded)) untrack(() => void loadSpools());
  });
  $effect(() => {
    if (revision('settings') > 0) untrack(() => settingsState.status !== 'saving' && void loadSettings());
  });

  onMount(() => {
    const stopRouter = initRouter();
    const stopPolling = startSystemPolling();
    const stopChanges = startChangeStream();
    // Проверка при запуске идёт всегда, но при выключенной автопроверке
    // баннер появляется только для крупного обновления (смена X или Y в X.Y.Z).
    void loadSettings().then(() => {
      void checkForUpdates({ silent: true, majorOnly: !settingsState.values.auto_update_check });
    });

    return () => {
      stopRouter();
      stopPolling();
      stopChanges();
    };
  });
</script>

<svelte:window
  onkeydown={(event) => {
    // Ctrl+Пробел на любом экране — открыть помощника и слушать.
    if (event.code === 'Space' && event.ctrlKey && !event.repeat && routerState.route !== 'assistant') {
      event.preventDefault();
      voice.armed = true;
      navigate('assistant');
    }
  }}
/>

{#if !settingsState.loaded}
  <!-- До ответа ядра палитра неизвестна: чужая сцена не должна мелькнуть. -->
{:else if palette === 'toon'}
  <ToonStage {motion} cursor={fx.cursor} scene={fx.scene} extras={fx.extras} />
{:else if palette === 'hideout'}
  <HideoutStage mode={themeState.resolved} {motion} cursor={fx.cursor} scene={fx.scene} extras={fx.extras} />
{:else if CINEMA_PALETTES.includes(palette)}
  <CinemaStage {palette} dark={themeState.resolved === 'dark'} {fx} lite={liteState.on} />
{:else if fx.scene}
  <SceneStage {palette} mode={themeState.resolved} {fx} lite={liteState.on} />
{/if}
{#if fx.scene}<div class="pp-scene-dim" aria-hidden="true"></div>{/if}

<MainLayout>
  {#if routerState.route === 'dashboard'}
    <Dashboard />
  {:else if routerState.route === 'printers'}
    <Printers />
  {:else if routerState.route === 'ams-import'}
    <AmsImport />
  {:else if routerState.route === 'materials'}
    <Materials />
  {:else if routerState.route === 'history'}
    <History />
  {:else if routerState.route === 'lab'}
    {#if routerState.labProjectId}
      {#key routerState.labProjectId}<LabProject id={routerState.labProjectId} />{/key}
    {:else}
      <Lab />
    {/if}
  {:else if routerState.route === 'assistant'}
    <Assistant />
  {:else if routerState.route === 'settings'}
    <SettingsScreen tab={routerState.settingsTab} />
  {:else}
    <NotFound />
  {/if}
</MainLayout>

<div class="prompts">
  <PhoneRequest />
  {#if routerState.route !== 'ams-import'}<AmsChanges />{/if}
  {#if routerState.route !== 'assistant'}<PendingActions />{/if}
</div>

<WhatsNewDialog />

<style>
  .prompts {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 60;
    display: grid;
    gap: 10px;
    width: min(360px, calc(100vw - 48px));
  }

  /* Карточка в углу не должна закрывать конец страницы: его можно докрутить. */
  :global(#app:has(.prompts > *)) :global(.workspace__content)::after {
    content: '';
    display: block;
    flex: none;
    height: 260px;
  }

  .prompts:empty {
    display: none;
  }
</style>
