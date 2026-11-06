# ADR 0001: Architecture Selection for PrintPilot

## Status
Accepted

## Date
2026-10-24

## Context
3D printer enthusiasts and small farm operators need a lightweight, reliable, local-first system to manage filament inventory, track printer maintenance intervals, and log print jobs with accurate material and cost accounting. Most existing solutions either require heavy cloud dependencies, bloated Docker setups for basic tasks, or lack specialized 3D printing maintenance mechanics (e.g. dual interval tracking by runtime hours AND calendar days).

## Decision
We select **FastAPI + SQLModel + SQLite** as the core backend architecture:
1. **Language & Framework**: Python 3.11+ with FastAPI. Provides high performance, asynchronous I/O capability, automatic OpenAPI/Swagger documentation, and minimal boilerplate.
2. **Data Layer**: SQLModel (combining SQLAlchemy 2.0 and Pydantic v2). Enables single-source-of-truth schema definitions for both database tables and API serialization/validation without schema duplication.
3. **Storage Engine**: Embedded SQLite file with WAL mode enabled. Eliminates external database server overhead, allows instant local backups (file copy), and delivers sub-millisecond query latencies.
4. **Service Architecture**: Layered architecture:
   - `core/models.py`: Declarative domain models.
   - `core/database.py`: Session lifecycle, migration hooks, and demo seeds.
   - `services/`: Pure business logic (spool accounting, maintenance status calculations, job cost calculation).
   - `api/routes.py`: HTTP REST controllers.
5. **Deployment & Packaging**: Single-command execution via `run.bat` / `run.ps1` with desktop shortcut capability for desktop users, cleanly portable to Docker in v0.4.0.

## Consequences
- **Positive**:
  - Zero external database setup needed for users.
  - Type-safe domain models shared between ORM and API validation.
  - Very fast startup time (< 1s).
  - Easy testing with in-memory SQLite fixtures (`sqlite:///:memory:`).
- **Negative**:
  - Concurrent writes are limited by SQLite write lock (acceptable for desktop and small farm use cases; can be migrated to PostgreSQL in v1.0.0 if multi-node concurrency is required).
