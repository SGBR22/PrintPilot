export type PrinterConnection =
  | { type: 'local'; address: string }
  | { type: 'cloud'; account_id: string };

export interface Printer {
  id: string;
  name: string;
  serial: string;
  model: string | null;
  connection: PrinterConnection;
}

export interface PrinterInput extends Omit<Printer, 'id'> {
  access_code?: string;
  tls_pin?: string;
}

export interface PrinterSnapshot {
  printer: Printer;
  connection: 'connecting' | 'connected' | 'disconnected' | 'authentication_required';
  stale: boolean;
  received_at: string | null;
  telemetry: {
    state: string | null;
    job: string | null;
    progress_percent: number | null;
    remaining_minutes: number | null;
    current_layer: number | null;
    total_layers: number | null;
    nozzle_celsius: number | null;
    nozzle_target_celsius: number | null;
    bed_celsius: number | null;
    bed_target_celsius: number | null;
    chamber_celsius: number | null;
    speed_percent: number | null;
    part_fan_level: number | null;
    auxiliary_fan_level: number | null;
    chamber_fan_level: number | null;
    print_error: number | null;
    hms_codes: number[] | null;
  };
}

export type CloudInput =
  | { step: 'login'; account: string; password: string; china: boolean }
  | { step: 'verify'; challenge: string; code: string };

export type CloudDevice = Pick<Printer, 'name' | 'model' | 'serial'>;
export type CloudResult =
  | { status: 'verify'; challenge: string; method: 'totp' | 'email' | 'sms' }
  | { status: 'ready'; account_id: string; devices: CloudDevice[] };
