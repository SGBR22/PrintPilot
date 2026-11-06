/** Shared API boundary: errors must never become a successful local save. */
export async function apiJson(url, options = {}) {
  const response = await fetch(url, { signal: AbortSignal.timeout(15000), ...options });
  if (!response.ok) {
    let detail = `HTTP ${response.status}`;
    try {
      const body = await response.json();
      detail = Array.isArray(body.detail) ? body.detail.map(item => item.msg).join('; ') : body.detail || detail;
    } catch (_) { /* Non-JSON errors still have an HTTP status. */ }
    throw new Error(detail);
  }
  return response.status === 204 ? null : response.json();
}

export function jsonRequest(method, body) {
  return { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) };
}

export function escapeHtml(value) {
  return String(value ?? '').replace(/[&<>"']/g, character => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
  }[character]));
}

export function safeColor(value) {
  return /^#[\da-f]{6}$/i.test(value || '') ? value : '#8b8b95';
}

export function safeImage(value) {
  return /^data:image\/(png|jpeg|webp);base64,[a-z\d+/=\s]+$/i.test(value || '') ? value.replace(/\s/g, '') : '';
}

const pending = new Set();
export async function mutation(key, operation) {
  if (pending.has(key)) return;
  pending.add(key);
  try { return await operation(); } finally { pending.delete(key); }
}

export const workshopPreferences={currency:'RUB'};
export const currencySymbol=()=>({RUB:'₽',USD:'$',EUR:'€'}[workshopPreferences.currency]||workshopPreferences.currency);
