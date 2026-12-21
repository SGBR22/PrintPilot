<script lang="ts">
  /** Кнопки «Разрешить» и «Отклонить» на всех экранах, кроме самого чата. */
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import type { Card } from './Assistant.svelte';
  import { chat, decide } from './Assistant.svelte';

  const cards = $derived(
    chat.messages
      .flatMap((message) => message.cards ?? [])
      .filter((card) => card.state === 'waiting' || card.state === 'running'),
  );
  let result = $state<{ text: string; failed: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(timer));

  async function answer(card: Card, approve: boolean): Promise<void> {
    await decide(card, approve);
    result = { text: card.result ?? '', failed: card.state === 'failed' };
    clearTimeout(timer);
    timer = setTimeout(() => (result = null), 6000);
  }
</script>

{#if cards.length > 0 || result}
  <aside class="pending" aria-label={t('assistant.pending')} aria-live="polite">
    {#each cards as card (card.id)}
      <div class="item">
        <span class="pp-muted">{t('assistant.pending')}</span>
        <strong>{card.summary}</strong>
        <div class="buttons">
          <Button variant="solid" disabled={card.state === 'running'} onclick={() => answer(card, true)}>
            {t('assistant.allow')}
          </Button>
          <Button disabled={card.state === 'running'} onclick={() => answer(card, false)}>
            {t('assistant.deny')}
          </Button>
        </div>
      </div>
    {/each}
    {#if result}<p class="item" class:is-failed={result.failed}>{result.text}</p>{/if}
  </aside>
{/if}

<style>
  .pending {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 60;
    display: grid;
    gap: 10px;
    width: min(360px, calc(100vw - 48px));
  }

  .item {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 14px 16px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-opaque, var(--pp-surface));
    box-shadow: var(--pp-shadow-hover);
    color: var(--pp-ink);
    font-size: 0.9rem;
    overflow-wrap: anywhere;
    animation: rise 320ms var(--pp-ease-out) both;
  }

  .item.is-failed {
    border-color: var(--pp-danger);
    color: var(--pp-danger);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(14px);
    }
  }
</style>
