<script lang="ts">
  /** К какому проекту лаборатории относится печать. */
  import { labHref } from '$app/router';
  import type { LabProject, PrintJob } from '$lib/api/client';
  import { getPrintInbox, getProjects, setPrint } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import { plateName } from '$lib/lab/plan';
  import { revision } from '$lib/stores/changes.svelte';
  import Button from '$lib/ui/Button.svelte';

  let { job }: { job: PrintJob } = $props();

  /** `undefined` — ещё не знаем: не предлагаем привязать уже привязанное. */
  let project = $state<{ id: string; name: string } | null | undefined>(undefined);
  /** Версия решения. */
  let base: string | undefined;
  let choices = $state<LabProject[] | null>(null);
  /** «проект/пластина». */
  let target = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function load(): Promise<void> {
    try {
      const { projects, ask } = await getPrintInbox();
      project = projects[job.id] ?? null;
      base = projects[job.id]?.updated_at ?? ask.find((entry) => entry.job.id === job.id)?.updated_at;
    } catch {
      // Без ответа ядра паспорт печати остаётся полезным и сам по себе.
    }
  }

  $effect(() => {
    void revision('lab');
    void load();
  });

  async function run(work: () => Promise<void>): Promise<void> {
    busy = true;
    error = null;
    try {
      await work();
    } catch (cause) {
      error = errorMessage(cause);
    }
    busy = false;
  }

  const choose = () =>
    run(async () => {
      choices = (await getProjects()).filter(({ status, plan }) => status !== 'archived' && plan.plates.length > 0);
    });

  const decide = (project_id: string | null, plate_id: string | null) =>
    run(async () => {
      try {
        await setPrint(job.id, { project_id, plate_id, good: null }, base);
        choices = null;
      } finally {
        await load();
      }
    });
</script>

{#if project !== undefined}
  <div class="lab-row">
    {#if project}
      <span>{t('lab.field.project')}: <a class="lab-link" href={labHref(project.id)}>{project.name}</a></span>
      <Button disabled={busy} onclick={() => void decide(null, null)}>{t('lab.print.unlink')}</Button>
    {:else if !choices}
      <Button disabled={busy} onclick={() => void choose()}>{t('lab.print.linkTo')}</Button>
    {:else if choices.length === 0}
      <p class="lab-hint">{t('lab.print.linkTo.none')}</p>
    {:else}
      <select
        class="lab-input"
        aria-label={t('lab.print.linkTo')}
        bind:value={target}
      >
        <option value={null}>{t('lab.print.pickPlate')}</option>
        {#each choices as { id, name, plan } (id)}
          <optgroup label={name}>
            {#each plan.plates as plate (plate.id)}<option value={`${id}/${plate.id}`}>{plateName(plate)}</option>{/each}
          </optgroup>
        {/each}
      </select>
      <Button
        disabled={busy || !target}
        onclick={() => {
          const [project_id, plate_id] = (target ?? '').split('/');
          if (project_id && plate_id) void decide(project_id, plate_id);
        }}>{t('lab.print.link')}</Button
      >
      <Button onclick={() => (choices = null)}>{t('lab.cancel')}</Button>
    {/if}
  </div>
  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
{/if}
