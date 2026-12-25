//! Лаборатория мастерской: проекты, заметки и записи экспериментов.
//!
//! Заметка и эксперимент — одна сущность (`Note`) с разным `kind`: у
//! эксперимента заполнены параметры («что меняли»), итог и оценка.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::lab_plan::PrintPlan;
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

/// Шаг сборки.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildStep {
    /// Что сделать.
    pub text: String,
    /// Шаг выполнен.
    pub done: bool,
    /// Картинка шага: путь внутри папки проекта.
    pub image: String,
}

/// Соединение электрической схемы.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wire {
    /// Откуда: «ESP32 · GPIO5».
    pub from: String,
    /// Куда: «Драйвер · STEP».
    pub to: String,
    /// Цвет провода (`#RRGGBB`) или пусто.
    pub color: String,
    /// Сечение, разъём, напряжение.
    pub note: String,
}

/// Деталь или покупное изделие.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Part {
    /// Название.
    pub name: String,
    /// Сколько нужно.
    pub qty: u32,
    /// Размер, ссылка, где лежит.
    pub note: String,
    /// Есть всё нужное. Приложение 0.9 на телефоне меняет только эту отметку.
    pub have: bool,
    /// Сколько есть; `None` — данные до 0.10, где была только отметка.
    pub have_qty: Option<u32>,
    /// Ссылка на магазин.
    pub url: String,
}

impl Part {
    /// Сколько есть на все комплекты. Отметка главнее числа: прежний клиент
    /// присылает число обратно, не зная о нём.
    #[must_use]
    pub fn owned(&self, sets: u32) -> u32 {
        let need = self.qty.saturating_mul(sets);
        let known = self.have_qty.unwrap_or(if self.have { need } else { 0 });
        match (self.have, known >= need) {
            (true, false) => need,
            (false, true) => 0,
            _ => known,
        }
    }
}

impl Default for Part {
    fn default() -> Self {
        Self {
            name: String::new(),
            qty: 1,
            note: String::new(),
            have: false,
            have_qty: None,
            url: String::new(),
        }
    }
}

/// Файл, который пользователь убрал из проекта: снова его не предлагают.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HiddenFile {
    /// Путь от папки проекта.
    pub file: String,
    /// Номер пластины.
    pub plate: Option<u32>,
}

/// Место детали в 3D-сборке. Целые десятые доли: миллиметра и градуса.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScenePart {
    /// Деталь плана печати (`PlanItem::id`).
    pub item: String,
    /// Какая по счёту из одинаковых, с нуля.
    pub copy: u32,
    /// Положение X, Y, Z.
    pub position: [i32; 3],
    /// Поворот вокруг X, Y, Z.
    pub rotation: [i32; 3],
}

/// Содержание проекта: всё, что нужно, чтобы собрать вещь ещё раз.
///
/// Файлы не копируются: папка остаётся у пользователя, здесь лежат пути
/// относительно неё.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectDetails {
    /// Папка проекта на диске.
    pub folder: String,
    /// Обложка.
    pub cover: String,
    /// Схема сборки.
    pub assembly_file: String,
    /// Электрическая схема.
    pub wiring_file: String,
    /// Шаги сборки по порядку.
    pub steps: Vec<BuildStep>,
    /// Соединения.
    pub wires: Vec<Wire>,
    /// Детали.
    pub parts: Vec<Part>,
    /// Убранные файлы.
    pub hidden: Vec<HiddenFile>,
    /// 3D-сборка: детали, которые пользователь поставил сам.
    pub scene: Vec<ScenePart>,
}

impl ProjectDetails {
    /// Содержание из базы: у данных до 0.10 число считается по отметке.
    pub fn count_owned(&mut self, sets: u32) {
        for part in &mut self.parts {
            part.have_qty = Some(part.owned(sets));
        }
    }

    fn checked(self, sets: u32) -> Result<Self, DomainError> {
        let file = |value: &str| text("details", value, 0, 500);
        if self.steps.len() > 200
            || self.wires.len() > 300
            || self.parts.len() > 300
            || self.hidden.len() > 1_000
            || self.scene.len() > 500
        {
            return Err(invalid("details", "слишком длинный список".into()));
        }
        Ok(Self {
            // Из проводника путь копируется в кавычках.
            folder: text("folder", self.folder.trim().trim_matches('"'), 0, 500)?,
            cover: file(&self.cover)?,
            assembly_file: file(&self.assembly_file)?,
            wiring_file: file(&self.wiring_file)?,
            steps: self
                .steps
                .into_iter()
                // Пустые строки остаются от незаконченной правки: их не храним.
                .filter(|step| !(step.text.trim().is_empty() && step.image.is_empty()))
                .map(|step| {
                    Ok(BuildStep {
                        text: text("steps", &step.text, 0, 1_000)?,
                        done: step.done,
                        image: file(&step.image)?,
                    })
                })
                .collect::<Result<_, DomainError>>()?,
            wires: self
                .wires
                .into_iter()
                .filter(|wire| {
                    [&wire.from, &wire.to, &wire.note]
                        .iter()
                        .any(|value| !value.trim().is_empty())
                })
                .map(|wire| {
                    if !wire.color.is_empty() && !is_hex(&wire.color) {
                        return Err(invalid("wires", "цвет провода — #RRGGBB".into()));
                    }
                    Ok(Wire {
                        from: text("wires", &wire.from, 0, 120)?,
                        to: text("wires", &wire.to, 0, 120)?,
                        color: wire.color,
                        note: text("wires", &wire.note, 0, 200)?,
                    })
                })
                .collect::<Result<_, DomainError>>()?,
            parts: self
                .parts
                .into_iter()
                .filter(|part| !(part.name.trim().is_empty() && part.note.trim().is_empty()))
                .map(|part| {
                    if !(1..=9_999).contains(&part.qty) {
                        return Err(invalid("parts", "количество от 1 до 9999".into()));
                    }
                    let url = text("parts", &part.url, 0, 500)?;
                    let link = url.to_lowercase();
                    if !url.is_empty()
                        && !link.starts_with("https://")
                        && !link.starts_with("http://")
                    {
                        return Err(invalid(
                            "parts",
                            "ссылка должна начинаться с http:// или https://".into(),
                        ));
                    }
                    let owned = part.owned(sets);
                    Ok(Part {
                        have: owned >= part.qty.saturating_mul(sets),
                        have_qty: Some(owned),
                        url,
                        name: text("parts", &part.name, 0, 200)?,
                        qty: part.qty,
                        note: text("parts", &part.note, 0, 300)?,
                    })
                })
                .collect::<Result<_, DomainError>>()?,
            hidden: self
                .hidden
                .into_iter()
                .map(|hidden| {
                    Ok(HiddenFile {
                        file: text("details", &hidden.file, 1, 500)?,
                        ..hidden
                    })
                })
                .collect::<Result<_, DomainError>>()?,
            scene: self
                .scene
                .into_iter()
                .map(|part| ScenePart {
                    position: part.position.map(|value| value.clamp(-100_000, 100_000)),
                    rotation: part.rotation.map(|value| value.clamp(-3_600, 3_600)),
                    ..part
                })
                .collect(),
        })
    }
}

fn is_hex(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit())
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
    /// Содержание; не передано — у существующего проекта остаётся прежним.
    #[serde(default)]
    pub details: Option<ProjectDetails>,
    /// План печати; не передан — остаётся прежним (приложение 0.9 о нём не знает).
    #[serde(default)]
    pub plan: Option<PrintPlan>,
}

/// Сохранённый проект.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    /// Папка, сборка, электрика и детали.
    pub details: ProjectDetails,
    /// План печати.
    pub plan: PrintPlan,
    /// Когда создан (RFC 3339).
    pub created_at: String,
    /// Когда изменён (RFC 3339).
    pub updated_at: String,
}

impl Project {
    /// Новый проект из проверенных данных.
    pub fn create(input: ProjectInput) -> Result<Self, DomainError> {
        let now = now_rfc3339();
        let id = uuid::Uuid::new_v4().to_string();
        Self::fill(id, now.clone(), now, input, &PrintPlan::default())
    }

    /// Те же id и дата создания, новые данные.
    pub fn replace(self, mut input: ProjectInput) -> Result<Self, DomainError> {
        let sets = input
            .plan
            .get_or_insert_with(|| self.plan.clone())
            .sets
            .max(1);
        let old = &self.details.parts;
        let details = input.details.get_or_insert_with(|| self.details.clone());
        for part in &mut details.parts {
            // Отметку не трогали, изменилось только нужное число: верить `have_qty`.
            if let Some(known) = part.have_qty
                && old.iter().any(|old| {
                    (&old.name, old.have, old.have_qty) == (&part.name, part.have, part.have_qty)
                })
            {
                part.have = known >= part.qty.saturating_mul(sets);
            }
        }
        Self::fill(self.id, self.created_at, now_rfc3339(), input, &self.plan)
    }

    /// «Собрать ещё раз»: то же содержание без отметок, срока и печатей.
    pub fn copy(&self, name: String) -> Result<Self, DomainError> {
        let mut details = self.details.clone();
        for step in &mut details.steps {
            step.done = false;
        }
        for part in &mut details.parts {
            part.have = false;
            part.have_qty = Some(0);
        }
        Self::create(ProjectInput {
            name,
            status: ProjectStatus::Idea,
            description: self.description.clone(),
            due_date: None,
            tags: self.tags.clone(),
            files: self.files.clone(),
            spool_ids: self.spool_ids.clone(),
            details: Some(details),
            plan: Some(self.plan.clone().blank_copy()),
        })
    }

    fn fill(
        id: String,
        created_at: String,
        updated_at: String,
        input: ProjectInput,
        previous: &PrintPlan,
    ) -> Result<Self, DomainError> {
        let plan = input.plan.unwrap_or_default().checked(previous)?;
        let mut details = input.details.unwrap_or_default();
        // Деталь удалили — из сборки она уходит сама.
        details
            .scene
            .retain(|part| plan.items.iter().any(|item| item.id == part.item));
        Ok(Self {
            id,
            name: text("name", &input.name, 1, 120)?,
            status: input.status,
            description: text("description", &input.description, 0, 4_000)?,
            due_date: input.due_date.map(|date| date.to_string()),
            tags: tags(input.tags)?,
            files: list("files", input.files, 20, 500)?,
            spool_ids: list("spool_ids", input.spool_ids, 50, 64)?,
            details: details.checked(plan.sets)?,
            plan,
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

pub(crate) fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidLab { field, reason }
}

pub(crate) fn text(
    field: &'static str,
    value: &str,
    min: usize,
    max: usize,
) -> Result<String, DomainError> {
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

    fn project(details: Option<ProjectDetails>) -> ProjectInput {
        ProjectInput {
            name: "Лампа".into(),
            status: ProjectStatus::Active,
            description: String::new(),
            due_date: None,
            tags: Vec::new(),
            files: Vec::new(),
            spool_ids: Vec::new(),
            details,
            plan: None,
        }
    }

    #[test]
    fn owned_parts_understand_old_and_new_clients() {
        let part = |have, have_qty| Part {
            qty: 10,
            have,
            have_qty,
            ..Part::default()
        };
        assert_eq!(part(true, None).owned(2), 20, "данные 0.9");
        assert_eq!(part(false, Some(6)).owned(1), 6);
        assert_eq!(
            part(true, Some(6)).owned(1),
            10,
            "телефон 0.9 отметил «есть»"
        );
        assert_eq!(
            part(false, Some(10)).owned(1),
            0,
            "телефон 0.9 снял отметку"
        );
        let details = |url: &str| ProjectDetails {
            parts: vec![Part {
                name: "Винт".into(),
                url: url.into(),
                ..part(true, None)
            }],
            ..ProjectDetails::default()
        };
        let saved = Project::create(project(Some(details("https://shop/1")))).expect("valid");
        assert_eq!(saved.details.parts[0].have_qty, Some(10));
        assert!(Project::create(project(Some(details("javascript:alert(1)")))).is_err());
        // Второй комплект: винтов по-прежнему 10, а не 20.
        let mut two = project(None);
        two.plan = Some(PrintPlan {
            sets: 2,
            ..PrintPlan::default()
        });
        let more = saved.clone().replace(two).expect("two sets");
        let part = &more.details.parts[0];
        assert_eq!((part.have, part.have_qty), (false, Some(10)));
        let copy = saved.copy("Лампа 2".into()).expect("copy");
        assert_eq!(
            (copy.details.parts[0].have, copy.status),
            (false, ProjectStatus::Idea)
        );
        assert_ne!(copy.id, saved.id);
    }

    #[test]
    fn details_are_checked_and_survive_an_edit_without_them() {
        let details = ProjectDetails {
            folder: " \"Z:\\Лампа\" ".into(),
            steps: vec![
                BuildStep {
                    text: " Впаять втулки ".into(),
                    ..BuildStep::default()
                },
                BuildStep::default(),
            ],
            ..ProjectDetails::default()
        };
        let created = Project::create(project(Some(details))).expect("valid");
        assert_eq!(created.details.folder, "Z:\\Лампа");
        assert_eq!(created.details.steps.len(), 1, "пустая строка отброшена");
        assert_eq!(created.details.steps[0].text, "Впаять втулки");
        let edited = created.clone().replace(project(None)).expect("valid");
        assert_eq!(edited.details, created.details);

        for bad in [
            ProjectDetails {
                parts: vec![Part {
                    name: "Винт".into(),
                    qty: 0,
                    ..Part::default()
                }],
                ..ProjectDetails::default()
            },
            ProjectDetails {
                wires: vec![Wire {
                    from: "GPIO5".into(),
                    color: "red".into(),
                    ..Wire::default()
                }],
                ..ProjectDetails::default()
            },
        ] {
            assert!(Project::create(project(Some(bad))).is_err());
        }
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
