use std::{convert::Infallible, net::IpAddr};

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use pp_domain::{
    printer_workspace::PrinterWorkspace,
    printers::{Printer, PrinterCommand, PrinterSnapshot},
};
use pp_service::{
    printer_cloud::{CloudInput, CloudResult},
    printers::{PrinterError, PrinterInput, PrinterService},
};

use crate::{error::ApiError, state::ApiState};

fn service(state: &ApiState) -> Result<&PrinterService, ApiError> {
    state.printers.as_ref().ok_or(ApiError::Internal)
}

pub(crate) fn error(error: PrinterError) -> ApiError {
    match error {
        PrinterError::NotFound => ApiError::NotFoundItem(error.to_string()),
        // Сбой системного хранилища и базы — это сбой ядра, а не ошибка ввода:
        // подробности уходят в журнал, наружу — обезличенный ответ.
        PrinterError::Store(_) | PrinterError::Vault => ApiError::internal(&error),
        other => ApiError::Printer {
            code: match other {
                PrinterError::Duplicate => "printer_duplicate",
                PrinterError::Authentication => "printer_authentication",
                PrinterError::Tls => "printer_tls",
                PrinterError::Network => "printer_network",
                PrinterError::Timeout => "printer_timeout",
                PrinterError::Unsupported => "printer_unsupported",
                PrinterError::Busy => "printer_busy",
                PrinterError::CameraOffline => "printer_camera_offline",
                PrinterError::CameraCode => "printer_camera_code",
                PrinterError::CameraTrust => "printer_camera_trust",
                _ => "validation_error",
            },
            message: other.to_string(),
        },
    }
}

pub(crate) async fn list(
    State(state): State<ApiState>,
) -> Result<Json<Vec<PrinterSnapshot>>, ApiError> {
    let snapshots = service(&state)?.subscribe();
    let result = snapshots.borrow().values().cloned().collect();
    Ok(Json(result))
}

pub(crate) async fn events(
    State(state): State<ApiState>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let snapshots = service(&state)?.subscribe();
    let stream = futures_util::stream::unfold(
        (snapshots, state.shutdown, true),
        |(mut snapshots, stop, first)| async move {
            if !first {
                tokio::select! {
                    _ = stop.cancelled() => return None,
                    changed = snapshots.changed() => changed.ok()?,
                }
            }
            let values: Vec<_> = snapshots.borrow_and_update().values().cloned().collect();
            let event = Event::default().json_data(values).ok()?;
            Some((Ok(event), (snapshots, stop, false)))
        },
    );
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub(crate) async fn create(
    State(state): State<ApiState>,
    input: Result<Json<PrinterInput>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Printer>, ApiError> {
    service(&state)?
        .save(None, body(input)?)
        .await
        .map(Json)
        .map_err(error)
}

pub(crate) async fn update(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<PrinterInput>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Printer>, ApiError> {
    service(&state)?
        .save(Some(id), body(input)?)
        .await
        .map(Json)
        .map_err(error)
}

pub(crate) async fn remove(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.remove(&id).await.map_err(error)?;
    if let Some(bridge) = &state.bridge {
        bridge.forget(&id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn reconnect(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.reconnect(&id).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn check(
    State(state): State<ApiState>,
    input: Result<Json<PrinterInput>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.check(body(input)?).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn discover(
    State(state): State<ApiState>,
) -> Result<Json<Vec<pp_domain::printers::DiscoveredPrinter>>, ApiError> {
    service(&state)?.discover().await.map(Json).map_err(error)
}

pub(crate) async fn certificate(
    State(state): State<ApiState>,
    Path(address): Path<IpAddr>,
) -> Result<Json<pp_domain::printers::PrinterCertificate>, ApiError> {
    service(&state)?
        .certificate(address)
        .await
        .map(Json)
        .map_err(error)
}

pub(crate) async fn cloud(
    State(state): State<ApiState>,
    input: Result<Json<CloudInput>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<CloudResult>, ApiError> {
    let cloud = state.cloud_login.as_ref().ok_or(ApiError::Internal)?;
    cloud
        .login(service(&state)?, body(input)?)
        .await
        .map(Json)
        .map_err(error)
}

pub(crate) async fn read(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<PrinterSnapshot>, ApiError> {
    service(&state)?.snapshot(&id).map(Json).map_err(error)
}

pub(crate) async fn command(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<PrinterCommand>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .command(&id, body(input)?)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn camera(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let frame = service(&state)?.camera_frame(&id).await.map_err(error)?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        frame,
    )
        .into_response())
}

/// Отпечаток сертификата камеры: показывается пользователю до доверия.
pub(crate) async fn camera_certificate(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<String>, ApiError> {
    service(&state)?
        .camera_certificate(&id)
        .await
        .map(Json)
        .map_err(error)
}

/// Подтверждение отпечатка: без него камера не отдаёт кадры.
pub(crate) async fn camera_trust(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<TrustInput>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let TrustInput { fingerprint } = body(input)?;
    service(&state)?
        .trust_camera(&id, &fingerprint)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrustInput {
    pub(crate) fingerprint: String,
}

pub(crate) async fn workspace(
    State(state): State<ApiState>,
) -> Result<Json<PrinterWorkspace>, ApiError> {
    service(&state)?.workspace().await.map(Json).map_err(error)
}

pub(crate) async fn save_workspace(
    State(state): State<ApiState>,
    input: Result<Json<PrinterWorkspace>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<PrinterWorkspace>, ApiError> {
    let workspace = body(input)?;
    workspace
        .validate()
        .map_err(|cause| ApiError::validation(cause.to_string()))?;
    let service = service(&state)?;
    service.save_workspace(&workspace).await.map_err(error)?;
    Ok(Json(workspace))
}

pub(crate) async fn reset_workspace(
    State(state): State<ApiState>,
) -> Result<Json<PrinterWorkspace>, ApiError> {
    let service = service(&state)?;
    service.reset_workspace().await.map_err(error)?;
    service.workspace().await.map(Json).map_err(error)
}

fn body<T>(input: Result<Json<T>, axum::extract::rejection::JsonRejection>) -> Result<T, ApiError> {
    input
        .map(|Json(value)| value)
        .map_err(|_| ApiError::validation("Некорректный формат запроса"))
}
