# Slicer Integration & Automated Spool Accounting Report — PrintPilot Studio v0.4.2

## 1. Executive Summary & Objective

The slicer integration engine in PrintPilot Studio v0.4.2 provides end-to-end automation between slicer metadata (Bambu Studio, OrcaSlicer, PrusaSlicer) and Spool Vault physical inventory:
1. **Multi-plate 3MF & G-code metadata parsing**: Reads `Metadata/slice_info.xml`, plate configuration, layer heights, and multi-material tool changes.
2. **Elimination of silent 0g fallbacks**: Introduces explicit `consumption_unknown: bool` flag and user warnings when files lack filament metrics.
3. **AMS-to-Spool correlation**: Automated matching of slicer color slots with physical warehouse spools by slot tag, exact material + hex color, or material fallback.
4. **Idempotent spool deduction**: Guaranteed exactly-once deduction preventing duplicate inventory subtractions on retries or page reloads.
5. **Partial consumption accounting**: Automatically scales deducted filament grams and printer run hours proportionally when a print is aborted or cancelled at partial progress.

---

## 2. Architecture & Data Flow

```
+-------------------------------------------------------------+
|              Slicer Export (.3mf / .gcode)                  |
|  - Bambu Studio 01.09+ / OrcaSlicer 2.1+ / PrusaSlicer 2.8+  |
|  - Contains plate metadata, filament types, weights, colors |
+------------------------------+------------------------------+
                               |
                               v
+-------------------------------------------------------------+
|       Fast3MFParser / FastGCodeParser (slicer_parser.py)    |
|  - Zip bomb protection (size & ratio bounds)                |
|  - Extracts per-filament grams, meters, tool indices, colors|
|  - Flags consumption_unknown if total grams == 0            |
+------------------------------+------------------------------+
                               |
                               v
+-------------------------------------------------------------+
|             PrintAutomationService (print_automation.py)    |
|  - auto_map_ams_filaments: links live AMS trays to spools   |
|  - match_ams_slot_to_spool: color distance & tag matching   |
|  - record_completed_print_job: concurrency-safe deduction   |
|  - Idempotency guard: prevents double deduction             |
|  - Partial deduction: (total_grams * progress_percent / 100)|
+-------------------------------------------------------------+
                               |
                               v
+-------------------------------------------------------------+
|           Database Persistence (SQLite in WAL Mode)         |
|  - PrintJob created with status, duration, and notes        |
|  - Spool remaining weight updated atomically                |
|  - StockMovement audit record appended                      |
|  - Printer total hours incremented                          |
+-------------------------------------------------------------+
```

---

## 3. Key Capabilities & Logic

### 3.1. Zero-G Fallback Elimination (`consumption_unknown`)
Previously, files lacking filament weight metadata could silently default to 0g without notifying the user, creating discrepancy in physical inventory.
- `SlicerPreflightResult` now incorporates `consumption_unknown: bool = False` and `warnings: List[str]`.
- If `total_filament_grams == 0.0` and `total_filament_meters == 0.0`, `consumption_unknown` is set to `True`.
- The user interface highlights an amber warning banner:
  > **Внимание:** Слайсер не указал расход пластика (0 г). Укажите фактический вес вручную перед запуском списания.
- 1-click automatic deduction is blocked until weights are validated.

### 3.2. Automated AMS-to-Spool Allocation
When multi-material models are analyzed, each filament slot is linked to warehouse stock via a 4-tier cascade:
1. **Physical Location Tag**: Matches spool `location` containing slot name (e.g. `A1`, `AMS Slot 1`).
2. **Exact Match**: Exact match on uppercase material (e.g. `PETG`) and normalized 6-digit hex color (`#00ae42`).
3. **Color Proximity**: Euclidean distance calculation in RGB space for visually matching shades of the same polymer.
4. **Material Fallback**: Selects the active spool of the same material having the highest remaining weight.

### 3.3. Idempotent Spool Deduction & Replay Protection
- Every job deduction creates an idempotency token (`job_{printer_id}_{model_name}_{timestamp}` or custom hash).
- Before applying weight deductions, `PrintAutomationService` queries `PrintJob.notes` for the token.
- If the token exists, the method returns the existing job record without altering spool weights or creating duplicate stock movements.

### 3.4. Cancelled & Failed Print Partial Deduction
3D prints frequently fail or are manually aborted mid-print (spaghetti detection, warping, runout).
- When `progress_percent` is less than 100%, the consumption factor is applied:
  $$\text{consumed\_grams} = \text{round}\left(\text{planned\_grams} \times \frac{\text{progress}}{100}, 2\right)$$
  $$\text{machine\_hours} = \text{round}\left(\text{total\_hours} \times \frac{\text{progress}}{100}, 2\right)$$
- Physical spools are deducted only for the plastic actually extruded.
- The printer's maintenance counter advances only by the actual runtime.

---

## 4. Verification Evidence

All tests pass 100%:
- `tests/test_slicer_bambu_orca.py`:
  - `test_consumption_unknown_flag_on_zero_grams`: PASS (warns on 0g/0m).
  - `test_valid_consumption_flag_false`: PASS (handles standard Orca/Bambu exports).
  - `test_bambu_3mf_plate_and_slice_info_parsing`: PASS (parses multi-material 3MF).
  - `test_match_ams_slot_to_spool_matching_criteria`: PASS (tests 4-tier matching).
  - `test_record_completed_print_job_idempotency`: PASS (prevents double deduction).
  - `test_partial_deduction_on_cancelled_print`: PASS (verifies exact 40% proportional deduction).
- Frontend preflight integration in `src/print_pilot/static/js/print_ops.js` tested with Playwright/CDP and unit tests.
