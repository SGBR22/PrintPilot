import { describe, expect, it, vi } from 'vitest';

import { withViewTransition } from './router.svelte';

function fakeDoc(motion: string, start?: (cb: () => void) => void): Document {
  return {
    documentElement: { dataset: { motion } },
    startViewTransition: start,
  } as unknown as Document;
}

describe('withViewTransition', () => {
  it('uses View Transitions when motion is full', () => {
    const start = vi.fn((cb: () => void) => cb());
    const update = vi.fn();
    withViewTransition(update, fakeDoc('full', start));
    expect(start).toHaveBeenCalledOnce();
    expect(update).toHaveBeenCalledOnce();
  });

  it('updates directly when motion is reduced', () => {
    const start = vi.fn();
    const update = vi.fn();
    withViewTransition(update, fakeDoc('reduced', start));
    expect(start).not.toHaveBeenCalled();
    expect(update).toHaveBeenCalledOnce();
  });

  it('updates directly without the API', () => {
    const update = vi.fn();
    withViewTransition(update, fakeDoc('full'));
    expect(update).toHaveBeenCalledOnce();
  });
});
