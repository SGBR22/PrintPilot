import json
import logging
from datetime import datetime, timezone
from typing import List, Optional, Dict, Any, Literal
from pydantic import BaseModel, Field
from fastapi import APIRouter, Depends, HTTPException, Query, UploadFile, File, status, BackgroundTasks
from fastapi.responses import Response
from sqlmodel import Session, select

from print_pilot.services.printer_insights import (
    camera_info,
    fetch_bed_mesh,
    fetch_camera_snapshot,
    get_temperature_history,
)
from print_pilot.core.database import get_session
from print_pilot.core.models import (
    Spool,
    SpoolCreate,
    SpoolUpdate,
    Printer,
    PrinterCreate,
    PrinterUpdate,
    PrinterPublic,
    MaintenanceTask,
    MaintenanceTaskCreate,
    MaintenanceTaskUpdate,
    PrintJob,
    PrintJobCreate,
    NotificationSettings,
    NotificationSettingsPublic,
    WorkshopSettings, CostEstimate, StockMovement, MaintenanceEvent,
    AmsPendingSpool, AmsSpoolBinding, PhysicalSpool,
    AmsPrintRun, SpoolAllocation,
)
from print_pilot.services.spool_service import SpoolService, SpoolWeightConflict
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.maintenance_service import MaintenanceService
from print_pilot.services.job_service import JobService
from print_pilot.services.telemetry_service import (
    poll_moonraker,
    poll_octoprint,
    sync_printer_telemetry,
)
from print_pilot.services.notification_service import (
    load_notification_settings,
    save_notification_settings,
    send_test_notification,
    notify_print_complete,
    notify_maintenance_overdue,
    notify_spool_depleted,
    send_webhook_notification,
)
from print_pilot.services.slicer_parser import (
    FastGCodeParser,
    Fast3MFParser,
    match_spools_to_slots,
    SlicerPreflightResult,
)
from print_pilot.services.material_presets import MaterialPreset, list_material_presets
from print_pilot.config import settings

logger = logging.getLogger(__name__)

api_router = APIRouter(prefix="/api/v1")
MAX_SLICER_UPLOAD_BYTES = 100 * 1024 * 1024


class AmsPrintRunConfirmation(BaseModel):
    action: Literal["confirm", "no_usage"] = "confirm"
    allocations: List[SpoolAllocation] = Field(default_factory=list)
    status: Literal["completed", "cancelled", "failed"] = "completed"


class PhysicalSpoolWeightCorrection(BaseModel):
    remaining_grams: float = Field(ge=0, allow_inf_nan=False)


# System / Health
@api_router.get("/status")
def get_system_status():
    return {
        "status": "healthy",
        "app": settings.app_name,
        "version": settings.app_version,
        "environment": settings.environment,
    }


@api_router.get("/metrics")
def get_metrics(session: Session = Depends(get_session)):
    return JobService.get_workshop_metrics(session)


# --- Materials Presets Catalog ---
@api_router.get("/materials/presets", response_model=List[MaterialPreset])
def get_material_presets(
    vendor: Optional[str] = Query(default=None, description="Filter presets by vendor"),
    material: Optional[str] = Query(default=None, description="Filter presets by material type (PLA, PETG, ABS, TPU, PA-CF)"),
):
    """Catalog of recommended thermal and physical presets for major filament vendors."""
    return list_material_presets(vendor=vendor, material=material)


# --- Spools ---
@api_router.get("/spools", response_model=List[Spool])
def list_spools(
    material: Optional[str] = None,
    brand: Optional[str] = None,
    in_stock_only: bool = False,
    include_archived: bool = False,
    session: Session = Depends(get_session),
):
    return SpoolService.list_spools(
        session=session,
        material=material,
        brand=brand,
        in_stock_only=in_stock_only,
        include_archived=include_archived,
    )


@api_router.get("/spools/physical")
def list_physical_spools(
    spool_id: Optional[int] = None,
    include_archived: bool = False,
    session: Session = Depends(get_session),
):
    return SpoolService.list_physical_spools(
        session, spool_id=spool_id, include_archived=include_archived
    )


@api_router.patch("/spools/physical/{physical_spool_id}/weight")
def correct_physical_spool_weight(
    physical_spool_id: int,
    payload: PhysicalSpoolWeightCorrection,
    session: Session = Depends(get_session),
):
    if session.get(PhysicalSpool, physical_spool_id) is None:
        raise HTTPException(status_code=404, detail="Physical spool not found")
    try:
        physical = SpoolService.adjust_physical_weight(
            session, physical_spool_id, payload.remaining_grams
        )
    except ValueError as exc:
        raise HTTPException(status_code=409, detail=str(exc)) from exc
    return {
        "id": physical.id,
        "spool_id": physical.spool_id,
        "weight_netto": physical.weight_netto,
        "weight_remaining": physical.weight_remaining,
        "is_archived": physical.is_archived,
        "catalog": session.get(Spool, physical.spool_id),
    }


@api_router.post("/spools", response_model=Spool, status_code=status.HTTP_201_CREATED)
def create_spool(spool_in: SpoolCreate, session: Session = Depends(get_session)):
    return SpoolService.create_spool(session, spool_in)


@api_router.get("/spools/{spool_id}", response_model=Spool)
def get_spool(spool_id: int, session: Session = Depends(get_session)):
    spool = SpoolService.get_spool(session, spool_id)
    if not spool:
        raise HTTPException(status_code=404, detail="Spool not found")
    return spool


@api_router.patch("/spools/{spool_id}", response_model=Spool)
def update_spool(spool_id: int, spool_in: SpoolUpdate, session: Session = Depends(get_session)):
    try:
        spool = SpoolService.update_spool(session, spool_id, spool_in)
    except SpoolWeightConflict as exc:
        raise HTTPException(status_code=409, detail=str(exc)) from exc
    except ValueError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    if not spool:
        raise HTTPException(status_code=404, detail="Spool not found")
    return spool


@api_router.delete("/spools/{spool_id}")
def delete_spool(spool_id: int, session: Session = Depends(get_session)):
    success = SpoolService.delete_spool(session, spool_id)
    if not success:
        raise HTTPException(status_code=404, detail="Spool not found")
    return {"status": "archived", "id": spool_id}


@api_router.post("/spools/{spool_id}/restore", response_model=Spool)
def restore_spool(spool_id: int, session: Session = Depends(get_session)):
    spool = SpoolService.restore_spool(session, spool_id)
    if not spool:
        raise HTTPException(status_code=404, detail="Spool not found")
    return spool


@api_router.get("/spools/{spool_id}/check")
def check_spool_filament(
    spool_id: int,
    required_grams: float = Query(..., gt=0),
    session: Session = Depends(get_session),
):
    try:
        return SpoolService.check_remaining(session, spool_id, required_grams)
    except ValueError as e:
        raise HTTPException(status_code=404, detail=str(e))


# --- Printers ---
@api_router.get("/printers", response_model=List[PrinterPublic])
def list_printers(session: Session = Depends(get_session)):
    return list(session.exec(select(Printer)).all())


@api_router.post("/printers", response_model=PrinterPublic, status_code=status.HTTP_201_CREATED)
def create_printer(printer_in: PrinterCreate, session: Session = Depends(get_session)):
    printer = Printer.model_validate(printer_in)
    session.add(printer)
    session.flush()

    default_tasks = [
        MaintenanceTask(
            printer_id=printer.id,
            task_type="rails_lube",
            interval_hours=150.0,
            interval_days=90,
            last_performed_hours=printer.total_print_hours,
            status="OK",
        ),
        MaintenanceTask(
            printer_id=printer.id,
            task_type="belt_tension",
            interval_hours=300.0,
            interval_days=120,
            last_performed_hours=printer.total_print_hours,
            status="OK",
        ),
        MaintenanceTask(
            printer_id=printer.id,
            task_type="nozzle_check",
            interval_hours=200.0,
            interval_days=60,
            last_performed_hours=printer.total_print_hours,
            status="OK",
        ),
    ]
    for task in default_tasks:
        session.add(task)

    session.commit()
    session.refresh(printer)
    return printer


@api_router.get("/printers/{printer_id}", response_model=PrinterPublic)
def get_printer(printer_id: int, session: Session = Depends(get_session)):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")
    return printer


@api_router.patch("/printers/{printer_id}", response_model=PrinterPublic)
def update_printer(
    printer_id: int, printer_in: PrinterUpdate, session: Session = Depends(get_session)
):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")
    data = printer_in.model_dump(exclude_unset=True)
    PrinterCreate.model_validate({**printer.model_dump(), **data})
    for k, v in data.items():
        setattr(printer, k, v)
    session.add(printer)
    if "total_print_hours" in data:
        session.flush()
        MaintenanceService.list_printer_tasks(session, printer_id=printer_id)
    session.commit()
    session.refresh(printer)
    return printer


@api_router.delete("/printers/{printer_id}")
def delete_printer(printer_id: int, session: Session = Depends(get_session)):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    # Keep AMS binding and discovery history intact. The v2 AMS tables use a
    # restrictive printer foreign key, so deleting their owner would either
    # fail late or require discarding user-visible inventory history.
    has_ams_bindings = session.exec(select(AmsSpoolBinding.id).where(
        AmsSpoolBinding.printer_id == printer_id
    )).first() is not None
    has_ams_pending = session.exec(select(AmsPendingSpool.id).where(
        AmsPendingSpool.printer_id == printer_id
    )).first() is not None
    has_open_run = session.exec(select(AmsPrintRun.id).where(
        AmsPrintRun.printer_id == printer_id,
        AmsPrintRun.confirmed_at.is_(None),
        AmsPrintRun.status.in_(["running", "pending", "cancelled", "failed"]),
    )).first() is not None
    if has_ams_bindings or has_ams_pending or has_open_run:
        raise HTTPException(
            status_code=409,
            detail="Printer has AMS inventory history or an unresolved print run; unlink or resolve its AMS records before deletion",
        )

    # 1. Unlink historical print jobs to prevent foreign key constraint failures
    jobs = session.exec(select(PrintJob).where(PrintJob.printer_id == printer_id)).all()
    for job in jobs:
        job.printer_id = None
        session.add(job)

    # 2. Cascade delete associated maintenance tasks
    tasks = session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == printer_id)).all()
    for task in tasks:
        session.delete(task)

    for model in (AmsPendingSpool, AmsSpoolBinding):
        for row in session.exec(select(model).where(model.printer_id == printer_id)).all():
            session.delete(row)
    session.flush()
    session.delete(printer)
    session.commit()
    return {"status": "deleted", "id": printer_id}


@api_router.post("/printers/{printer_id}/sync", response_model=PrinterPublic)
def sync_printer(printer_id: int, session: Session = Depends(get_session)):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")
    try:
        return sync_printer_telemetry(session, printer)
    except RuntimeError as exc:
        raise HTTPException(status_code=502, detail=str(exc)) from exc


def _get_printer_or_404(session: Session, printer_id: int) -> Printer:
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")
    return printer


@api_router.get("/printers/{printer_id}/bed-mesh")
def get_printer_bed_mesh(printer_id: int, session: Session = Depends(get_session)):
    """Live bed height map (Klipper only). Unsupported printers get available=false."""
    printer = _get_printer_or_404(session, printer_id)
    try:
        return fetch_bed_mesh(printer)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except Exception as exc:
        logger.warning("Bed mesh fetch failed for printer %s: %s", printer_id, exc)
        raise HTTPException(status_code=502, detail="Принтер не ответил на запрос карты стола") from exc


@api_router.get("/printers/{printer_id}/temperature-history")
def get_printer_temperature_history(printer_id: int, session: Session = Depends(get_session)):
    _get_printer_or_404(session, printer_id)
    return get_temperature_history(printer_id)


@api_router.get("/printers/{printer_id}/camera")
def get_printer_camera(printer_id: int, session: Session = Depends(get_session)):
    return camera_info(_get_printer_or_404(session, printer_id))


@api_router.get("/printers/{printer_id}/camera/snapshot")
def get_printer_camera_snapshot(printer_id: int, session: Session = Depends(get_session)):
    printer = _get_printer_or_404(session, printer_id)
    try:
        body, content_type = fetch_camera_snapshot(printer)
    except LookupError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except Exception as exc:
        logger.warning("Camera snapshot failed for printer %s: %s", printer_id, exc)
        raise HTTPException(status_code=502, detail="Камера не ответила") from exc
    return Response(content=body, media_type=content_type, headers={"Cache-Control": "no-store"})


def _require_bambu(printer: Printer) -> None:
    if (printer.connection_type or "").lower() not in ("bambu_local", "bambu", "bambu_cloud"):
        raise HTTPException(status_code=400, detail="Эта панель доступна только для принтеров Bambu Lab")


@api_router.get("/printers/{printer_id}/bambu/dashboard")
def get_bambu_dashboard(printer_id: int, session: Session = Depends(get_session)):
    """Decoded live MQTT telemetry of a Bambu printer (temperatures, fans, AMS, firmware, network)."""
    printer = _get_printer_or_404(session, printer_id)
    _require_bambu(printer)
    from print_pilot.services.bambu_decoder import build_dashboard
    from print_pilot.services.bambu_service import get_bambu_service

    snapshot = get_bambu_service().get_live_snapshot(printer_id)
    return build_dashboard(printer_id, snapshot["print"], snapshot["info"], snapshot["connected"])


@api_router.get("/printers/{printer_id}/bambu/raw")
def get_bambu_raw(printer_id: int, session: Session = Depends(get_session)):
    """Every field the printer reported over MQTT, flattened; secret-looking keys are masked."""
    printer = _get_printer_or_404(session, printer_id)
    _require_bambu(printer)
    from print_pilot.services.bambu_decoder import build_raw_view
    from print_pilot.services.bambu_service import get_bambu_service

    snapshot = get_bambu_service().get_live_snapshot(printer_id)
    return {"printer_id": printer_id, "connected": snapshot["connected"], **build_raw_view(snapshot["print"], snapshot["info"])}


@api_router.post("/printers/{printer_id}/test-connection")
def test_printer_connection(printer_id: int, connection: Optional[PrinterUpdate] = None, session: Session = Depends(get_session)):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    if connection is not None:
        values = connection.model_dump(exclude_unset=True)
        merged = PrinterCreate.model_validate({**printer.model_dump(), **values})
        # A transient copy tests unsaved configuration without persisting credentials.
        printer = Printer.model_validate(merged)
    conn_type = (printer.connection_type or "offline").lower()
    if conn_type == "offline" or (conn_type != "bambu_cloud" and not printer.ip_address):
        return {
            "connected": False,
            "connection_type": conn_type,
            "detail": "Printer connection_type is offline or IP address is not configured",
        }

    if conn_type == "moonraker":
        try:
            telemetry = poll_moonraker(
                host=printer.ip_address,
                port=printer.port or 7125,
                api_key=printer.api_key,
            )
            return {"connected": True, "connection_type": "moonraker", "telemetry": telemetry}
        except ValueError as e:
            return {"connected": False, "connection_type": "moonraker", "detail": str(e)}
        except Exception as e:
            logger.warning("Moonraker connection test failed: %s", e)
            return {"connected": False, "connection_type": "moonraker", "detail": "Connection failed: host unreachable, timeout, or refused connection"}

    elif conn_type == "octoprint":
        try:
            telemetry = poll_octoprint(
                host=printer.ip_address,
                port=printer.port or 80,
                api_key=printer.api_key,
            )
            return {"connected": True, "connection_type": "octoprint", "telemetry": telemetry}
        except ValueError as e:
            return {"connected": False, "connection_type": "octoprint", "detail": str(e)}
        except Exception as e:
            logger.warning("OctoPrint connection test failed: %s", e)
            return {"connected": False, "connection_type": "octoprint", "detail": "Connection failed: host unreachable, timeout, or refused connection"}

    elif conn_type == "bambu_cloud":
        from print_pilot.services.bambu_cloud_client import BambuCloudAuth
        token = printer.api_key or ""
        region = printer.cloud_region or "global"
        serial = (printer.serial_number or "").upper().strip()
        if not token:
            return {
                "connected": False,
                "connection_type": "bambu_cloud",
                "detail": "Токен авторизации Bambu Cloud не указан",
            }
        res = BambuCloudAuth.get_bind_devices(token=token, region=region)
        if res.get("success"):
            devices = res.get("devices", [])
            dev = next((d for d in devices if d.get("serial_number") == serial), None)
            is_online = dev.get("online", False) if dev else False
            return {
                "connected": True,
                "connection_type": "bambu_cloud",
                "device_online": is_online,
                "device": dev,
                "detail": f"Облако Bambu Cloud доступно. Принтер {serial}: {'онлайн' if is_online else 'офлайн'}",
            }
        else:
            return {
                "connected": False,
                "connection_type": "bambu_cloud",
                "detail": res.get("error", "Ошибка проверки Bambu Cloud"),
            }

    elif conn_type in {"bambu_local", "bambu"}:
        from print_pilot.services.bambu_service import get_bambu_service
        bs = get_bambu_service()
        res = bs.test_connection(
            ip_address=printer.ip_address,
            access_code=printer.api_key or "",
            serial_number=printer.serial_number or "",
            port=printer.port or 8883,
        )
        if res.get("success"):
            return {
                "connected": True,
                "connection_type": "bambu_local",
                "telemetry": res,
                "ams_trays": res.get("ams_trays", []),
            }
        else:
            return {
                "connected": False,
                "connection_type": "bambu_local",
                "detail": res.get("error", "Bambu Lab connection failed"),
            }

    return {
        "connected": False,
        "connection_type": conn_type,
        "detail": f"Unsupported connection type: {conn_type}",
    }


@api_router.post("/printers/{printer_id}/bambu/connect")
def connect_bambu_printer(
    printer_id: int,
    data: Dict[str, Any],
    session: Session = Depends(get_session),
):
    """Binds Bambu Lab P1S/AMS credentials, tests local TLS MQTT connection, and activates telemetry."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    ip_address = data.get("ip_address", printer.ip_address)
    access_code = data.get("access_code", printer.api_key)
    serial_number = data.get("serial_number", printer.serial_number)
    port = data.get("port", printer.port or 8883)

    if not ip_address or not access_code or not serial_number:
        raise HTTPException(
            status_code=400,
            detail="ip_address, access_code (8 chars), and serial_number are required for Bambu Lab connection",
        )

    from print_pilot.services.bambu_service import get_bambu_service
    import json
    bs = get_bambu_service()
    test_res = bs.test_connection(
        ip_address=ip_address,
        access_code=access_code,
        serial_number=serial_number,
        port=port,
    )

    if not test_res.get("success"):
        raise HTTPException(
            status_code=502,
            detail=f"Bambu Lab verification failed: {test_res.get('error')}",
        )

    # Update printer configuration safely
    printer.ip_address = ip_address
    printer.api_key = access_code
    printer.serial_number = serial_number.upper().strip()
    printer.port = port
    printer.connection_type = "bambu_local"
    printer.is_online = True
    printer.last_seen = datetime.now(timezone.utc)

    # Apply verified hardware telemetry
    if test_res.get("nozzle_temp") is not None:
        printer.hotend_temp = float(test_res["nozzle_temp"])
    if test_res.get("target_nozzle_temp") is not None:
        printer.target_hotend_temp = float(test_res["target_nozzle_temp"])
    if test_res.get("bed_temp") is not None:
        printer.bed_temp = float(test_res["bed_temp"])
    if test_res.get("target_bed_temp") is not None:
        printer.target_bed_temp = float(test_res["target_bed_temp"])
    if test_res.get("print_progress") is not None:
        printer.print_progress = float(test_res["print_progress"])
    if test_res.get("current_job_name"):
        printer.current_job_name = str(test_res["current_job_name"])

    # Save AMS trays
    if test_res.get("ams_trays"):
        printer.ams_data = json.dumps(test_res["ams_trays"], ensure_ascii=False)

    session.add(printer)
    session.commit()
    session.refresh(printer)

    # Start live telemetry stream
    bs.register_and_start(printer)

    return {
        "status": "connected",
        "printer": PrinterPublic.model_validate(printer),
        "ams_trays": test_res.get("ams_trays", []),
        "mode": "Cloud Mode Active (Port 8883 Local TLS)",
    }


@api_router.post("/bambu/cloud/login")
def bambu_cloud_login(payload: Dict[str, Any]):
    """Authenticates user with Bambu Cloud REST API."""
    account = (payload.get("account") or "").strip()
    password = (payload.get("password") or "").strip()
    code = payload.get("code")
    region = (payload.get("region") or "global").strip()

    if not account or not password:
        raise HTTPException(status_code=400, detail="Укажите email и пароль от аккаунта Bambu Lab")

    from print_pilot.services.bambu_cloud_client import BambuCloudAuth
    res = BambuCloudAuth.login(account=account, password=password, code=code, region=region)
    return res


@api_router.post("/bambu/cloud/profile")
def bambu_cloud_profile(payload: Dict[str, Any]):
    """Fetches user profile information with an existing Bearer token."""
    token = (payload.get("token") or "").strip()
    region = (payload.get("region") or "global").strip()

    if not token:
        raise HTTPException(status_code=400, detail="Токен авторизации обязателен")

    from print_pilot.services.bambu_cloud_client import BambuCloudAuth
    res = BambuCloudAuth.get_profile(token=token, region=region)
    return res


@api_router.post("/bambu/cloud/devices")
def bambu_cloud_devices(payload: Dict[str, Any]):
    """Fetches list of 3D printers bound to the Bambu account."""
    token = (payload.get("token") or "").strip()
    region = (payload.get("region") or "global").strip()

    if not token:
        raise HTTPException(status_code=400, detail="Токен авторизации обязателен")

    from print_pilot.services.bambu_cloud_client import BambuCloudAuth
    res = BambuCloudAuth.get_bind_devices(token=token, region=region)
    return res


@api_router.get("/bambu/cloud/detect-local")
def bambu_cloud_detect_local():
    """Detects local Bambu Studio serials, access codes, and account IDs."""
    from print_pilot.services.bambu_cloud_client import BambuCloudAuth
    return BambuCloudAuth.detect_local_bambu_studio_conf()


@api_router.post("/printers/{printer_id}/bambu/cloud/connect")
def connect_bambu_cloud_printer(
    printer_id: int,
    data: Dict[str, Any],
    session: Session = Depends(get_session),
):
    """Binds Bambu Cloud credentials, verifies account device, and activates cloud telemetry."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    token = (data.get("token") or "").strip()
    account_id = str(data.get("account_id") or "").strip()
    serial_number = (data.get("serial_number") or printer.serial_number or "").strip().upper()
    region = (data.get("region") or printer.cloud_region or "global").strip().lower()

    if not token or not account_id or not serial_number:
        raise HTTPException(
            status_code=400,
            detail="Токен, ID аккаунта и серийный номер обязательны для облачного подключения Bambu Cloud",
        )

    from print_pilot.services.bambu_cloud_client import BambuCloudAuth
    # Verify token and bound device
    dev_res = BambuCloudAuth.get_bind_devices(token=token, region=region)
    if not dev_res.get("success"):
        raise HTTPException(
            status_code=502,
            detail=f"Ошибка проверки Bambu Cloud: {dev_res.get('error')}",
        )

    devices = dev_res.get("devices", [])
    matching_dev = next((d for d in devices if d.get("serial_number") == serial_number), None)

    printer.api_key = token
    printer.cloud_user_id = account_id
    printer.cloud_region = region
    printer.serial_number = serial_number
    printer.connection_type = "bambu_cloud"
    if matching_dev:
        printer.is_online = matching_dev.get("online", False)
        if matching_dev.get("name") and printer.name in ("3D Printer", "New Printer"):
            printer.name = matching_dev["name"]
    printer.last_seen = datetime.now(timezone.utc)

    session.add(printer)
    session.commit()
    session.refresh(printer)

    # Start live telemetry stream
    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()
    bs.register_and_start(printer)

    return {
        "status": "connected",
        "connection_type": "bambu_cloud",
        "printer": PrinterPublic.model_validate(printer),
        "device_info": matching_dev,
        "mode": "Bambu Cloud Active (TLS MQTT us.mqtt.bambulab.com:8883)",
    }


@api_router.get("/printers/{printer_id}/bambu/cloud/status")
def get_bambu_cloud_status(
    printer_id: int,
    session: Session = Depends(get_session),
):
    """Retrieves current Bambu Cloud connection status, device state, and telemetry status."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()
    return bs.get_cloud_status(printer_id, session=session)


@api_router.post("/printers/{printer_id}/bambu/cloud/login-and-bind")
def login_and_bind_bambu_cloud_printer(
    printer_id: int,
    payload: Dict[str, Any],
    session: Session = Depends(get_session),
):
    """Authenticates with Bambu Cloud and binds the target 3D printer in a single atomic operation."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    account = (payload.get("account") or "").strip()
    password = (payload.get("password") or "").strip()
    code = payload.get("code")
    region = (payload.get("region") or printer.cloud_region or "global").strip().lower()
    target_serial = (payload.get("target_serial") or printer.serial_number or "").strip().upper()

    if not account or (not password and not code):
        raise HTTPException(
            status_code=400,
            detail="Укажите email и пароль (или проверочный код) от аккаунта Bambu Lab",
        )

    try:
        from print_pilot.services.bambu_cloud_client import BambuCloudAuth
        auth_res = BambuCloudAuth.login(account=account, password=password, code=code, region=region)

        if not auth_res.get("success"):
            if auth_res.get("requires_code"):
                return {
                    "success": False,
                    "requires_code": True,
                    "code_type": auth_res.get("code_type", "email"),
                    "error": auth_res.get("error", "Требуется код подтверждения из эл. почты"),
                }
            raise HTTPException(
                status_code=401,
                detail=auth_res.get("error", "Неверный логин или пароль Bambu Lab"),
            )

        token = auth_res.get("token")
        if not token or not str(token).strip():
            raise HTTPException(
                status_code=502,
                detail="Bambu Cloud не предоставил действующий токен авторизации (accessToken)",
            )

        user_id = str(auth_res.get("user_id") or "").strip()
        if not user_id:
            prof = BambuCloudAuth.get_profile(token=token, region=region)
            if prof.get("success") and prof.get("user_id"):
                user_id = str(prof["user_id"]).strip()
        if not user_id and printer.cloud_user_id:
            user_id = str(printer.cloud_user_id).strip()
        if not user_id:
            raise HTTPException(
                status_code=400,
                detail="Не удалось определить ID аккаунта Bambu Cloud (UID). Укажите его в расширенных настройках.",
            )

        username = auth_res.get("username") or account

        # Query bound devices from cloud account
        dev_res = BambuCloudAuth.get_bind_devices(token=token, region=region)
        if not dev_res.get("success"):
            raise HTTPException(
                status_code=502,
                detail=f"Ошибка запроса устройств Bambu Cloud: {dev_res.get('error', 'Не удалось получить список станка')}",
            )

        devices = dev_res.get("devices", [])
        matching_dev = None
        if target_serial:
            matching_dev = next((d for d in devices if d.get("serial_number") == target_serial), None)
        if not matching_dev and devices:
            matching_dev = devices[0]

        chosen_serial = (matching_dev.get("serial_number") if matching_dev else target_serial).strip().upper()
        if not chosen_serial:
            raise HTTPException(
                status_code=404,
                detail="В вашем аккаунте Bambu Cloud не найдено ни одного 3D-принтера",
            )

        printer.api_key = token
        printer.cloud_user_id = user_id
        printer.cloud_region = region
        printer.serial_number = chosen_serial
        printer.connection_type = "bambu_cloud"
        printer.is_online = False
        printer.current_state = "syncing"
        if matching_dev:
            if matching_dev.get("name") and printer.name in ("3D Printer", "New Printer"):
                printer.name = matching_dev["name"]
        printer.last_seen = datetime.now(timezone.utc)

        session.add(printer)
        session.commit()
        session.refresh(printer)

        from print_pilot.services.bambu_service import get_bambu_service
        bs = get_bambu_service()
        bs.register_and_start(printer)

        return {
            "success": True,
            "status": "connected",
            "user_id": user_id,
            "username": username,
            "email": auth_res.get("email") or account,
            "device": matching_dev,
            "devices_count": len(devices),
            "printer": PrinterPublic.model_validate(printer),
        }
    except HTTPException:
        raise
    except Exception as exc:
        logger.error(f"Error in bambu cloud login-and-bind: {exc}", exc_info=True)
        raise HTTPException(
            status_code=502,
            detail=f"Сбой связи с Bambu Cloud: {str(exc)}",
        )


@api_router.get("/printers/{printer_id}/bambu/ams/sync")
def get_bambu_ams_sync(printer_id: int, session: Session = Depends(get_session)):
    """Return persisted AMS bindings and spools awaiting user identification."""
    printer = session.get(Printer, printer_id)
    if printer is None:
        raise HTTPException(status_code=404, detail="Printer not found")

    pending_rows = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer_id,
        AmsPendingSpool.status.in_(["pending", "later"]),
    ).order_by(AmsPendingSpool.created_at, AmsPendingSpool.id)).all()
    pending = []
    for row in pending_rows:
        try:
            tray = json.loads(row.tray_json)
        except (TypeError, json.JSONDecodeError) as exc:
            raise HTTPException(status_code=500, detail=f"Invalid pending AMS snapshot #{row.id}") from exc
        pending.append({
            "id": row.id,
            "printer_id": printer_id,
            "unit_id": row.unit_id,
            "tray_id": row.tray_id,
            "status": row.status,
            "slot_label": tray.get("slot_label") or f"A{row.tray_id + 1}",
            **tray,
        })

    physical_rows = session.exec(select(PhysicalSpool).join(
        Spool, PhysicalSpool.spool_id == Spool.id
    ).where(Spool.is_archived.is_(False)).order_by(PhysicalSpool.id)).all()
    available = []
    for physical in physical_rows:
        catalog = session.get(Spool, physical.spool_id)
        available.append({
            "id": physical.id,
            "spool_id": catalog.id,
            "brand": catalog.brand,
            "material": catalog.material,
            "color_name": catalog.color_name,
            "color_hex": catalog.color_hex,
            "rfid_uid": physical.tag_uid,
            "initial_weight": physical.weight_netto,
            "remaining_weight": physical.weight_remaining,
        })
    physical_catalog_ids = select(PhysicalSpool.spool_id)
    legacy_catalog_rows = session.exec(select(Spool).where(
        Spool.is_archived.is_(False),
        Spool.weight_remaining > 0,
        ~Spool.id.in_(physical_catalog_ids),
    ).order_by(Spool.id)).all()
    available_catalog = [{
        "spool_id": spool.id,
        "brand": spool.brand,
        "series": spool.series,
        "material": spool.material,
        "color_name": spool.color_name,
        "color_hex": spool.color_hex,
        "rfid_uid": None,
        "initial_weight": spool.weight_netto,
        "remaining_weight": spool.weight_remaining,
        "catalog_only": True,
    } for spool in legacy_catalog_rows]
    return {
        "printer_id": printer_id,
        "is_online": printer.is_online,
        "last_seen": printer.last_seen,
        "source": "TELEMETRY_P1S",
        "pending": pending,
        "available_physical_spools": available,
        "available_catalog_spools": available_catalog,
    }


@api_router.post("/printers/{printer_id}/bambu/ams/pending/{pending_id}")
def resolve_bambu_ams_pending(
    printer_id: int,
    pending_id: int,
    payload: Dict[str, Any],
    session: Session = Depends(get_session),
):
    pending = session.get(AmsPendingSpool, pending_id)
    if pending is None or pending.printer_id != printer_id:
        raise HTTPException(status_code=404, detail="Pending AMS spool not found")
    try:
        resolved = AmsSyncService.resolve_pending(
            session,
            pending_id,
            payload.get("action"),
            attributes=payload.get("attributes"),
            physical_spool_id=payload.get("physical_spool_id"),
            spool_id=payload.get("spool_id"),
        )
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {
        "id": resolved.id,
        "printer_id": resolved.printer_id,
        "status": resolved.status,
        "physical_spool_id": resolved.physical_spool_id,
    }


@api_router.get("/printers/{printer_id}/bambu/ams/print-runs")
def list_bambu_ams_print_runs(printer_id: int, session: Session = Depends(get_session)):
    """Return the durable print-run ledger without exposing printer credentials."""
    if session.get(Printer, printer_id) is None:
        raise HTTPException(status_code=404, detail="Printer not found")
    runs = session.exec(select(AmsPrintRun).where(
        AmsPrintRun.printer_id == printer_id
    ).order_by(AmsPrintRun.started_at.desc(), AmsPrintRun.id.desc()).limit(100)).all()
    result = []
    for run in runs:
        try:
            snapshots = json.loads(run.snapshots_json or "{}")
            allocations = json.loads(run.allocations_json or "[]")
        except (TypeError, json.JSONDecodeError) as exc:
            raise HTTPException(status_code=500, detail=f"Invalid AMS print-run snapshot #{run.id}") from exc
        result.append({
            "run_key": run.run_key,
            "printer_id": run.printer_id,
            "job_name": run.job_name,
            "started_at": run.started_at,
            "finished_at": run.finished_at,
            "confirmed_at": run.confirmed_at,
            "status": run.status,
            "needs_confirmation": run.status in {"pending", "cancelled", "failed"} and run.confirmed_at is None,
            "pending_reason": run.pending_reason,
            "snapshots": snapshots,
            "allocations": allocations,
            "print_job_id": run.print_job_id,
        })
    return {"printer_id": printer_id, "runs": result}


@api_router.post("/printers/{printer_id}/bambu/ams/print-runs/{run_key}/confirm")
def confirm_bambu_ams_print_run(
    printer_id: int,
    run_key: str,
    payload: AmsPrintRunConfirmation,
    session: Session = Depends(get_session),
):
    run = session.exec(select(AmsPrintRun).where(
        AmsPrintRun.run_key == run_key,
        AmsPrintRun.printer_id == printer_id,
    )).one_or_none()
    if run is None:
        raise HTTPException(status_code=404, detail="AMS print run not found")
    try:
        if payload.action == "no_usage":
            if payload.allocations:
                raise ValueError("No-usage confirmation cannot include spool allocations")
            JobService.confirm_ams_run_without_usage(
                session, run_key, status=payload.status
            )
            print_job_id = None
        else:
            if not payload.allocations:
                raise ValueError("Actual spool allocations are required")
            job = JobService.confirm_pending_ams_run(
                session, run_key, payload.allocations, status=payload.status
            )
            print_job_id = job.id
    except ValueError as exc:
        raise HTTPException(status_code=409, detail=str(exc)) from exc
    return {"run_key": run_key, "status": "confirmed", "print_job_id": print_job_id}


@api_router.get("/printers/{printer_id}/bambu/ams")
def get_bambu_ams(printer_id: int, session: Session = Depends(get_session)):
    """Retrieves real-time AMS tray telemetry and matching warehouse spools."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()
    trays = bs.get_ams_trays(printer_id, session=session)

    # Only persistent physical-spool bindings are authoritative. Matching by
    # colour/location can silently attribute telemetry to the wrong spool.
    all_spools = session.exec(select(Spool).where(Spool.is_archived == False)).all()
    bindings = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer_id,
        AmsSpoolBinding.is_active.is_(True),
    )).all()
    binding_map = {(b.unit_id, b.tray_id): b for b in bindings}

    correlated = []
    for tray in trays:
        unit_id = int(tray.get("unit_id", 0))
        tray_id = int(tray.get("tray_id", tray.get("id", 0)))
        binding = binding_map.get((unit_id, tray_id))
        physical = session.get(PhysicalSpool, binding.physical_spool_id) if binding else None
        # Backward compatibility for an explicitly saved legacy manual mapping;
        # never guess a spool from telemetry colour or free-form location.
        legacy_id = tray.get("assigned_spool_id") if physical is None else None
        matching_spool = session.get(Spool, physical.spool_id) if physical else (
            session.get(Spool, legacy_id) if legacy_id else None
        )
        correlated.append({
            **tray,
            "assigned_spool_id": matching_spool.id if matching_spool else None,
            "physical_spool_id": physical.id if physical else None,
            "matched_spool_id": matching_spool.id if matching_spool else None,
            "matched_spool_brand": matching_spool.brand if matching_spool else None,
            "matched_spool_material": matching_spool.material if matching_spool else None,
            "matched_spool_color_name": matching_spool.color_name if matching_spool else None,
            "matched_spool_remaining_grams": physical.weight_remaining if physical else None,
        })

    available_spools = [
        {
            "id": s.id,
            "brand": s.brand,
            "material": s.material,
            "color_name": s.color_name,
            "color_hex": s.color_hex,
            "weight_remaining": s.weight_remaining,
            "location": s.location,
        }
        for s in all_spools
    ]

    return {
        "printer_id": printer_id,
        "is_online": printer.is_online,
        "trays": correlated,
        "ams_trays": correlated,
        "available_spools": available_spools,
    }


@api_router.post("/printers/{printer_id}/bambu/ams/assign-spool")
def assign_ams_spool(
    printer_id: int,
    payload: Dict[str, Any],
    session: Session = Depends(get_session),
):
    """Explicitly links or unlinks an inventory spool with a confirmed AMS slot."""
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")

    tray_id = str(payload.get("tray_id", "0"))
    raw_spool_id = payload.get("spool_id")
    spool_id = int(raw_spool_id) if raw_spool_id not in (None, "", "null") else None

    spool = None
    if spool_id is not None:
        spool = session.get(Spool, spool_id)
        if not spool or spool.is_archived:
            raise HTTPException(status_code=404, detail="Active spool not found")

    # Update printer.ams_data
    trays = []
    if printer.ams_data:
        try:
            trays = json.loads(printer.ams_data)
        except Exception:
            trays = []

    slot_label = f"A{int(tray_id)+1}" if tray_id.isdigit() else tray_id
    updated = False
    for t in trays:
        if str(t.get("tray_id")) == str(tray_id) or str(t.get("id")) == str(tray_id):
            t["assigned_spool_id"] = spool.id if spool else None
            slot_label = t.get("slot_label", slot_label)
            updated = True
            break
    if not updated:
        trays.append({
            "id": int(tray_id) if tray_id.isdigit() else 0,
            "tray_id": tray_id,
            "slot_label": slot_label,
            "assigned_spool_id": spool.id if spool else None,
        })

    printer.ams_data = json.dumps(trays, ensure_ascii=False)
    session.add(printer)

    if spool:
        spool.location = f"AMS Slot {slot_label}"
        session.add(spool)

    session.commit()
    session.refresh(printer)

    from print_pilot.services.bambu_service import get_bambu_service
    get_bambu_service()._ams_cache[printer_id] = trays

    return {
        "status": "assigned" if spool else "unassigned",
        "printer_id": printer_id,
        "tray_id": tray_id,
        "slot_label": slot_label,
        "spool_id": spool.id if spool else None,
        "spool_brand": spool.brand if spool else None,
        "spool_material": spool.material if spool else None,
    }


@api_router.get("/printers/{printer_id}/tasks", response_model=List[MaintenanceTask])
def get_printer_tasks(printer_id: int, session: Session = Depends(get_session)):
    printer = session.get(Printer, printer_id)
    if not printer:
        raise HTTPException(status_code=404, detail="Printer not found")
    return MaintenanceService.list_printer_tasks(session, printer_id=printer_id)


# --- Maintenance Tasks ---
@api_router.get("/maintenance", response_model=List[MaintenanceTask])
def list_all_maintenance(session: Session = Depends(get_session)):
    return MaintenanceService.list_printer_tasks(session, printer_id=None)


@api_router.post("/maintenance", response_model=MaintenanceTask, status_code=status.HTTP_201_CREATED)
def create_maintenance_task(task_in: MaintenanceTaskCreate, session: Session = Depends(get_session)):
    try:
        return MaintenanceService.create_task(session, task_in)
    except ValueError as e:
        raise HTTPException(status_code=400, detail=str(e))


@api_router.post("/maintenance/{task_id}/complete", response_model=MaintenanceTask)
def complete_maintenance_task(
    task_id: int,
    performed_hours: Optional[float] = Query(None, ge=0, allow_inf_nan=False),
    session: Session = Depends(get_session),
):
    try:
        task = MaintenanceService.complete_task(
            session=session,
            task_id=task_id,
            performed_hours=performed_hours,
        )
        try:
            printer = session.get(Printer, task.printer_id)
            printer_name = printer.name if printer else f"Printer #{task.printer_id}"
            settings = load_notification_settings()
            if settings.webhook_enabled and settings.webhook_url:
                send_webhook_notification(
                    settings.webhook_url,
                    event_type="maintenance_completed",
                    payload={"printer_name": printer_name, "task_id": task.id, "task_type": task.task_type},
                )
        except Exception:
            logger.exception("Maintenance notification failed")
        return task
    except ValueError as e:
        raise HTTPException(status_code=404 if "not found" in str(e) else 422, detail=str(e))


@api_router.patch("/maintenance/{task_id}", response_model=MaintenanceTask)
def update_maintenance_task(
    task_id: int,
    task_in: MaintenanceTaskUpdate,
    session: Session = Depends(get_session),
):
    task = MaintenanceService.update_task(session, task_id, task_in)
    if not task:
        raise HTTPException(status_code=404, detail="Maintenance task not found")
    return task


@api_router.get("/maintenance/tasks", response_model=List[MaintenanceTask])
def list_all_maintenance_tasks_alias(session: Session = Depends(get_session)):
    return MaintenanceService.list_printer_tasks(session, printer_id=None)


@api_router.delete("/maintenance/{task_id}")
def delete_maintenance_task(task_id: int, session: Session = Depends(get_session)):
    success = MaintenanceService.delete_task(session, task_id)
    if not success:
        raise HTTPException(status_code=404, detail="Maintenance task not found")
    return {"ok": True, "message": f"Maintenance task {task_id} deleted"}


# --- Notification Settings & Dispatch ---
def _mask_notification_settings(s: NotificationSettings) -> NotificationSettingsPublic:
    data = s.model_dump()
    token = data.get("telegram_bot_token")
    if token:
        if ":" in token:
            prefix, _ = token.split(":", 1)
            data["telegram_bot_token"] = f"{prefix}:" + "•" * 24
        else:
            data["telegram_bot_token"] = "•" * min(len(token), 24)
    return NotificationSettingsPublic.model_validate(data)


@api_router.get("/settings/notifications", response_model=NotificationSettingsPublic)
def get_notification_settings():
    return _mask_notification_settings(load_notification_settings())


@api_router.post("/settings/notifications", response_model=NotificationSettingsPublic)
def update_notification_settings(settings_in: NotificationSettings):
    current = load_notification_settings()
    data = settings_in.model_dump()
    token = data.get("telegram_bot_token", "")
    if token and "•" in token:
        data["telegram_bot_token"] = current.telegram_bot_token
    elif not token.strip() and current.telegram_bot_token:
        data["telegram_bot_token"] = current.telegram_bot_token
    updated = NotificationSettings.model_validate(data)
    saved = save_notification_settings(updated)
    return _mask_notification_settings(saved)


@api_router.post("/notifications/test")
def test_notifications(settings_in: Optional[NotificationSettings] = None):
    if settings_in and settings_in.telegram_bot_token and "•" in settings_in.telegram_bot_token:
        current = load_notification_settings()
        settings_in.telegram_bot_token = current.telegram_bot_token
    return send_test_notification(settings_in)


# --- Print Jobs ---
@api_router.get("/jobs", response_model=List[PrintJob])
def list_print_jobs(
    printer_id: Optional[int] = None,
    spool_id: Optional[int] = None,
    limit: int = Query(50, ge=1, le=500),
    offset: int = Query(0, ge=0),
    session: Session = Depends(get_session),
):
    return JobService.list_jobs(session=session, printer_id=printer_id, spool_id=spool_id, limit=limit, offset=offset)


@api_router.post("/jobs", response_model=PrintJob, status_code=status.HTTP_201_CREATED)
def log_print_job(
    background_tasks: BackgroundTasks,
    job_in: PrintJobCreate,
    machine_hourly_rate: Optional[float] = Query(None, ge=0.0, allow_inf_nan=False),
    bambu_job_id: Optional[int] = Query(None, gt=0),
    session: Session = Depends(get_session),
):
    try:
        job = JobService.log_job(
            session=session, job_in=job_in, machine_hourly_rate=machine_hourly_rate, electricity=True,
            bambu_job_id=bambu_job_id,
        )
    except ValueError as e:
        raise HTTPException(status_code=422, detail=str(e))

    background_tasks.add_task(_notify_saved_job, job.id, session.get_bind())

    return job


@api_router.get("/jobs/{job_id}", response_model=PrintJob)
def get_print_job(job_id: int, session: Session = Depends(get_session)):
    job = JobService.get_job(session, job_id)
    if not job:
        raise HTTPException(status_code=404, detail="Print job not found")
    return job


# --- Slicer Preflight & File Inspection ---
@api_router.get("/jobs/{job_id}/bambu-preflight", response_model=SlicerPreflightResult)
def read_bambu_job_preflight(job_id: int, session: Session = Depends(get_session)):
    from print_pilot.core.models import AmsSpoolBinding, PhysicalSpool
    from print_pilot.services.bambu_file import read_reported_print
    from print_pilot.services.bambu_service import get_bambu_service

    job = session.get(PrintJob, job_id)
    if not job or job.status != "bambu_pending":
        raise HTTPException(404, "Ожидающее учёта задание не найдено")
    printer = session.get(Printer, job.printer_id)
    if not printer or printer.connection_type not in {"bambu", "bambu_local"} or not printer.ip_address or not printer.api_key:
        raise HTTPException(409, "Для чтения файла необходим локальный адрес и Access Code принтера")

    service = get_bambu_service()
    telemetry = service.get_local_telemetry(printer.id)
    task_id = str(telemetry.get("subtask_id") or "").strip()
    filename = telemetry.get("gcode_file")
    if job.notes != f"bambu:subtask:{task_id}" or not isinstance(filename, str):
        raise HTTPException(409, "Принтер больше не сообщает файл этого задания")
    plate = telemetry.get("param")
    plate_path = plate if isinstance(plate, str) and plate.startswith("Metadata/") and plate.endswith(".gcode") else None
    try:
        result = read_reported_print(
            printer.ip_address, printer.api_key, filename,
            plate_path, MAX_SLICER_UPLOAD_BYTES,
        )
    except Exception:
        raise HTTPException(409, "Не удалось прочитать нарезанный файл с принтера") from None
    current = service.get_local_telemetry(printer.id)
    if str(current.get("subtask_id") or "").strip() != task_id or current.get("gcode_file") != filename:
        raise HTTPException(409, "Во время загрузки принтер сменил задание")
    if result.consumption_unknown or not result.print_time_seconds:
        raise HTTPException(409, "В файле отсутствуют время или расход")
    mapping = telemetry.get("ams_mapping")
    if isinstance(mapping, list):
        bindings = session.exec(select(AmsSpoolBinding).where(
            AmsSpoolBinding.printer_id == printer.id, AmsSpoolBinding.is_active.is_(True),
        )).all()
        by_tray = {binding.unit_id * 4 + binding.tray_id: binding for binding in bindings}
        for filament in result.filaments:
            if not 0 <= filament.slot_index < len(mapping):
                continue
            tray = mapping[filament.slot_index]
            binding = by_tray.get(tray) if type(tray) is int else None
            physical = session.get(PhysicalSpool, binding.physical_spool_id) if binding else None
            spool = session.get(Spool, physical.spool_id) if physical else None
            if spool and not spool.is_archived and spool.material.casefold() == filament.material_type.casefold():
                filament.matched_spool_id = spool.id
    return result


@api_router.post("/preflight/parse", response_model=SlicerPreflightResult)
@api_router.post("/slicer/parse-file", response_model=SlicerPreflightResult)
async def parse_slicer_preflight(
    file: UploadFile = File(...),
    single_plate: bool = Query(False),
    session: Session = Depends(get_session),
):
    try:
        content = await file.read(MAX_SLICER_UPLOAD_BYTES + 1)
        if len(content) > MAX_SLICER_UPLOAD_BYTES:
            raise HTTPException(
                status_code=413,
                detail=f"Uploaded slicer file exceeds the {MAX_SLICER_UPLOAD_BYTES}-byte size limit",
            )
        filename = (file.filename or "").lower()
        if filename.endswith(".3mf") or ".gcode.3mf" in filename:
            if single_plate:
                from io import BytesIO
                from print_pilot.services.bambu_file import parse_print_plate
                result = parse_print_plate(BytesIO(content), None, MAX_SLICER_UPLOAD_BYTES)
            else:
                result = Fast3MFParser.parse(content)
        else:
            result = FastGCodeParser.parse(content)

        # Match slots to active spools from DB
        spools = list(
            session.exec(select(Spool).where(Spool.is_archived.is_(False))).all()
        )
        match_spools_to_slots(result.filaments, spools)

        return result
    except HTTPException:
        raise
    except Exception as e:
        raise HTTPException(status_code=400, detail=f"Failed to parse slicer file: {str(e)}")
    finally:
        await file.close()


@api_router.get("/settings/workshop", response_model=WorkshopSettings)
def get_workshop_settings():
    from print_pilot.services.settings_service import load_workshop_settings
    return load_workshop_settings()


@api_router.post("/settings/workshop", response_model=WorkshopSettings)
def set_workshop_settings(value: WorkshopSettings):
    from print_pilot.services.settings_service import save_workshop_settings
    return save_workshop_settings(value)


@api_router.post("/jobs/estimate")
def estimate_job(value: CostEstimate, session: Session = Depends(get_session)):
    try:
        return JobService.estimate_cost(session, value.printer_id, value.print_duration_hours,
            value.spool_allocations, value.machine_hourly_rate)
    except ValueError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc


@api_router.get("/history/stock", response_model=List[StockMovement])
def stock_history(
    spool_id: Optional[int] = None,
    physical_spool_id: Optional[int] = None,
    limit: int = Query(100, ge=1, le=500),
    session: Session = Depends(get_session),
):
    query = select(StockMovement).order_by(StockMovement.timestamp.desc(), StockMovement.id.desc())
    if spool_id:
        query = query.where(StockMovement.spool_id == spool_id)
    if physical_spool_id:
        query = query.where(StockMovement.physical_spool_id == physical_spool_id)
    return session.exec(query.limit(limit)).all()


@api_router.get("/history/maintenance", response_model=List[MaintenanceEvent])
def maintenance_history(printer_id: Optional[int] = None, limit: int = Query(100, ge=1, le=500), session: Session = Depends(get_session)):
    query = select(MaintenanceEvent).order_by(MaintenanceEvent.performed_at.desc(), MaintenanceEvent.id.desc())
    if printer_id:
        query = query.where(MaintenanceEvent.printer_id == printer_id)
    return session.exec(query.limit(limit)).all()


@api_router.get("/backup")
def download_backup(session: Session = Depends(get_session)):
    from fastapi.responses import Response
    from print_pilot.services.backup_service import export_snapshot, encode_snapshot
    return Response(encode_snapshot(export_snapshot(session)), media_type="application/json",
        headers={"Content-Disposition": 'attachment; filename="printpilot-backup.json"', "Cache-Control": "no-store"})


@api_router.post("/backup/restore")
async def restore_backup(file: UploadFile = File(...), session: Session = Depends(get_session)):
    from starlette.concurrency import run_in_threadpool
    from print_pilot.services.backup_service import restore_snapshot, MAX_BACKUP_BYTES
    try:
        content = await file.read(MAX_BACKUP_BYTES + 1)
        if len(content) > MAX_BACKUP_BYTES:
            raise HTTPException(status_code=413, detail="Backup exceeds 128 MiB")
        return await run_in_threadpool(restore_snapshot, session, content)
    except HTTPException:
        raise
    except Exception as exc:
        logger.exception("Restore failed")
        raise HTTPException(status_code=422, detail="Backup is invalid or could not be restored; original database retained") from exc
    finally:
        await file.close()


def _notify_saved_job(job_id, bind):
    with Session(bind) as session:
        job = session.get(PrintJob, job_id)
        if job is None:
            return
        # Safe notification hooks: Print Complete, Low Spool (<150g), Overdue Maintenance
        try:
            import json
            printer = session.get(Printer, job.printer_id)
            printer_name = printer.name if printer else f"Printer #{job.printer_id}"
    
            notify_print_complete({
                "job_name": job.job_name,
                "printer_name": printer_name,
                "print_duration_hours": job.print_duration_hours,
                "weight_used_grams": job.weight_used_grams,
                "cost_total": job.cost_total,
                "currency": job.currency,
            })
    
            checked_spool_ids = set()
            if job.spool_allocations_json:
                try:
                    allocs = json.loads(job.spool_allocations_json)
                    for a in allocs:
                        checked_spool_ids.add(int(a["spool_id"]))
                except Exception:
                    pass
            if job.spool_id:
                checked_spool_ids.add(job.spool_id)
    
            for s_id in checked_spool_ids:
                spool = session.get(Spool, s_id)
                if spool and spool.weight_remaining < 150.0:
                    spool_label = f"{spool.brand} {spool.material} ({spool.color_name})"
                    notify_spool_depleted(spool_label, spool.weight_remaining)
    
            tasks = list(
                session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == job.printer_id)).all()
            )
            for t in tasks:
                if t.status == "OVERDUE":
                    notify_maintenance_overdue(printer_name, t.task_type)
        except Exception:
            logger.exception("Notification hook failed")
    
