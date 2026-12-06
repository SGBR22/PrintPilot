import { beforeEach, describe, expect, it, vi } from 'vitest';

const setDecorations = vi.fn(async (_value: boolean) => {});
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ setDecorations }) }));

import { applyFrame, frameState } from './frame.svelte';

describe('applyFrame', () => {
  beforeEach(() => {
    setDecorations.mockClear();
    setDecorations.mockImplementation(async () => {});
    frameState.custom = false;
  });

  it('outside the desktop shell does nothing', async () => {
    vi.stubGlobal('window', {});
    await applyFrame('glass');
    expect(setDecorations).not.toHaveBeenCalled();
    expect(frameState.custom).toBe(false);
  });

  it('hides system frame only for glass', async () => {
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    await applyFrame('glass');
    expect(setDecorations).toHaveBeenLastCalledWith(false);
    expect(frameState.custom).toBe(true);
    await applyFrame('atlas');
    expect(setDecorations).toHaveBeenLastCalledWith(true);
    expect(frameState.custom).toBe(false);
  });

  it('keeps system frame when the call fails', async () => {
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    setDecorations.mockImplementationOnce(async () => {
      throw new Error('denied');
    });
    await applyFrame('glass');
    expect(frameState.custom).toBe(false);
    expect(setDecorations).toHaveBeenLastCalledWith(true);
  });
});
