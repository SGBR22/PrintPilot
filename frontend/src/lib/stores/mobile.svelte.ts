/** Доступ с телефона: состояние сервера и телефоны, ждущие подтверждения. */
import { type MobileView, getMobile } from '$lib/api/client';
import { errorMessage } from '$lib/api/errors';

export const mobileState = $state({ view: null as MobileView | null, error: null as string | null });

export async function loadMobile(): Promise<void> {
  try {
    mobileState.view = await getMobile();
    mobileState.error = null;
  } catch (cause) {
    mobileState.error = errorMessage(cause);
  }
}
