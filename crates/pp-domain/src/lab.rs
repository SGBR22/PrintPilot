//! Лаборатория мастерской: проекты, заметки и записи экспериментов.
//!
//! Заметка и эксперимент — одна сущность (`Note`) с разным `kind`: у
//! эксперимента заполнены параметры («что меняли»), итог и оценка.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::spool::now_rfc3339;

/// Состояние проекта.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    /// Идея.
    #[default]
    Idea,
    /// В работе.
    Active,
    /// Готово.
    Done,
    /// В архиве.
    Archived,
}

impl ProjectStatus {
    /// Значение в базе.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idea => "idea",
            Self::Active => "active",
            Self::Done => "done",
            Self::Archived => "archived",
        }
    }

    /// Разбор значения из базы.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Idea, Self::Active, Self::Done, Self::Archived]
            .into_iter()
            .find(|status| status.as_str() == value)
    }
}

/// Данные проекта от клиента.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectInput {
    /// Название.
    pub name: String,
    /// Состояние.
    #[serde(default)]
    pub status: ProjectStatus,
    /// Описание.
    #[serde(default)]
    pub description: String,
    /// Срок.
    #[serde(default)]
    pub due_date: Option<chrono::NaiveDate>,
    /// Теги.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Пути к файлам моделей на диске (3MF, STL, STEP); файлы не копируются.
    #[serde(default)]
    pub files: Vec<String>,
    /// Катушки склада, которые идут на проект.
    #[serde(default)]
    pub spool_ids: Vec<String>,
}

/// Сохранённый проект.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Project {
    /// Идентификатор (UUID v4).
    pub id: String,
    /// Название.
    pub name: String,
    /// Состояние.
    pub status: ProjectStatus,
    /// Описание.
    pub description: String,
    /// Срок (`YYYY-MM-DD`).
    pub due_date: Option<String>,
    /// Теги.
    pub tags: Vec<String>,
    /// Пути к файлам моделей.
    pub files: Vec<String>,
    /// Катушки склада.
    pub spool_ids: Vec<String>,
    /// Когда создан (RFC 3339).
    pub created_at: String,
    /// Когда изменён (RFC 3339).
    pub updated_at: String,
}

impl Project {
    /// Новый проект из проверенных данных.
    pub fn create(input: ProjectInput) -> Result<Self, DomainError> {
        let now = now_rfc3339();
        Self::fill(uuid::Uuid::new_v4().to_string(), now.clone(), now, input)
    }

    /// Те же id и дата создания, новые данные.
    pub fn replace(self, input: ProjectInput) -> Result<Self, DomainError> {
        Self::fill(self.id, self.created_at, now_rfc3339(), input)
    }

    fn fill(
        id: String,
        created_at: String,
        updated_at: String,
        input: ProjectInput,
    ) -> Result<Self, DomainError> {
        Ok(Self {
            id,
            name: text("name", &input.name, 1, 120)?,
            status: input.status,
            description: text("description", &input.description, 0, 4_000)?,
            due_date: input.due_date.map(|date| date.to_string()),
            tags: tags(input.tags)?,
            files: list("files", input.files, 20, 500)?,
            spool_ids: list("spool_ids", input.spool_ids, 50, 64)?,
            created_at,
            updated_at,
        })
    }
}

/// Вид записи.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    /// Заметка.
    #[default]
    Note,
    /// Запись эксперимента или калибровки.
    Experiment,
}

impl NoteKind {
    /// Значение в базе.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Experiment => "experiment",
        }
    }

    /// Разбор значения из базы.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Note, Self::Experiment]
            .into_iter()
            .find(|kind| kind.as_str() == value)
    }
}

/// Данные заметки или эксперимента от клиента.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteInput {
    /// Вид записи.
    #[serde(default)]
    pub kind: NoteKind,
    /// Заголовок.
    pub title: String,
    /// Текст (Markdown показывается как обычный текст).
    #[serde(default)]
    pub body: String,
    /// Теги.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Проект.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Принтер.
    #[serde(default)]
    pub printer_id: Option<String>,
    /// Катушка.
    #[serde(default)]
    pub spool_id: Option<String>,
    /// Что меняли: параметр → значение («температура сопла» → «240»).
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Итог эксперимента.
    #[serde(default)]
    pub result: String,
    /// Оценка 1–5.
    #[serde(default)]
    pub rating: Option<u8>,
}

/// Сохранённая заметка или эксперимент.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    /// Идентификатор (UUID v4).
    pub id: String,
    /// Вид записи.
    pub kind: NoteKind,
    /// Заголовок.
    pub title: String,
    /// Текст.
    pub body: String,
    /// Теги.
    pub tags: Vec<String>,
    /// Проект.
    pub project_id: Option<String>,
    /// Принтер.
    pub printer_id: Option<String>,
    /// Катушка.
    pub spool_id: Option<String>,
    /// Что меняли.
    pub params: BTreeMap<String, String>,
    /// Итог.
    pub result: String,
    /// Оценка 1–5.
    pub rating: Option<u8>,
    /// Когда создана (RFC 3339).
    pub created_at: String,
    /// Когда изменена (RFC 3339).
    pub updated_at: String,
}

impl Note {
    /// Новая запись из проверенных данных.
    pub fn create(input: NoteInput) -> Result<Self, DomainError> {
        let now = now_rfc3339();
        Self::fill(uuid::Uuid::new_v4().to_string(), now.clone(), now, input)
    }

    /// Те же id и дата создания, новые данные.
    pub fn replace(self, input: NoteInput) -> Result<Self, DomainError> {
        Self::fill(self.id, self.created_at, now_rfc3339(), input)
    }

    fn fill(
        id: String,
        created_at: String,
        updated_at: String,
        input: NoteInput,
    ) -> Result<Self, DomainError> {
        if input.params.len() > 20 {
            return Err(invalid("params", "не больше 20 параметров".into()));
        }
        let mut params = BTreeMap::new();
        for (key, value) in input.params {
            params.insert(
                text("params", &key, 1, 40)?,
                text("params", &value, 0, 100)?,
            );
        }
        if input
            .rating
            .is_some_and(|rating| !(1..=5).contains(&rating))
        {
            return Err(invalid("rating", "оценка от 1 до 5".into()));
        }
        Ok(Self {
            id,
            kind: input.kind,
            title: text("title", &input.title, 1, 200)?,
            body: text("body", &input.body, 0, 20_000)?,
            tags: tags(input.tags)?,
            project_id: reference("project_id", input.project_id)?,
            printer_id: reference("printer_id", input.printer_id)?,
            spool_id: reference("spool_id", input.spool_id)?,
            params,
            result: text("result", &input.result, 0, 2_000)?,
            rating: input.rating,
            created_at,
            updated_at,
        })
    }
}

fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidLab { field, reason }
}

fn text(field: &'static str, value: &str, min: usize, max: usize) -> Result<String, DomainError> {
    let value = value.trim();
    let length = value.chars().count();
    if length < min {
        return Err(invalid(field, "поле не заполнено".into()));
    }
    if length > max {
        return Err(invalid(field, format!("не длиннее {max} символов")));
    }
    Ok(value.to_owned())
}

fn list(
    field: &'static str,
    values: Vec<String>,
    count: usize,
    max: usize,
) -> Result<Vec<String>, DomainError> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = text(field, &value, 1, max)?;
        if !out.contains(&value) {
            out.push(value);
        }
    }
    if out.len() > count {
        return Err(invalid(field, format!("не больше {count} значений")));
    }
    Ok(out)
}

fn tags(values: Vec<String>) -> Result<Vec<String>, DomainError> {
    let values = values
        .into_iter()
        .filter(|tag| !tag.trim().is_empty())
        .collect();
    list("tags", values, 12, 32)
}

fn reference(field: &'static str, value: Option<String>) -> Result<Option<String>, DomainError> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(id) => text(field, id, 1, 64).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str) -> NoteInput {
        NoteInput {
            kind: NoteKind::Experiment,
            title: title.into(),
            body: String::new(),
            tags: vec![" abs ".into(), "abs".into(), "  ".into()],
            project_id: Some("  ".into()),
            printer_id: None,
            spool_id: None,
            params: BTreeMap::from([("сопло".into(), "240".into())]),
            result: "держит".into(),
            rating: Some(4),
        }
    }

    #[test]
    fn note_is_trimmed_and_deduplicated() {
        let created = Note::create(note("  Тест ABS ")).expect("valid");
        assert_eq!(created.title, "Тест ABS");
        assert_eq!(created.tags, ["abs"]);
        assert_eq!(created.project_id, None);
        let again = created.clone().replace(note("Второй")).expect("valid");
        assert_eq!(
            (again.id, again.created_at),
            (created.id, created.created_at)
        );
    }

    #[test]
    fn invalid_note_is_rejected() {
        assert!(Note::create(note("   ")).is_err());
        let mut bad = note("x");
        bad.rating = Some(6);
        assert!(Note::create(bad).is_err());
        let mut many = note("x");
        many.params = (0..21).map(|i| (i.to_string(), String::new())).collect();
        assert!(Note::create(many).is_err());
    }

    #[test]
    fn status_round_trips() {
        for status in [
            ProjectStatus::Idea,
            ProjectStatus::Active,
            ProjectStatus::Done,
            ProjectStatus::Archived,
        ] {
            assert_eq!(ProjectStatus::parse(status.as_str()), Some(status));
        }
        assert_eq!(ProjectStatus::parse("nope"), None);
    }
}
