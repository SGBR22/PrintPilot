<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { getLocale, t } from '$lib/i18n';

  import { COMMAND_VERIFICATION_FAILED, connectionLabel, printerAddress, stateLabel } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();
  const printer = $derived(snapshot.printer);

  const reported = $derived(
    snapshot.received_at
      ? new Date(snapshot.received_at).toLocaleString(getLocale())
      : '—',
  );

  const errors = $derived(
    [snapshot.telemetry.print_error, ...(snapshot.telemetry.hms_codes ?? [])]
      .filter((value): value is number => typeof value === 'number' && value !== 0)
      .map((value) =>
        value === COMMAND_VERIFICATION_FAILED
          ? `0x${value.toString(16)} (${t('printers.error_command_verification')})`
          : `0x${value.toString(16)}`,
      )
      .join(', '),
  );
</script>

<dl class="info">
  <div><dt>{t('printers.name')}</dt><dd>{printer.name}</dd></div>
  <div><dt>{t('printers.model')}</dt><dd>{printer.model ?? connectionLabel(snapshot)}</dd></div>
  <div><dt>{t('printers.serial')}</dt><dd>{printer.serial}</dd></div>
  <div><dt>{t('printers.protocol')}</dt><dd>{connectionLabel(snapshot)}</dd></div>
  <div><dt>{t('printers.address')}</dt><dd>{printerAddress(snapshot)}</dd></div>
  <div><dt>{t('printers.state')}</dt><dd>{stateLabel(snapshot.telemetry.state)}</dd></div>
  <div><dt>{t('printers.last_report')}</dt><dd>{reported}</dd></div>
  <div><dt>{t('printers.errors')}</dt><dd>{errors || '—'}</dd></div>
</dl>

<style>
  .info {
    display: grid;
    margin: 0;
    height: 100%;
    align-content: start;
    font-size: var(--pp-text-small);
  }

  .info div {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
    gap: var(--pp-space-2);
    border-bottom: 1px solid var(--pp-line);
    align-items: center;
    padding-block: 4px 3px;
  }

  dt {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    overflow-wrap: anywhere;
  }

  dd {
    margin: 0;
    font-family: var(--pp-font-data);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
