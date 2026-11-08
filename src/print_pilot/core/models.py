from datetime import datetime, timezone
import math
from typing import Optional, List, Literal
from sqlmodel import Field, SQLModel
from sqlalchemy import CheckConstraint, Index, UniqueConstraint, text
from pydantic import field_validator, model_validator, ConfigDict
import re


def utc_now() -> datetime:
    return datetime.now(timezone.utc)



class ValidatedInput(SQLModel):
    model_config = ConfigDict(allow_inf_nan=False, str_strip_whitespace=True)

    @model_validator(mode="after")
    def validate_values(self):
        positive = {"diameter", "nozzle_diameter", "weight_netto", "interval_hours", "interval_days"}
        nonnegative = {"spool_tare", "weight_remaining", "cost_per_kg", "total_print_hours",
                       "last_performed_hours", "nozzle_temp_min", "nozzle_temp_max", "bed_temp",
                       "dry_temp", "dry_hours", "machine_hourly_rate", "power_watts", "electricity_per_kwh"}
        required = {"brand", "material", "color_name", "name", "model", "task_type", "job_name"}
        for name, value in self.model_dump(exclude_unset=True).items():
            if value is None and name in (required | positive | nonnegative) and name not in {"notes", "location", "dry_temp", "dry_hours", "interval_hours", "interval_days", "last_performed_date", "last_performed_hours", "ip_address", "port", "api_key", "machine_hourly_rate", "power_watts", "performed_hours"}:
                raise ValueError(f"{name} cannot be null")
            if value is None:
                continue
            if name in positive and (not math.isfinite(value) or value <= 0):
                raise ValueError(f"{name} must be positive and finite")
            if name in nonnegative and (not math.isfinite(value) or value < 0):
                raise ValueError(f"{name} must be nonnegative and finite")
            if name in required and (not str(value).strip() or len(str(value)) > 250):
                raise ValueError(f"{name} must contain 1–250 characters")
        if getattr(self, "color_hex", None) and not re.fullmatch(r"#[0-9a-fA-F]{6}", self.color_hex):
            raise ValueError("color_hex must be #RRGGBB")
        if getattr(self, "port", None) is not None and not 1 <= self.port <= 65535:
            raise ValueError("port must be in 1–65535")
        if getattr(self, "ip_address", None) and not re.fullmatch(r"[a-zA-Z0-9_.:-]+", self.ip_address):
            raise ValueError("Use a hostname or IP without scheme, path or credentials")
        if hasattr(self, "connection_type") and self.connection_type is not None:
            self.connection_type = self.connection_type.lower()
            if self.connection_type == "standalone":
                self.connection_type = "offline"
            if self.connection_type not in {"offline", "moonraker", "octoprint", "bambu_local", "bambu_cloud", "bambu"}:
                raise ValueError("Unsupported connection_type")
        for field in ("last_performed_date", "last_seen"):
            date = getattr(self, field, None)
            if date is not None and date.tzinfo is None:
                setattr(self, field, date.replace(tzinfo=timezone.utc))
        low, high = getattr(self, "nozzle_temp_min", None), getattr(self, "nozzle_temp_max", None)
        if low is not None and high is not None and low > high:
            raise ValueError("Minimum nozzle temperature exceeds maximum")
        return self

class SpoolBase(SQLModel):
    brand: str
    series: Optional[str] = None
    material: str
    color_name: str
    color_hex: str = "#3b82f6"
    diameter: float = 1.75
    weight_netto: float = 1000.0
    spool_tare: float = 220.0
    weight_remaining: float = 1000.0
    cost_per_kg: float = 25.0
    nozzle_temp_min: int = 200
    nozzle_temp_max: int = 220
    bed_temp: int = 60
    dry_temp: Optional[int] = 50
    dry_hours: Optional[int] = 6
    location: Optional[str] = "Drybox 1"
    notes: Optional[str] = None


class Spool(SpoolBase, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)
    created_at: datetime = Field(default_factory=utc_now)
    is_archived: bool = Field(default=False)
    # Legacy manual stock remains valid without physical-spool records.
    physical_count: int = Field(default=0)


class PhysicalSpool(SQLModel, table=True):
    __table_args__ = (
        CheckConstraint("weight_netto > 0 AND weight_remaining >= 0"),
    )

    id: Optional[int] = Field(default=None, primary_key=True)
    spool_id: int = Field(foreign_key="spool.id", index=True)
    tag_uid: Optional[str] = Field(default=None, unique=True, index=True)
    weight_netto: float = Field(default=1000.0)
    weight_remaining: float = Field(default=1000.0)
    created_at: datetime = Field(default_factory=utc_now)
    is_archived: bool = Field(default=False, sa_column_kwargs={"server_default": text("0")})


class AmsSpoolBinding(SQLModel, table=True):
    __table_args__ = (
        Index("uq_ams_active_slot", "printer_id", "unit_id", "tray_id", unique=True,
              sqlite_where=text("is_active = 1")),
        Index("uq_ams_active_physical", "physical_spool_id", unique=True,
              sqlite_where=text("is_active = 1")),
    )

    id: Optional[int] = Field(default=None, primary_key=True)
    printer_id: int = Field(foreign_key="printer.id", index=True)
    physical_spool_id: int = Field(foreign_key="physicalspool.id", index=True)
    unit_id: int = Field(default=0)
    tray_id: int
    is_active: bool = Field(default=True)
    created_at: datetime = Field(default_factory=utc_now)


class AmsPendingSpool(SQLModel, table=True):
    __table_args__ = (
        UniqueConstraint("printer_id", "unit_id", "tray_id"),
        CheckConstraint("status IN ('pending', 'later', 'resolved', 'empty')"),
    )

    id: Optional[int] = Field(default=None, primary_key=True)
    printer_id: int = Field(foreign_key="printer.id", index=True)
    unit_id: int = Field(default=0)
    tray_id: int
    tray_json: str
    status: str = Field(default="pending")
    physical_spool_id: Optional[int] = Field(default=None, foreign_key="physicalspool.id")
    created_at: datetime = Field(default_factory=utc_now)


class AmsPrintRun(SQLModel, table=True):
    __table_args__ = (
        CheckConstraint("status IN ('running', 'pending', 'completed', 'cancelled', 'failed')"),
        Index("uq_ams_running_printer", "printer_id", unique=True,
              sqlite_where=text("status = 'running'")),
    )

    id: Optional[int] = Field(default=None, primary_key=True)
    run_key: str = Field(unique=True, index=True)
    printer_id: Optional[int] = Field(default=None, foreign_key="printer.id", ondelete="SET NULL", index=True)
    job_name: str
    started_at: datetime = Field(default_factory=utc_now)
    finished_at: Optional[datetime] = Field(default=None)
    confirmed_at: Optional[datetime] = Field(default=None)
    print_job_id: Optional[int] = Field(default=None, foreign_key="printjob.id", ondelete="SET NULL")
    status: str = Field(default="running")
    snapshots_json: str = Field(default="[]")
    allocations_json: str = Field(default="[]")
    pending_reason: Optional[str] = Field(default=None)


class SpoolCreate(SpoolBase, ValidatedInput):
    pass


class SpoolUpdate(ValidatedInput):
    brand: Optional[str] = None
    series: Optional[str] = None
    material: Optional[str] = None
    color_name: Optional[str] = None
    color_hex: Optional[str] = None
    diameter: Optional[float] = None
    weight_netto: Optional[float] = None
    spool_tare: Optional[float] = None
    weight_remaining: Optional[float] = None
    cost_per_kg: Optional[float] = None
    nozzle_temp_min: Optional[int] = None
    nozzle_temp_max: Optional[int] = None
    bed_temp: Optional[int] = None
    dry_temp: Optional[int] = None
    dry_hours: Optional[int] = None
    location: Optional[str] = None
    notes: Optional[str] = None


class PrinterBase(SQLModel):
    name: str
    model: str
    kinematics: str = "CoreXY"
    nozzle_diameter: float = 0.4
    nozzle_material: str = "Hardened Steel"
    total_print_hours: float = 0.0
    connection_type: str = Field(default="offline")  # 'offline', 'moonraker', 'octoprint', 'bambu_local', 'bambu_cloud'
    ip_address: Optional[str] = Field(default=None)
    port: Optional[int] = Field(default=None)
    api_key: Optional[str] = Field(default=None)
    serial_number: Optional[str] = Field(default=None)
    ams_data: Optional[str] = Field(default=None)
    cloud_user_id: Optional[str] = Field(default=None)
    cloud_region: Optional[str] = Field(default="global")
    machine_hourly_rate: Optional[float] = None
    power_watts: Optional[float] = None


class Printer(PrinterBase, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)
    created_at: datetime = Field(default_factory=utc_now)
    is_online: bool = Field(default=False)
    current_state: str = Field(default="offline")  # 'offline', 'standby', 'printing', 'paused', 'error'
    hotend_temp: Optional[float] = Field(default=None)
    target_hotend_temp: Optional[float] = Field(default=None)
    bed_temp: Optional[float] = Field(default=None)
    target_bed_temp: Optional[float] = Field(default=None)
    print_progress: Optional[float] = Field(default=None)  # 0.0 - 100.0
    current_job_name: Optional[str] = Field(default=None)
    last_seen: Optional[datetime] = Field(default=None)


class PrinterPublic(SQLModel):
    """Printer representation safe for API responses (never includes credentials)."""

    id: int
    name: str
    model: str
    kinematics: str
    nozzle_diameter: float
    nozzle_material: str
    total_print_hours: float
    connection_type: str
    ip_address: Optional[str] = None
    port: Optional[int] = None
    serial_number: Optional[str] = None
    ams_data: Optional[str] = None
    cloud_user_id: Optional[str] = None
    cloud_region: Optional[str] = "global"
    machine_hourly_rate: Optional[float] = None
    power_watts: Optional[float] = None
    created_at: datetime
    is_online: bool
    current_state: str
    hotend_temp: Optional[float] = None
    target_hotend_temp: Optional[float] = None
    bed_temp: Optional[float] = None
    target_bed_temp: Optional[float] = None
    print_progress: Optional[float] = None
    current_job_name: Optional[str] = None
    last_seen: Optional[datetime] = None


class PrinterCreate(PrinterBase, ValidatedInput):
    pass


class PrinterUpdate(ValidatedInput):
    name: Optional[str] = None
    model: Optional[str] = None
    kinematics: Optional[str] = None
    nozzle_diameter: Optional[float] = None
    nozzle_material: Optional[str] = None
    total_print_hours: Optional[float] = None
    connection_type: Optional[str] = None
    ip_address: Optional[str] = None
    port: Optional[int] = None
    api_key: Optional[str] = None
    serial_number: Optional[str] = None
    ams_data: Optional[str] = None
    cloud_user_id: Optional[str] = None
    cloud_region: Optional[str] = None
    machine_hourly_rate: Optional[float] = None
    power_watts: Optional[float] = None
    is_online: Optional[bool] = None
    current_state: Optional[str] = None
    hotend_temp: Optional[float] = None
    target_hotend_temp: Optional[float] = None
    bed_temp: Optional[float] = None
    target_bed_temp: Optional[float] = None
    print_progress: Optional[float] = None
    current_job_name: Optional[str] = None
    last_seen: Optional[datetime] = None


class NotificationSettings(SQLModel):
    telegram_enabled: bool = False
    telegram_bot_token: str = ""
    telegram_chat_id: str = ""
    webhook_enabled: bool = False
    webhook_url: str = ""
    notify_on_complete: bool = True
    notify_on_maint: bool = True
    notify_on_depleted: bool = True


class NotificationSettingsPublic(SQLModel):
    telegram_enabled: bool = False
    telegram_bot_token: str = ""
    telegram_chat_id: str = ""
    webhook_enabled: bool = False
    webhook_url: str = ""
    notify_on_complete: bool = True
    notify_on_maint: bool = True
    notify_on_depleted: bool = True


class MaintenanceTaskBase(SQLModel):
    printer_id: int = Field(foreign_key="printer.id")
    task_type: str  # rails_lube, belt_tension, nozzle_check, filter_change, silica_gel
    interval_hours: Optional[float] = None
    interval_days: Optional[int] = None
    last_performed_hours: float = 0.0
    last_performed_date: datetime = Field(default_factory=utc_now)
    status: str = "OK"  # OK, SOON, OVERDUE


class MaintenanceTask(MaintenanceTaskBase, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)


class MaintenanceTaskCreate(ValidatedInput):
    printer_id: int
    task_type: str
    interval_hours: Optional[float] = None
    interval_days: Optional[int] = None
    last_performed_hours: Optional[float] = None
    last_performed_date: Optional[datetime] = None

    @model_validator(mode="after")
    def validate_task_intervals(self):
        if self.interval_hours is None and self.interval_days is None:
            raise ValueError("At least one interval (hours or days) must be specified")
        return self


class MaintenanceTaskUpdate(ValidatedInput):
    task_type: Optional[str] = None
    interval_hours: Optional[float] = None
    interval_days: Optional[int] = None
    last_performed_hours: Optional[float] = None
    last_performed_date: Optional[datetime] = None
    status: Optional[str] = None


class SpoolAllocation(SQLModel):
    spool_id: Optional[int] = Field(default=None, gt=0)
    grams_used: float = Field(gt=0)
    slot_index: int = Field(default=0, ge=0)
    physical_spool_id: Optional[int] = Field(default=None, gt=0)
    unit_id: Optional[int] = Field(default=None, ge=0)
    tray_id: Optional[int] = Field(default=None, ge=0)

    @model_validator(mode="after")
    def require_spool_or_slot(self):
        has_spool = self.spool_id is not None or self.physical_spool_id is not None
        has_slot = self.unit_id is not None and self.tray_id is not None
        if not has_spool and not has_slot:
            raise ValueError("Provide spool_id, physical_spool_id, or both unit_id and tray_id")
        return self

    @field_validator("grams_used")
    @classmethod
    def grams_must_be_finite(cls, value: float) -> float:
        if not math.isfinite(value):
            raise ValueError("grams_used must be a finite number")
        return value


class PrintJobBase(SQLModel):
    printer_id: Optional[int] = Field(default=None, foreign_key="printer.id")
    spool_id: Optional[int] = Field(default=None, foreign_key="spool.id")
    job_name: str
    print_duration_hours: float
    weight_used_grams: float
    cost_total: float = 0.0
    cost_filament: Optional[float] = None
    cost_machine: Optional[float] = None
    cost_electricity: Optional[float] = None
    currency: str = "RUB"
    cost_settings_json: Optional[str] = None
    slicer_name: Optional[str] = Field(default=None)
    layer_height: Optional[float] = Field(default=None)
    total_layers: Optional[int] = Field(default=None)
    thumbnail_base64: Optional[str] = Field(default=None)
    spool_allocations_json: Optional[str] = Field(default=None)
    notes: Optional[str] = Field(default=None)
    status: Optional[str] = Field(default="completed")


class PrintJob(PrintJobBase, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)
    timestamp: datetime = Field(default_factory=utc_now)
    idempotency_key: Optional[str] = Field(default=None, unique=True, index=True)


class PrintJobCreate(ValidatedInput):
    printer_id: int = Field(gt=0)
    spool_id: Optional[int] = Field(default=None, gt=0)
    job_name: str
    print_duration_hours: float = Field(ge=0)
    weight_used_grams: float = Field(gt=0)
    cost_total: Optional[float] = Field(default=None, ge=0)
    slicer_name: Optional[str] = None
    layer_height: Optional[float] = Field(default=None, gt=0)
    total_layers: Optional[int] = Field(default=None, ge=0)
    thumbnail_base64: Optional[str] = None
    spool_allocations: Optional[List[SpoolAllocation]] = None
    idempotency_key: Optional[str] = Field(default=None, min_length=1, max_length=250)
    status: Literal["completed", "cancelled", "failed"] = "completed"

    @field_validator("print_duration_hours", "weight_used_grams")
    @classmethod
    def quantities_must_be_finite(cls, value: float) -> float:
        if not math.isfinite(value):
            raise ValueError("quantity must be a finite number")
        return value

    @field_validator("cost_total", "layer_height")
    @classmethod
    def optional_quantities_must_be_finite(cls, value: Optional[float]) -> Optional[float]:
        if value is not None and not math.isfinite(value):
            raise ValueError("quantity must be a finite number")
        return value

    @field_validator("spool_allocations")
    @classmethod
    def allocations_must_not_be_empty(
        cls, value: Optional[List[SpoolAllocation]]
    ) -> Optional[List[SpoolAllocation]]:
        if value is not None and not value:
            raise ValueError("spool_allocations must contain at least one allocation")
        return value


class WorkshopSettings(ValidatedInput):
    currency: Literal["RUB", "USD", "EUR"] = "RUB"
    electricity_per_kwh: float = Field(default=6.5, ge=0)
    machine_hourly_rate: float = Field(default=25.0, ge=0)
    power_watts: float = Field(default=350, ge=0)


class CostEstimate(ValidatedInput):
    printer_id: int = Field(gt=0)
    print_duration_hours: float = Field(ge=0)
    spool_allocations: List[SpoolAllocation] = Field(min_length=1)
    machine_hourly_rate: Optional[float] = Field(default=None, ge=0)


class StockMovement(SQLModel, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)
    spool_id: int = Field(index=True)
    physical_spool_id: Optional[int] = Field(default=None, foreign_key="physicalspool.id", index=True)
    job_id: Optional[int] = Field(default=None, index=True)
    kind: str
    delta_grams: float
    balance_grams: float
    note: str = ""
    timestamp: datetime = Field(default_factory=utc_now)


class MaintenanceEvent(SQLModel, table=True):
    id: Optional[int] = Field(default=None, primary_key=True)
    task_id: int = Field(index=True)
    printer_id: int = Field(index=True)
    printer_name: str
    task_type: str
    performed_hours: float
    performed_at: datetime = Field(default_factory=utc_now)


class SchemaVersion(SQLModel, table=True):
    version: int = Field(primary_key=True)
    applied_at: datetime = Field(default_factory=utc_now)
