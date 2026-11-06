# PrintPilot Product Roadmap

## Vision
PrintPilot is an intuitive, self-hosted 3D printing workshop cockpit, filament spool vault, and fleet maintenance tracker designed for single-operator makers and small print farms.

---

## Releases & Milestones

The current application/package version is recorded in `VERSION` and `pyproject.toml`. Roadmap headings describe feature milestones and do not by themselves indicate the current installed version.

### v0.3.0 (Fleet Telemetry & OctoPrint/Moonraker Integration) - Completed
- [x] **Moonraker (Klipper) Live Polling**: Telemetry extraction via `/server/info` and `/printer/objects/query` (hotend/bed temps, targets, progress, current filename, operational state).
- [x] **OctoPrint Integration**: Support for `/api/printer` and `/api/job` with API key authentication and temperature/progress parsing.
- [x] **Printer Telemetry Synchronization Engine**: Unified `sync_printer_telemetry` updating printer status, temperatures, progress, and `last_seen` in SQLite.
- [x] **Connection Diagnostics API**: `POST /api/v1/printers/{id}/test-connection` and `POST /api/v1/printers/{id}/sync`.
- [x] **Telegram Bot API Notifier**: Native HTML formatted messages with Zero-Proxy Shield loopback bypass.
- [x] **Generic Webhook Dispatcher**: Standardized JSON payload delivery for home automation and Discord/Slack integrations.
- [x] **Event Triggers**: Automated alerts on print completion, low filament (<150g), and overdue maintenance intervals.
- [x] **Notification Settings API**: `GET & POST /api/v1/settings/notifications` and `POST /api/v1/notifications/test`.

### v0.2.0 (Enhanced Slicer & Analytics)
- [x] **Fast G-Code & 3MF Seeker Engine**: Seeker pattern reading first/last 64 KB without full file buffering.
- [x] **Multi-Slicer Compatibility**: Comprehensive support for OrcaSlicer, Bambu Studio, PrusaSlicer, SuperSlicer, and Cura.
- [x] **Multi-Material Spool Assignment**: Multi-filament array parsing, AMS/MMU slot splitting, and smart spool assignment by material and Euclidean RGB color distance.
- [x] **Thumbnail Extraction**: Embedded G-code and 3MF preview extraction into Base64 Data URLs.
- [x] **Atomic Multi-Spool Deduction**: Unified transaction deductions across multiple spools with machine depreciation accounting.
- [x] **Preflight Inspection API**: `POST /api/v1/preflight/parse` endpoint for seamless slicer integration.

### v0.4.0 (Home Server & Edge Containerization)
- [x] Dockerfile and `docker-compose.yml` for a self-hosted Linux deployment with persistent data and healthchecks.
- [x] Caddy HTTPS reverse proxy with Basic Auth; app port remains private to the Docker network.
- [ ] Published multi-arch image (`linux/amd64`, `linux/arm64` for Raspberry Pi 4/5).
- [ ] Zero-conf reverse proxy support (Traefik, Nginx Proxy Manager, Cloudflare Tunnels).
- [ ] Bambu LAN protocol adapter and confirmed print-event synchronization.

### v1.0.0 (Production Stable & Multi-User Farm Edition)
- [ ] Multi-user role-based access control (Maker, Operator, Admin).
- [ ] Order management & client quoting engine for commercial print hubs.
- [x] Local JSON backup/restore with validation and a recovery snapshot.
- [ ] Encrypted cloud snapshot sync.
- [ ] Comprehensive REST API v1 documentation and OpenAPI SDK generation.

## Studio update — 2026-11-01

Completed: server-side costing, editable tariffs, stock and maintenance history, validated backups, schema versioning and Studio interface. See [STUDIO_UPDATE.md](STUDIO_UPDATE.md).
