<script lang="ts">
  /** «Что купить»: недостающее из всех проектов в работе. */
  import { labHref } from '$app/router';
  import type { ShoppingItem } from '$lib/api/client';
  import { getProjects, getShopping, saveProject } from '$lib/api/client';
  import { errorMessage, isApiError } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import { revision } from '$lib/stores/changes.svelte';
  import Button from '$lib/ui/Button.svelte';

  import ShopLink from './ShopLink.svelte';
  import { errorText, savesDone, toInput } from './model';
  import { buyParts, shoppingText, toBuy } from './plan';

  let items = $state<ShoppingItem[] | null>(null);
  let busy = $state(false);
  let copied = $state(false);
  let error = $state<string | null>(null);
  let loadError = $state<string | null>(null);

  let request = 0;

  async function load(): Promise<void> {
    const mine = ++request;
    try {
      await savesDone();
      const next = await getShopping();
      if (mine !== request) return;
      items = next;
      loadError = null;
    } catch (cause) {
      if (mine === request) loadError = errorText(cause);
    }
  }

  $effect(() => {
    void revision('lab');
    void load();
  });

  async function buy(item: ShoppingItem): Promise<void> {
    busy = true;
    error = null;
    try {
      const projects = await getProjects();
      for (const id of new Set(item.projects.map((project) => project.id))) {
        const project = projects.find((candidate) => candidate.id === id);
        if (project) await saveProject(toInput(buyParts(project, item)), id, project.updated_at);
      }
    } catch (cause) {
      error = isApiError(cause) && cause.code === 'conflict' ? errorMessage(cause) : errorText(cause);
    }
    await load();
    busy = false;
  }

  async function copy(): Promise<void> {
    error = null;
    try {
      await navigator.clipboard.writeText(shoppingText(items ?? []));
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch {
      error = t('lab.shopping.copyFailed');
    }
  }
</script>

{#if error ?? loadError}<p class="lab-error" role="alert">{error ?? loadError}</p>{/if}
{#if items && items.length === 0}
  <p class="lab-hint">{t('lab.shopping.empty')}</p>
{:else if items}
  <section class="lab-panel" aria-labelledby="lab-shopping">
    <div class="lab-panel__head">
      <h2 id="lab-shopping">{t('lab.tab.shopping')}</h2>
      <Button onclick={() => void copy()}><span aria-live="polite">{t(copied ? 'lab.shopping.copied' : 'lab.shopping.copy')}</span></Button>
    </div>
    <ul>
      {#each items as item (`${item.name}\n${item.note}`.toLowerCase())}
        <li>
          <div>
            <p class="name">{toBuy(item)}</p>
            {#if item.note}<p class="lab-hint">{item.note}</p>{/if}
            <p class="links">
              {#each item.projects as project, index (index)}
                <a class="lab-link" href={labHref(project.id)}>{project.name}{item.projects.length > 1 ? ` × ${project.qty}` : ''}</a>
              {/each}
              {#if item.url}<ShopLink url={item.url} />{/if}
            </p>
          </div>
          <Button disabled={busy} onclick={() => void buy(item)}>{t('lab.shopping.bought')}</Button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--pp-space-3);
    padding: var(--pp-space-3) 0;
    border-top: 1px solid var(--pp-line);
  }

  .name {
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
  }
</style>
