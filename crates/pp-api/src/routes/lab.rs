//! Маршруты лаборатории: проекты, заметки и эксперименты.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use pp_domain::lab::{Note, NoteInput, ProjectInput};
use pp_service::lab::EditGuard;
use pp_service::lab_files::FolderView;
use pp_service::lab_prints::{FoundPlate, PrintInbox, PrintInput, ProjectPrints, ShoppingItem};
use pp_service::{NoteFilter, ProjectView};
use serde::Deserialize;

use crate::error::ApiError;
use crate::lan::FromPhone;
use crate::state::ApiState;

fn body<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    input
        .map(|Json(value)| value)
        .map_err(|rejection| ApiError::validation(rejection.body_text()))
}

/// Все проекты с итогами.
pub async fn projects(State(state): State<ApiState>) -> Result<Json<Vec<ProjectView>>, ApiError> {
    Ok(Json(state.lab.projects().await?))
}

/// Новый проект.
pub async fn create_project(
    State(state): State<ApiState>,
    phone: Option<Extension<FromPhone>>,
    headers: HeaderMap,
    input: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let input = body(input)?;
    let folder = input
        .details
        .as_ref()
        .is_some_and(|details| !details.folder.trim().is_empty());
    if phone.is_some() && folder {
        return Err(ApiError::validation("папку проекта выбирают на компьютере"));
    }
    let view = state
        .lab
        .create_project_as(super::new_id(&headers)?, input)
        .await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Изменение проекта.
pub async fn update_project(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    phone: Option<Extension<FromPhone>>,
    headers: HeaderMap,
    input: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<Json<ProjectView>, ApiError> {
    let guard = EditGuard {
        base: super::base(&headers),
        keep_folder: phone.is_some(),
    };
    Ok(Json(
        state.lab.update_project(&id, body(input)?, guard).await?,
    ))
}

/// Удаление проекта (заметки остаются).
pub async fn remove_project(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.lab.remove_project(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Файл внутри папки проекта.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileInput {
    /// Путь от папки проекта; без него — сама папка.
    path: Option<String>,
}

/// Файлы в папке проекта.
pub async fn files(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<FolderView>, ApiError> {
    Ok(Json(state.lab.files(&id).await?))
}

/// Какая картинка нужна.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageQuery {
    /// Путь от папки проекта.
    path: String,
    /// Номер пластины, если это файл печати.
    plate: Option<u32>,
}

/// Картинка из папки проекта или картинка пластины из файла печати.
pub async fn image(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(file): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let (mime, bytes) = match file.plate {
        Some(plate) => (
            "image/png",
            state.lab.plate_image(&id, file.path, plate).await?,
        ),
        None => state.lab.image(&id, file.path).await?,
    };
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, bytes).into_response())
}

/// Модель для 3D-просмотра: `f32` по девять на треугольник.
pub async fn mesh(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Query(file): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let bytes = state.lab.mesh(&id, file.path, file.plate).await?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}

/// Файлы печати в папке проекта по пластинам.
pub async fn plates(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<FoundPlate>>, ApiError> {
    Ok(Json(state.lab.plates(&id).await?))
}

/// Печати проекта и подходящие ему.
pub async fn project_prints(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<ProjectPrints>, ApiError> {
    Ok(Json(state.lab.prints(&id).await?))
}

/// Название копии проекта.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyInput {
    /// Название.
    name: String,
}

/// «Собрать ещё раз».
pub async fn copy_project(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    input: Result<Json<CopyInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let view = state
        .lab
        .copy_project(&id, super::new_id(&headers)?, body(input)?.name)
        .await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Вопросы по печатям и привязки.
pub async fn prints(State(state): State<ApiState>) -> Result<Json<PrintInbox>, ApiError> {
    Ok(Json(state.lab.inbox().await?))
}

/// Решение по печати: проект, «ничья», число годных.
pub async fn set_print(
    State(state): State<ApiState>,
    Path(job_id): Path<String>,
    headers: HeaderMap,
    input: Result<Json<PrintInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    state
        .lab
        .set_print(&job_id, body(input)?, super::base(&headers))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Общий список покупок.
pub async fn shopping(State(state): State<ApiState>) -> Result<Json<Vec<ShoppingItem>>, ApiError> {
    Ok(Json(state.lab.shopping().await?))
}

/// Открывает папку проекта или файл из неё в системе.
pub async fn open(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<FileInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    state.lab.open(&id, body(input)?.path).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Заметки и эксперименты по отбору.
pub async fn notes(
    State(state): State<ApiState>,
    Query(filter): Query<NoteFilter>,
) -> Result<Json<Vec<Note>>, ApiError> {
    Ok(Json(state.lab.notes(&filter).await?))
}

/// Новая заметка или эксперимент.
pub async fn create_note(
    State(state): State<ApiState>,
    headers: HeaderMap,
    input: Result<Json<NoteInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let note = state
        .lab
        .create_note_as(super::new_id(&headers)?, body(input)?)
        .await?;
    Ok((StatusCode::CREATED, Json(note)))
}

/// Изменение заметки.
pub async fn update_note(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    input: Result<Json<NoteInput>, JsonRejection>,
) -> Result<Json<Note>, ApiError> {
    Ok(Json(
        state
            .lab
            .update_note(&id, body(input)?, super::base(&headers))
            .await?,
    ))
}

/// Удаление заметки.
pub async fn remove_note(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.lab.remove_note(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
