//! Встроенный ИИ-помощник.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use pp_service::assistant::{
    AssistantError, AssistantService, AssistantStatus, ChatReply, ChatTurn,
};
use serde::Deserialize;

use crate::error::ApiError;
use crate::state::ApiState;

fn service(state: &ApiState) -> Result<&AssistantService, ApiError> {
    state.assistant.as_ref().ok_or(ApiError::Internal)
}

fn error(error: AssistantError) -> ApiError {
    match error {
        AssistantError::Invalid(_) | AssistantError::UnknownModel(_) => {
            ApiError::validation(error.to_string())
        }
        AssistantError::Io(_) | AssistantError::Store(_) => ApiError::internal(&error),
        other => ApiError::Printer {
            code: "assistant_error",
            message: other.to_string(),
        },
    }
}

fn body<T>(input: Result<Json<T>, axum::extract::rejection::JsonRejection>) -> Result<T, ApiError> {
    input
        .map(|Json(value)| value)
        .map_err(|rejection| ApiError::validation(rejection.body_text()))
}

pub(crate) async fn status(
    State(state): State<ApiState>,
) -> Result<Json<AssistantStatus>, ApiError> {
    Ok(Json(service(&state)?.status().await))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelRequest {
    model: String,
}

pub(crate) async fn install(
    State(state): State<ApiState>,
    input: Result<Json<ModelRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .install(&body(input)?.model)
        .await
        .map_err(error)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChatRequest {
    model: String,
    messages: Vec<ChatTurn>,
    #[serde(default)]
    think: bool,
}

pub(crate) async fn chat(
    State(state): State<ApiState>,
    input: Result<Json<ChatRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<ChatReply>, ApiError> {
    let request = body(input)?;
    service(&state)?
        .chat(&request.model, &request.messages, request.think)
        .await
        .map(Json)
        .map_err(error)
}

pub(crate) async fn stop(State(state): State<ApiState>) -> Result<StatusCode, ApiError> {
    service(&state)?.stop().await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfirmRequest {
    approve: bool,
}

pub(crate) async fn confirm(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    input: Result<Json<ConfirmRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let approve = body(input)?.approve;
    let message = service(&state)?
        .confirm(&id, approve)
        .await
        .map_err(error)?;
    Ok(Json(serde_json::json!({ "message": message })))
}

pub(crate) async fn select(
    State(state): State<ApiState>,
    input: Result<Json<ModelRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .select(&body(input)?.model)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn remove_model(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.remove(&id).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchRequest {
    folder: Option<String>,
}

pub(crate) async fn search(
    State(state): State<ApiState>,
    input: Result<Json<SearchRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let found = service(&state)?
        .search(body(input)?.folder.as_deref())
        .await
        .map_err(error)?;
    Ok(Json(serde_json::json!({ "found": found })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FeedbackRequest {
    good: bool,
    correction: Option<String>,
}

pub(crate) async fn feedback(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    input: Result<Json<FeedbackRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let request = body(input)?;
    service(&state)?
        .feedback(id, request.good, request.correction.as_deref())
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn experience(
    State(state): State<ApiState>,
) -> Result<Json<Vec<pp_service::assistant::Episode>>, ApiError> {
    Ok(Json(service(&state)?.experience().await.map_err(error)?))
}

pub(crate) async fn forget_episode(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.forget_episode(id).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn transcribe(
    State(state): State<ApiState>,
    body: axum::body::Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let text = service(&state)?.transcribe(&body).await.map_err(error)?;
    Ok(Json(serde_json::json!({ "text": text })))
}

#[derive(Deserialize)]
pub(crate) struct FactInput {
    text: String,
}

pub(crate) async fn memory(
    State(state): State<ApiState>,
) -> Result<Json<Vec<pp_service::assistant::Fact>>, ApiError> {
    Ok(Json(service(&state)?.memory().await.map_err(error)?))
}

pub(crate) async fn remember(
    State(state): State<ApiState>,
    input: Result<Json<FactInput>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .remember(&body(input)?.text)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn edit_fact(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    input: Result<Json<FactInput>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .edit_fact(id, &body(input)?.text)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn forget(
    State(state): State<ApiState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.forget(Some(id)).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn forget_all(State(state): State<ApiState>) -> Result<StatusCode, ApiError> {
    service(&state)?.forget(None).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}
