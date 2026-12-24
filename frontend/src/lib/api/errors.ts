/** Ошибки обмена с ядром и их представление для пользователя. */

import { t } from '$lib/i18n';
import type { TranslationKey } from '$lib/i18n';

export type ApiErrorCode =
  | 'unauthorized'
  | 'validation_error'
  | 'not_found'
  | 'internal'
  | 'network'
  | 'timeout'
  | 'printer_duplicate'
  | 'printer_authentication'
  | 'printer_tls'
  | 'printer_network'
  | 'printer_timeout'
  | 'printer_vault'
  | 'printer_unsupported'
  | 'printer_busy'
  | 'printer_camera_offline'
  | 'printer_camera_code'
  | 'printer_camera_trust'
  | 'ams_unavailable'
  | 'conflict'
  | 'mobile_disabled'
  | 'mobile_code'
  | 'mobile_declined'
  | 'certificate'
  | 'protocol'
  | 'not_paired'
  | 'bad_invite'
  | 'device';

/** Ошибка запроса к ядру с машинным кодом. */
export class ApiError extends Error {
  readonly code: ApiErrorCode;
  readonly status: number;

  constructor(code: ApiErrorCode, message: string, status = 0) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
  }
}

/** Приводит код из ответа ядра к известному значению. */
export function normaliseCode(code: string | undefined, status: number): ApiErrorCode {
  if (code && code in MESSAGE_KEYS) {
    return code as ApiErrorCode;
  }
  if (status === 401) return 'unauthorized';
  if (status === 422) return 'validation_error';
  if (status === 404) return 'not_found';
  return 'internal';
}

/** Создаёт `ApiError` из неуспешного HTTP-ответа. */
export function errorFromResponse(
  status: number,
  code: string | undefined,
  message: string | undefined,
): ApiError {
  const normalised = normaliseCode(code, status);
  return new ApiError(normalised, message ?? `HTTP ${status}`, status);
}

/** Проверка типа. */
export function isApiError(value: unknown): value is ApiError {
  return value instanceof ApiError;
}

const MESSAGE_KEYS: Record<ApiErrorCode, TranslationKey> = {
  unauthorized: 'error.unauthorized',
  validation_error: 'error.validation',
  not_found: 'error.notFound',
  internal: 'error.internal',
  network: 'error.network',
  timeout: 'error.timeout',
  printer_duplicate: 'printers.error_duplicate',
  printer_authentication: 'printers.error_authentication',
  printer_tls: 'printers.error_tls',
  printer_network: 'printers.error_network',
  printer_timeout: 'printers.error_timeout',
  printer_vault: 'printers.error_vault',
  printer_unsupported: 'printers.error_unsupported',
  printer_busy: 'printers.error_busy',
  printer_camera_offline: 'printers.camera_offline',
  printer_camera_code: 'printers.camera_code',
  printer_camera_trust: 'printers.camera_trust_required',
  ams_unavailable: 'amsImport.unavailable',
  conflict: 'error.conflict',
  mobile_disabled: 'mobile.error.disabled',
  mobile_code: 'mobile.error.code',
  mobile_declined: 'mobile.error.declined',
  certificate: 'mobile.error.certificate',
  protocol: 'mobile.error.protocol',
  not_paired: 'mobile.error.not_paired',
  bad_invite: 'mobile.error.bad_invite',
  device: 'mobile.error.device',
};

/** Ключ локализации для ошибки. */
export function errorMessageKey(error: unknown): TranslationKey {
  return isApiError(error) ? MESSAGE_KEYS[error.code] : 'error.internal';
}

/** Готовая строка для интерфейса. */
export function errorMessage(error: unknown): string {
  return t(errorMessageKey(error));
}
