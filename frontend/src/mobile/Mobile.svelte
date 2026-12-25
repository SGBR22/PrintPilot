<script lang="ts">
  /** Оболочка телефона: вкладки, переходы, «Назад» и состояние связи. */
  import { type Component, onMount, untrack } from 'svelte';

  import { NAV_ITEMS } from '$app/layout/nav';
  import { routeHref, routeSection } from '$app/router';
  import { initRouter, routerState } from '$app/router.svelte';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import { startPrinterStream } from '$lib/printers/store.svelte';
  import { changesState, revision, startChangeStream } from '$lib/stores/changes.svelte';
  import { loadSettings, settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import { resolveEffects } from '$lib/theme/effects';
  import { watchSmoothness } from '$lib/theme/lite.svelte';
  import { themeState } from '$lib/theme/theme-state.svelte';

  import AmsChanges from '$routes/ams-import/AmsChanges.svelte';
  import PendingActions from '$routes/assistant/PendingActions.svelte';

  import { call, haptic, type Host, onPhone, paintBars, toBackground, unlock } from './native';
  import Overview from './Overview.svelte';
  import Pair from './Pair.svelte';
  import { prefs } from './prefs.svelte';
  import Stage from './Stage.svelte';
  import { backStep } from './tabs';

  type Screen = Component<Record<string, unknown>>;

  // Разделы грузятся по одному: первый экран не ждёт кода лаборатории.
  const LOADERS: Record<string, () => Promise<{ default: unknown }>> = {
    printers: () => import('$routes/printers/Printers.svelte'),
    printer: () => import('./PrinterScreen.svelte'),
    materials: () => import('$routes/materials/Materials.svelte'),
    history: () => import('$routes/history/History.svelte'),
    more: () => import('./More.svelte'),
    settings: () => import('./PhoneSettings.svelte'),
    lab: () => import('$routes/lab/Lab.svelte'),
    project: () => import('$routes/lab/Project.svelte'),
    assistant: () => import('$routes/assistant/Assistant.svelte'),
    'ams-import': () => import('$routes/ams-import/AmsImport.svelte'),
  };
  const LOCK_AFTER_MS = 60_000;

  let pairing = $state<ReturnType<typeof Pair>>();
  let host = $state<Host | null>(null);
  let ready = $state(false);
  let locked = $state(prefs.lock);
  let offline = $state(false);
  let reason = $state('');
  let scroller = $state<HTMLElement | null>(null);
  let screens = $state.raw<Record<string, Screen>>({});
  const scrolls = new Map<string, number>();

  const palette = $derived(settingsState.values.palette);
  const fx = $derived(resolveEffects(palette, settingsState.values.theme_effects));
  const section = $derived(routeSection(routerState.route));
  const home = $derived(prefs.tabs[0] ?? 'dashboard');
  const tabs = $derived([
    ...prefs.tabs.map((tab) => NAV_ITEMS.find((item) => item.route === tab)!),
    { route: 'more' as const, labelKey: 'm.more' as const, icon: 'M5 12h.01M12 12h.01M19 12h.01' },
  ]);
  const at = $derived(Math.max(0, tabs.findIndex((tab) => tab.route === section) < 0 ? tabs.length - 1 : tabs.findIndex((tab) => tab.route === section)));
  const wanted = $derived(
    routerState.route === 'dashboard' || routerState.route === 'not-found'
      ? null
      : routerState.route === 'lab' && routerState.labProjectId
        ? 'project'
        : routerState.route,
  );
  const Current = $derived(wanted ? screens[wanted] : null);
  const view = $derived(routerState.hash.split('?')[0] ?? '');

  async function need(name: string): Promise<void> {
    if (screens[name]) return;
    const loaded = (await LOADERS[name]!()).default as Screen;
    screens = { ...screens, [name]: loaded };
  }

  $effect(() => {
    const names = wanted === 'printers' ? ['printer', 'printers'] : wanted ? [wanted] : [];
    untrack(() => names.forEach((name) => void need(name)));
  });

  // Прокрутка раздела сохраняется, пока приложение открыто.
  $effect(() => {
    const key = view;
    if (!scroller || (wanted && !Current)) return;
    scroller.scrollTop = scrolls.get(key) ?? 0;
  });

  $effect(() => watchSmoothness(fx.quality));
  $effect(() => paintBars(themeState.resolved === 'light'));

  $effect(() => {
    if (revision('spools') > 0 && untrack(() => spoolsState.loaded)) untrack(() => void loadSpools());
  });
  $effect(() => {
    if (revision('settings') > 0) untrack(() => settingsState.status !== 'saving' && void loadSettings());
  });

  // Короткий обрыв при возврате из фона — не повод пугать.
  $effect(() => {
    if (!host || changesState.online) {
      offline = false;
      return;
    }
    const timer = setTimeout(() => {
      if (document.hidden) return;
      offline = true;
      void explain();
    }, 4_000);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!host || !onPhone) return;
    const words = prefs.notify
      ? {
          channel_live: t('m.notice.live'),
          channel_alerts: t('m.notice.alerts'),
          printing: t('m.notice.printing'),
          paused: t('m.notice.paused'),
          done: t('m.notice.done'),
          failed: t('m.notice.failed'),
          stopped: t('m.notice.stopped'),
        }
      : null;
    void call('watch_prints', { words }).catch((cause: unknown) => console.warn('notifications', cause));
  });

  $effect(() => {
    if (!host) return;
    const stops = [startChangeStream(), startPrinterStream()];
    void loadSettings();
    return () => stops.forEach((stop) => stop());
  });

  async function explain(): Promise<void> {
    if (!onPhone) return;
    try {
      await call('connect');
      reason = '';
    } catch (cause) {
      reason = errorMessage(cause);
    }
  }

  async function open(): Promise<void> {
    locked = !(await unlock(t('m.lock.reason')));
  }

  async function forget(): Promise<void> {
    await call('forget').catch(() => {});
    window.location.hash = '#/dashboard';
    locked = false;
    host = null;
  }

  function back(): void {
    if (pairing) {
      if (!pairing.back()) toBackground();
      return;
    }
    const dialogs = document.querySelectorAll<HTMLElement>('dialog[open], [data-back]');
    const top = dialogs[dialogs.length - 1];
    const step = backStep(window.location.hash, Boolean(top), home);
    if (step.kind === 'leave') toBackground();
    else if (step.kind === 'go') window.location.hash = step.hash;
    // Как Esc на компьютере: окно с несохранёнными правками может отказаться.
    else if (top?.dispatchEvent(new Event('cancel', { cancelable: true })) && top instanceof HTMLDialogElement) top.close();
  }

  onMount(() => {
    const stopRouter = initRouter();
    if (window.location.hash === '#/dashboard' && home !== 'dashboard') window.location.replace(`#/${home}`);
    void (async () => {
      host = onPhone
        ? await call<Host | null>('paired_host').catch(() => null)
        : { name: location.hostname, addresses: [], port: 0, fingerprint: '' };
      if (!host) locked = false;
      ready = true;
      if (locked) void open();
      // Остальные разделы — пока пользователь смотрит на первый.
      for (const name of Object.keys(LOADERS)) {
        await new Promise((resolve) => setTimeout(resolve, 150));
        await need(name).catch(() => {});
      }
    })();

    let left = 0;
    const visibility = () => {
      if (document.hidden) {
        left = Date.now();
        return;
      }
      if (prefs.lock && host && left && Date.now() - left > LOCK_AFTER_MS) {
        locked = true;
        void open();
      }
    };
    document.addEventListener('visibilitychange', visibility);

    let unlisten = () => {};
    if (onPhone) {
      void import('@tauri-apps/api/app').then(async ({ onBackButtonPress }) => {
        const listener = await onBackButtonPress(back);
        unlisten = () => void listener.unregister();
      });
    }
    return () => {
      stopRouter();
      unlisten();
      document.removeEventListener('visibilitychange', visibility);
    };
  });
</script>

<Stage />

{#if !ready}
  <span></span>
{:else if !host}
  <Pair bind:this={pairing} onpaired={(next) => (host = next)} />
{:else if locked}
  <main class="lock">
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 11h12v9H6z M8.5 11V8a3.5 3.5 0 0 1 7 0v3" /></svg>
    <h1>PrintPilot</h1>
    <button type="button" class="m-button is-main" onclick={() => void open()}>{t('m.lock.open')}</button>
    <button type="button" class="m-link" onclick={() => void forget()}>{t('m.lock.forget')}</button>
  </main>
{:else}
  <div class="m-app">
    {#if offline}
      <div class="offline" role="status">
        <span>{reason || t('m.offline')}</span>
        <button type="button" onclick={() => void explain()}>{t('m.retry')}</button>
      </div>
    {/if}
    <main bind:this={scroller} onscroll={() => scroller && scrolls.set(view, scroller.scrollTop)}>
      {#key view}
        <div class="view">
          {#if !wanted}
            <Overview />
          {:else if !Current || (wanted === 'printers' && !screens.printer)}
            <div class="loading" aria-hidden="true"><i></i><i></i><i></i></div>
          {:else if wanted === 'printers'}
            <Current Detail={screens.printer} />
          {:else if wanted === 'project'}
            <Current id={routerState.labProjectId} />
          {:else if wanted === 'settings'}
            <Current {host} onforget={() => void forget()} />
          {:else}
            <Current />
          {/if}
        </div>
      {/key}
    </main>
    <div class="prompts">
      {#if routerState.route !== 'ams-import'}<AmsChanges />{/if}
      {#if routerState.route !== 'assistant'}<PendingActions />{/if}
    </div>
    <nav aria-label={t('m.nav')} style:--at={at} style:--of={tabs.length}>
      <span class="pill" aria-hidden="true"></span>
      {#each tabs as tab, index (tab.route)}
        <a
          href={routeHref(tab.route)}
          aria-current={index === at ? 'page' : undefined}
          onclick={(event) => {
            haptic();
            if (routerState.route !== tab.route || routerState.printerId || routerState.labProjectId) return;
            // Повторное касание — наверх.
            event.preventDefault();
            scroller?.scrollTo({ top: 0, behavior: 'smooth' });
          }}
        >
          <svg viewBox="0 0 24 24" class:dots={tab.route === 'more'} aria-hidden="true"><path d={tab.icon} /></svg>
          <span>{t(tab.labelKey)}</span>
        </a>
      {/each}
    </nav>
  </div>
{/if}

<style>
  .m-app {
    display: grid;
    grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr);
    height: 100%;
    padding-bottom: var(--keyboard);
  }

  main:not(.lock) {
    grid-area: 2 / 1;
    overflow: hidden auto;
    padding: var(--safe-top) var(--safe-right) 0 var(--safe-left);
    overscroll-behavior: contain;
  }

  .view {
    min-height: 100%;
    animation: view-in 220ms var(--pp-ease-out);
  }

  :global([data-off~='transitions']) .view {
    animation: none;
  }

  @keyframes view-in {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  nav {
    position: relative;
    grid-row: 3;
    display: grid;
    grid-template-columns: repeat(var(--of), minmax(0, 1fr));
    padding: 6px max(8px, var(--safe-right)) calc(6px + var(--safe-bottom)) max(8px, var(--safe-left));
    border-top: 1px solid var(--pp-line);
    background: var(--pp-surface);
  }

  nav a {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 5px;
    min-height: 54px;
    padding-top: 5px;
    color: var(--pp-ink-muted);
    font-size: clamp(10.5px, 3.2vw, 12px);
  }

  nav a span {
    overflow: hidden;
    max-width: 100%;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  nav [aria-current] {
    color: var(--pp-ink);
    font-weight: 600;
  }

  nav svg {
    width: 23px;
    height: 23px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform var(--pp-transition);
  }

  nav a:active svg {
    transform: scale(0.88);
  }

  nav [aria-current] svg {
    stroke: var(--pp-accent);
  }

  nav .dots {
    stroke-width: 3.4;
  }

  .pill {
    position: absolute;
    top: 6px;
    left: max(8px, var(--safe-left));
    display: grid;
    justify-items: center;
    width: calc((100% - max(8px, var(--safe-left)) - max(8px, var(--safe-right))) / var(--of));
    transform: translateX(calc(var(--at) * 100%));
    transition: transform 320ms var(--pp-ease-out);
  }

  .pill::before {
    content: '';
    width: 56px;
    height: 33px;
    border-radius: 17px;
    background: var(--pp-accent-soft);
  }

  .offline {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: calc(var(--safe-top) + 8px) 16px 8px;
    background: var(--pp-danger);
    color: var(--pp-danger-ink);
    font-size: 14px;
  }

  .offline + main {
    padding-top: 0;
  }

  .offline button {
    min-height: 40px;
    font-weight: 600;
    text-decoration: underline;
  }

  /* Предложения программы лежат над панелью и не двигают экран. */
  .prompts {
    z-index: 5;
    grid-row: 2;
    align-self: end;
    display: grid;
    gap: 8px;
    max-height: 60%;
    margin: 0 12px 12px;
    overflow-y: auto;
    grid-column: 1;
  }

  .loading {
    display: grid;
    gap: 14px;
    padding: 32px var(--m-gutter);
  }

  .loading i {
    height: 120px;
    border-radius: var(--pp-radius-lg);
    background: var(--pp-card, var(--pp-surface));
    animation: m-pulse 1.4s ease-in-out infinite;
  }

  .loading i:first-child {
    width: 55%;
    height: 40px;
  }

  .lock {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 18px;
    height: 100%;
  }

  .lock svg {
    width: 64px;
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 1.2;
  }

  /* Планшет и раскрытый складной телефон: панель сбоку, под большим пальцем. */
  @media (min-width: 600px) {
    .m-app {
      grid-template: auto minmax(0, 1fr) / 92px minmax(0, 1fr);
    }

    .offline {
      grid-column: 1 / -1;
    }

    main:not(.lock) {
      grid-area: 2 / 2;
      padding-left: 0;
    }

    .prompts {
      grid-column: 2;
    }

    nav {
      grid-area: 2 / 1;
      grid-template: repeat(var(--of), 68px) / 1fr;
      align-content: center;
      padding: var(--safe-top) 0 var(--safe-bottom) var(--safe-left);
      border-top: 0;
      border-right: 1px solid var(--pp-line);
    }

    .pill {
      display: none;
    }

    nav [aria-current] svg {
      border-radius: 17px;
      box-shadow: 0 0 0 5px var(--pp-accent-soft);
      background: var(--pp-accent-soft);
    }
  }
</style>
