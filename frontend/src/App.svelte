<script lang="ts">
  import { onMount } from 'svelte';

  import MainLayout from '$app/layout/MainLayout.svelte';
  import { initRouter, routerState } from '$app/router.svelte';
  import { startSystemPolling } from '$lib/stores/system.svelte';
  import { loadSettings, settingsState } from '$lib/stores/settings.svelte';
  import { checkForUpdates } from '$lib/stores/updater.svelte';
  import Dashboard from '$routes/dashboard/Dashboard.svelte';
  import AmsImport from '$routes/ams-import/AmsImport.svelte';
  import Materials from '$routes/materials/Materials.svelte';
  import NotFound from '$routes/NotFound.svelte';
  import Printers from '$routes/printers/Printers.svelte';
  import SettingsScreen from '$routes/settings/Settings.svelte';
  import WhatsNewDialog from '$lib/ui/WhatsNewDialog.svelte';

  onMount(() => {
    const stopRouter = initRouter();
    const stopPolling = startSystemPolling();
    // Проверка обновлений при запуске зависит от настройки, поэтому ждём её
    // загрузки: иначе приложение сходило бы в сеть вопреки выбору пользователя.
    void loadSettings().then(() => {
      if (settingsState.values.auto_update_check) {
        void checkForUpdates({ silent: true });
      }
    });

    return () => {
      stopRouter();
      stopPolling();
    };
  });
</script>

<MainLayout>
  {#if routerState.route === 'dashboard'}
    <Dashboard />
  {:else if routerState.route === 'printers'}
    <Printers />
  {:else if routerState.route === 'ams-import'}
    <AmsImport />
  {:else if routerState.route === 'materials'}
    <Materials />
  {:else if routerState.route === 'settings'}
    <SettingsScreen tab="general" />
  {:else if routerState.route === 'settings-diagnostics'}
    <SettingsScreen tab="diagnostics" />
  {:else}
    <NotFound />
  {/if}
</MainLayout>

<WhatsNewDialog />
