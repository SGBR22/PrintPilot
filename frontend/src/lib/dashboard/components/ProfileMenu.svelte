<script lang="ts">
  /**
   * Переключатель профилей рабочего пространства.
   *
   * Профиль — это именованный набор виджетов. Переключение, создание,
   * переименование и удаление сохраняются сразу: пользователь работает
   * с профилями, а не с черновиком раскладки.
   *
   * Панель списка рисуется в `position: fixed` и позиционируется по
   * измеренному якорю: рабочий стол прокручивается (`overflow-y: auto`),
   * поэтому абсолютное позиционирование внутри него обрезалось бы.
   */

  import { t } from '$lib/i18n';
  import { placePanel, type PanelPlacement } from '$lib/ui/anchor';
  import {
    createProfile,
    currentProfile,
    currentState,
    dashboardState,
    deleteProfile,
    renameProfile,
    selectProfile,
  } from '$lib/stores/dashboard.svelte';
  import { MAX_PROFILES, profileName } from '$lib/dashboard/layout';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  let open = $state(false);
  let mode = $state<'list' | 'create' | 'rename'>('list');
  let draftName = $state('');
  let renameId = $state<string | null>(null);
  let pendingDelete = $state<string | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);
  let buttonEl = $state<HTMLButtonElement | null>(null);
  let popEl = $state<HTMLDivElement | null>(null);
  let placement = $state<PanelPlacement>({
    top: 0,
    left: 0,
    width: 280,
    placement: 'below',
  });

  const menuStyle = $derived(
    `top: ${placement.top}px; left: ${placement.left}px; width: ${placement.width}px;`,
  );

  // Поле имени должно получать фокус сразу: иначе режим переименования
  // выглядит как «ничего не произошло».
  $effect(() => {
    if (mode !== 'list') nameInput?.focus();
  });

  // Пересчёт позиции после отрисовки панели, при прокрутке, ресайзе и
  // изменении её размеров: панель не должна уезжать от кнопки.
  $effect(() => {
    if (!open) return;

    const reposition = () => updatePlacement();
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
      }
    };
    const observer = new ResizeObserver(reposition);
    const frame = requestAnimationFrame(reposition);

    if (popEl) observer.observe(popEl);
    window.addEventListener('scroll', reposition, true);
    window.addEventListener('resize', reposition);
    window.addEventListener('keydown', onKeydown);

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener('scroll', reposition, true);
      window.removeEventListener('resize', reposition);
      window.removeEventListener('keydown', onKeydown);
    };
  });

  const profiles = $derived(currentState().profiles);
  const active = $derived(currentProfile());
  const atLimit = $derived(profiles.length >= MAX_PROFILES);
  const displayName = $derived(
    active ? profileName(active, t('dashboard.profile.default')) : t('dashboard.profile.default'),
  );

  function updatePlacement(): void {
    if (!buttonEl || typeof window === 'undefined') return;

    const anchor = buttonEl.getBoundingClientRect();
    const workspace = buttonEl.closest('.workspace__content');
    const boundary = workspace?.getBoundingClientRect();
    const next = placePanel(
      anchor,
      {
        width: popEl?.offsetWidth || 280,
        height: popEl?.offsetHeight || 320,
      },
      { width: window.innerWidth, height: window.innerHeight },
      boundary ? { left: boundary.left, right: boundary.right } : undefined,
    );

    if (
      next.top !== placement.top ||
      next.left !== placement.left ||
      next.width !== placement.width ||
      next.placement !== placement.placement
    ) {
      placement = next;
    }
  }

  function toggle(): void {
    if (open) {
      close();
      return;
    }
    open = true;
  }

  function close(): void {
    open = false;
    resetForm();
  }

  function resetForm(): void {
    mode = 'list';
    draftName = '';
    renameId = null;
  }

  function choose(profileId: string): void {
    selectProfile(profileId);
    close();
  }

  function startCreate(): void {
    mode = 'create';
    draftName = '';
  }

  function startRename(profileId: string, current: string): void {
    mode = 'rename';
    renameId = profileId;
    draftName = current;
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (mode === 'create') {
      if (createProfile(draftName)) {
        close();
      }
      return;
    }
    if (mode === 'rename' && renameId) {
      if (renameProfile(renameId, draftName)) {
        mode = 'list';
        draftName = '';
        renameId = null;
      }
    }
  }

  function askDelete(profileId: string): void {
    pendingDelete = profileId;
  }

  function confirmDelete(): void {
    if (!pendingDelete) return;
    if (deleteProfile(pendingDelete)) {
      pendingDelete = null;
      close();
      return;
    }
    pendingDelete = null;
  }

  const deleteEntry = $derived(profiles.find((profile) => profile.id === pendingDelete));
  const deleteName = $derived(
    deleteEntry ? profileName(deleteEntry, t('dashboard.profile.default')) : '',
  );
</script>

<div class="pp-profile">
  <button
    bind:this={buttonEl}
    type="button"
    class="pp-profile__button"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-label={t('dashboard.profile.label')}
    onclick={toggle}
    disabled={dashboardState.saving}
  >
    <span class="pp-label">{t('dashboard.profile.label')}</span>
    <span class="pp-profile__name">{displayName}</span>
    <span class="pp-profile__chevron" aria-hidden="true">▾</span>
  </button>

  {#if open}
    <button
      type="button"
      class="backdrop"
      aria-label={t('dashboard.library.close')}
      tabindex="-1"
      onclick={() => close()}
    ></button>

    <div
      bind:this={popEl}
      class="pp-profile__pop"
      data-placement={placement.placement}
      style={menuStyle}
      role="listbox"
      aria-label={t('dashboard.profile.label')}
    >
      {#if mode === 'list'}
        {#each profiles as profile (profile.id)}
          <div class="pp-profile__item" class:is-active={profile.id === active?.id}>
            <button
              type="button"
              class="pp-profile__item-name"
              role="option"
              aria-selected={profile.id === active?.id}
              onclick={() => choose(profile.id)}
            >
              {profileName(profile, t('dashboard.profile.default'))}
            </button>
            <span class="pp-profile__actions">
              <button
                type="button"
                class="pp-profile__icon"
                title={t('dashboard.profile.rename')}
                aria-label={t('dashboard.profile.rename')}
                onclick={() =>
                  startRename(profile.id, profileName(profile, t('dashboard.profile.default')))
                }
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M4 20h4L20 8l-4-4L4 16v4z M14 6l4 4" />
                </svg>
              </button>
              <button
                type="button"
                class="pp-profile__icon pp-profile__icon--danger"
                title={t('dashboard.profile.delete')}
                aria-label={t('dashboard.profile.delete')}
                disabled={profiles.length <= 1}
                onclick={() => askDelete(profile.id)}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M5 5l14 14 M19 5L5 19" />
                </svg>
              </button>
            </span>
          </div>
        {/each}

        <div class="pp-profile__foot">
          <button
            type="button"
            class="pp-profile__item"
            disabled={atLimit}
            onclick={startCreate}
          >
            <span class="pp-profile__item-name">+ {t('dashboard.profile.create')}</span>
          </button>
        </div>

        {#if atLimit}
          <p class="pp-profile__note">{t('dashboard.profile.limit', { max: MAX_PROFILES })}</p>
        {/if}
      {:else}
        <form class="form" onsubmit={submit}>
          <span class="pp-label">
            {mode === 'create' ? t('dashboard.profile.create') : t('dashboard.profile.rename')}
          </span>
          <input
            class="pp-profile__input"
            bind:this={nameInput}
            bind:value={draftName}
            maxlength={40}
            placeholder={t('dashboard.profile.namePlaceholder')}
            aria-label={t('dashboard.profile.name')}
          />
          <div class="pp-profile__foot">
            <Button onclick={resetForm}>{t('common.cancel')}</Button>
            <Button type="submit" variant="solid">
              {mode === 'create'
                ? t('dashboard.profile.createAction')
                : t('dashboard.profile.rename')}
            </Button>
          </div>
        </form>
      {/if}
    </div>
  {/if}
</div>

{#if pendingDelete}
  <ConfirmDialog
    title={t('dashboard.profile.deleteTitle')}
    message={t('dashboard.profile.deleteHint', { name: deleteName })}
    confirmLabel={t('dashboard.profile.delete')}
    onconfirm={confirmDelete}
    oncancel={() => (pendingDelete = null)}
  />
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    cursor: default;
  }

  .pp-profile__pop {
    position: fixed;
    z-index: 61;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    padding: var(--pp-space-2);
  }

  .pp-profile__actions {
    display: flex;
    gap: 2px;
  }

  .pp-profile__icon:disabled {
    opacity: 0.3;
    cursor: not-allowed;
  }

  .pp-profile__chevron {
    font-size: 10px;
    transition: transform var(--pp-motion-fast) var(--pp-ease);
  }

  .pp-profile__button[aria-expanded='true'] .pp-profile__chevron {
    transform: rotate(180deg);
  }
</style>
