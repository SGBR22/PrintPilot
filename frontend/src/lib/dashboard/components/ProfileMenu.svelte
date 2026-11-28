<script lang="ts">
  /**
   * Переключатель профилей рабочего пространства.
   *
   * Профиль — это именованный набор виджетов. Переключение, создание,
   * переименование и удаление сохраняются сразу: пользователь работает
   * с профилями, а не с черновиком раскладки.
   */

  import { t } from '$lib/i18n';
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

  // Поле имени должно получать фокус сразу: иначе режим переименования
  // выглядит как «ничего не произошло».
  $effect(() => {
    if (mode !== 'list') nameInput?.focus();
  });

  const profiles = $derived(currentState().profiles);
  const active = $derived(currentProfile());
  const atLimit = $derived(profiles.length >= MAX_PROFILES);
  const displayName = $derived(
    active ? profileName(active, t('dashboard.profile.default')) : t('dashboard.profile.default'),
  );

  function toggle(): void {
    open = !open;
    if (!open) resetForm();
  }

  function resetForm(): void {
    mode = 'list';
    draftName = '';
    renameId = null;
  }

  function choose(profileId: string): void {
    selectProfile(profileId);
    open = false;
    resetForm();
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
        open = false;
        resetForm();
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
      // Удаление завершено — меню больше не нужно.
      open = false;
      resetForm();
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
    <span aria-hidden="true">▾</span>
  </button>

  {#if open}
    <button
      type="button"
      class="backdrop"
      aria-label={t('dashboard.library.close')}
      onclick={() => {
        open = false;
        resetForm();
      }}
    ></button>

    <div class="pp-profile__pop" role="listbox" aria-label={t('dashboard.profile.label')}>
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
    z-index: 45;
    cursor: default;
  }

  .pp-profile__pop {
    z-index: 50;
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
</style>
