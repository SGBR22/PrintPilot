import ipaddress
from contextlib import asynccontextmanager
from fastapi import FastAPI, Request
from fastapi.staticfiles import StaticFiles
from fastapi.responses import FileResponse, JSONResponse
from print_pilot.config import settings
from print_pilot.core.database import init_db
from print_pilot.api.routes import api_router


@asynccontextmanager
async def lifespan(app: FastAPI):
    # Initialize SQLite database schema and seed initial data
    init_db()
    # In production, initiate background telemetry for configured Bambu printers
    import os
    if os.getenv("PRINT_PILOT_ENV") != "testing":
        try:
            from print_pilot.services.bambu_service import get_bambu_service
            get_bambu_service().start_all_configured()
        except Exception:
            pass
    yield
    # Cleanup background telemetry connections
    try:
        from print_pilot.services.bambu_service import get_bambu_service
        bs = get_bambu_service()
        all_ids = set(list(bs._clients.keys()) + list(bs._cloud_clients.keys()))
        for p_id in all_ids:
            bs.stop_printer(p_id)
    except Exception:
        pass


def create_app() -> FastAPI:
    app = FastAPI(
        title="PrintPilot API",
        version=settings.app_version,
        description="Self-hosted 3D printing workshop cockpit, spool vault, and fleet maintenance tracker.",
        lifespan=lifespan,
    )

    # API routes
    app.include_router(api_router)

    # Static UI files mounting
    if settings.static_dir.exists():
        app.mount("/static", StaticFiles(directory=str(settings.static_dir)), name="static")

        @app.get("/", include_in_schema=False)
        async def serve_spa_index():
            index_path = settings.static_dir / "index.html"
            if index_path.exists():
                return FileResponse(index_path)
            return {"status": "ok", "app": settings.app_name, "version": settings.app_version}

    @app.get("/version")
    def get_version():
        return {"version": settings.app_version, "name": settings.app_name}

    @app.middleware("http")
    async def revalidate_frontend_assets(request: Request, call_next):
        response = await call_next(request)
        if request.url.path == "/" or request.url.path.startswith("/static/"):
            response.headers["Cache-Control"] = "no-cache"
        return response

    @app.exception_handler(ValueError)
    async def invalid_value(request, exc):
        return JSONResponse(status_code=422, content={"detail": str(exc)})

    app.middleware("http")(require_loopback_client)
    return app


def _is_loopback_client(host: str | None) -> bool:
    if not host:
        return False
    try:
        address = ipaddress.ip_address(host)
    except ValueError:
        return host.casefold() in {"localhost", "testclient"}
    if isinstance(address, ipaddress.IPv6Address) and address.ipv4_mapped:
        address = address.ipv4_mapped
    return address.is_loopback


def _is_loopback_host(host: str | None) -> bool:
    if not host:
        return False
    h = host.split(":", 1)[0].strip("[]")
    try:
        address = ipaddress.ip_address(h)
        if isinstance(address, ipaddress.IPv6Address) and address.ipv4_mapped:
            address = address.ipv4_mapped
        return address.is_loopback
    except ValueError:
        return h.casefold() in {"localhost", "testserver", "testclient"}


async def require_loopback_client(request: Request, call_next):
    client_host = request.client.host if request.client else None
    trusted_proxies = {address.casefold() for address in settings.trusted_proxy_ips}
    is_trusted_proxy = bool(client_host and client_host.casefold() in trusted_proxies)

    if not _is_loopback_client(client_host) and not is_trusted_proxy:
        return JSONResponse(
            status_code=403,
            content={"detail": "PrintPilot is only available from the local machine"},
        )

    # 1. DNS Rebinding protection: validate Host header
    host_header = request.headers.get("host")
    if host_header and not is_trusted_proxy:
        if not _is_loopback_host(host_header):
            return JSONResponse(
                status_code=400,
                content={"detail": "Invalid Host header"},
            )

    # 2. CSRF protection on state-mutating requests
    if request.method in ("POST", "PUT", "PATCH", "DELETE"):
        sec_fetch_site = request.headers.get("sec-fetch-site")
        if sec_fetch_site == "cross-site":
            return JSONResponse(
                status_code=403,
                content={"detail": "Cross-site requests are forbidden"},
            )

        origin = request.headers.get("origin")
        if origin and not is_trusted_proxy:
            import urllib.parse
            parsed_origin = urllib.parse.urlparse(origin)
            origin_host = parsed_origin.netloc or parsed_origin.hostname or ""
            if not _is_loopback_host(origin_host):
                return JSONResponse(
                    status_code=403,
                    content={"detail": "Untrusted origin for cross-origin mutation"},
                )

    return await call_next(request)


app = create_app()
