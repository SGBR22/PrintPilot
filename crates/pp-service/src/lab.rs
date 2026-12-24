//! Сценарии лаборатории: проекты, заметки, эксперименты и поиск по ним.
//!
//! Итоги проекта считаются по привязанным катушкам склада: сколько пластика
//! с них ушло и сколько это стоило. Часы печати появятся вместе с историей
//! печати (#67).

use std::collections::BTreeMap;

use pp_domain::lab::{Note, NoteInput, NoteKind, Project, ProjectInput};
use pp_domain::{Currency, DomainError, Money, Spool};
use pp_store::{lab, printers, spools};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::error::ServiceError;
use crate::lab_files::{self, FolderView};

/// Итоги проекта по привязанным катушкам.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ProjectTotals {
    /// Сколько пластика ушло с катушек проекта, г.
    pub used_g: i64,
    /// Сколько осталось на них, г.
    pub remaining_g: i64,
    /// Стоимость ушедшего пластика по валютам.
    pub spent: Vec<Money>,
}

/// Проект с итогами.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectView {
    /// Поля проекта как есть.
    #[serde(flatten)]
    pub project: Project,
    /// Итоги по катушкам.
    pub totals: ProjectTotals,
}

/// Отбор заметок.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NoteFilter {
    /// Слова поиска.
    pub q: Option<String>,
    /// Только заметки или только эксперименты.
    pub kind: Option<NoteKind>,
    /// Только записи проекта.
    pub project_id: Option<String>,
}

/// Найденное по запросу.
#[derive(Debug, Clone, Serialize)]
pub struct LabFound {
    /// Проекты.
    pub projects: Vec<ProjectView>,
    /// Заметки и эксперименты.
    pub notes: Vec<Note>,
}

/// Сервис лаборатории.
#[derive(Debug, Clone)]
pub struct LabService {
    pool: SqlitePool,
    /// Правки идут по одной: иначе две проверки версии прошли бы одновременно.
    writing: std::sync::Arc<tokio::sync::Mutex<()>>,
}

/// Ограничения правки проекта.
#[derive(Debug, Clone, Copy, Default)]
pub struct EditGuard<'a> {
    /// `updated_at` записи, которую открыл клиент.
    pub base: Option<&'a str>,
    /// Менять папку нельзя: с телефона это открыло бы любой каталог диска.
    pub keep_folder: bool,
}

fn same_version(base: Option<&str>, current: &str) -> Result<(), DomainError> {
    if base.is_some_and(|base| base != current) {
        return Err(DomainError::Conflict);
    }
    Ok(())
}

impl LabService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            writing: std::sync::Arc::default(),
        }
    }

    /// Все проекты с итогами.
    pub async fn projects(&self) -> Result<Vec<ProjectView>, ServiceError> {
        let stock = spools::list(&self.pool).await?;
        Ok(lab::projects(&self.pool)
            .await?
            .into_iter()
            .map(|project| view(project, &stock))
            .collect())
    }

    /// Новый проект.
    pub async fn create_project(&self, input: ProjectInput) -> Result<ProjectView, ServiceError> {
        self.create_project_as(None, input).await
    }

    /// Новый проект с идентификатором клиента: повтор не создаёт второй.
    pub async fn create_project_as(
        &self,
        id: Option<String>,
        input: ProjectInput,
    ) -> Result<ProjectView, ServiceError> {
        let _writing = self.writing.lock().await;
        let mut project = Project::create(input)?;
        if let Some(id) = id {
            if lab::project(&self.pool, &id).await?.is_some() {
                return self.project(&id).await;
            }
            project.id = id;
        }
        lab::save_project(&self.pool, &project).await?;
        self.project(&project.id).await
    }

    /// Изменяет проект.
    pub async fn update_project(
        &self,
        id: &str,
        input: ProjectInput,
        guard: EditGuard<'_>,
    ) -> Result<ProjectView, ServiceError> {
        let _writing = self.writing.lock().await;
        let current = lab::project(&self.pool, id)
            .await?
            .ok_or_else(|| not_found(id))?;
        same_version(guard.base, &current.updated_at)?;
        let moved = input
            .details
            .as_ref()
            .is_some_and(|details| details.folder != current.details.folder);
        if guard.keep_folder && moved {
            return Err(DomainError::InvalidLab {
                field: "folder",
                reason: "папку проекта выбирают на компьютере".to_owned(),
            }
            .into());
        }
        lab::save_project(&self.pool, &current.replace(input)?).await?;
        self.project(id).await
    }

    /// Удаляет проект; его заметки остаются.
    pub async fn remove_project(&self, id: &str) -> Result<(), ServiceError> {
        if lab::remove_project(&self.pool, id).await? {
            Ok(())
        } else {
            Err(not_found(id).into())
        }
    }

    /// Файлы в папке проекта.
    pub async fn files(&self, id: &str) -> Result<FolderView, ServiceError> {
        self.on_disk(id, |folder| Ok(lab_files::list(&folder)))
            .await
    }

    /// Картинка из папки проекта и её MIME-тип.
    pub async fn image(
        &self,
        id: &str,
        path: String,
    ) -> Result<(&'static str, Vec<u8>), ServiceError> {
        self.on_disk(id, move |folder| lab_files::image(&folder, &path))
            .await
    }

    /// Открывает папку проекта или файл из неё в системе.
    pub async fn open(&self, id: &str, path: Option<String>) -> Result<(), ServiceError> {
        self.on_disk(id, move |folder| lab_files::open(&folder, path.as_deref()))
            .await
    }

    /// Работа с диском — вне асинхронных потоков: сетевая папка может отвечать долго.
    async fn on_disk<T: Send + 'static>(
        &self,
        id: &str,
        work: impl FnOnce(String) -> Result<T, ServiceError> + Send + 'static,
    ) -> Result<T, ServiceError> {
        let folder = lab::project(&self.pool, id)
            .await?
            .ok_or_else(|| not_found(id))?
            .details
            .folder;
        tokio::task::spawn_blocking(move || work(folder))
            .await
            .map_err(|error| ServiceError::Export(std::io::Error::other(error)))?
    }

    async fn project(&self, id: &str) -> Result<ProjectView, ServiceError> {
        self.projects()
            .await?
            .into_iter()
            .find(|view| view.project.id == id)
            .ok_or_else(|| not_found(id).into())
    }

    /// Заметки и эксперименты по отбору: при поиске сначала самые похожие,
    /// иначе сначала свежие.
    pub async fn notes(&self, filter: &NoteFilter) -> Result<Vec<Note>, ServiceError> {
        let notes = lab::notes(&self.pool)
            .await?
            .into_iter()
            .filter(|note| filter.kind.is_none_or(|kind| note.kind == kind))
            .filter(|note| {
                filter
                    .project_id
                    .as_ref()
                    .is_none_or(|id| note.project_id.as_ref() == Some(id))
            })
            .collect();
        let words = filter.q.as_deref().map(words).unwrap_or_default();
        if words.is_empty() {
            return Ok(notes);
        }
        let context = self.context().await?;
        Ok(rank(notes, &words, |note| context.note_text(note)))
    }

    /// Новая заметка или эксперимент.
    pub async fn create_note(&self, input: NoteInput) -> Result<Note, ServiceError> {
        self.create_note_as(None, input).await
    }

    /// Новая заметка с идентификатором клиента: повтор не создаёт вторую.
    pub async fn create_note_as(
        &self,
        id: Option<String>,
        input: NoteInput,
    ) -> Result<Note, ServiceError> {
        let _writing = self.writing.lock().await;
        let mut note = Note::create(input)?;
        if let Some(id) = id {
            if let Some(existing) = lab::note(&self.pool, &id).await? {
                return Ok(existing);
            }
            note.id = id;
        }
        lab::save_note(&self.pool, &note).await?;
        Ok(note)
    }

    /// Изменяет заметку.
    pub async fn update_note(
        &self,
        id: &str,
        input: NoteInput,
        base: Option<&str>,
    ) -> Result<Note, ServiceError> {
        let _writing = self.writing.lock().await;
        let current = lab::note(&self.pool, id)
            .await?
            .ok_or_else(|| not_found(id))?;
        same_version(base, &current.updated_at)?;
        let note = current.replace(input)?;
        lab::save_note(&self.pool, &note).await?;
        Ok(note)
    }

    /// Удаляет заметку.
    pub async fn remove_note(&self, id: &str) -> Result<(), ServiceError> {
        if lab::remove_note(&self.pool, id).await? {
            Ok(())
        } else {
            Err(not_found(id).into())
        }
    }

    /// Поиск по проектам и записям: по тексту, тегам, параметрам, катушке
    /// и принтеру; сначала то, где совпало больше слов запроса.
    pub async fn search(&self, query: &str, limit: usize) -> Result<LabFound, ServiceError> {
        let words = words(query);
        let context = self.context().await?;
        let mut projects = self.projects().await?;
        let mut notes = lab::notes(&self.pool).await?;
        if !words.is_empty() {
            projects = rank(projects, &words, |view| context.project_text(&view.project));
            notes = rank(notes, &words, |note| context.note_text(note));
        }
        projects.truncate(limit);
        notes.truncate(limit);
        Ok(LabFound { projects, notes })
    }

    async fn context(&self) -> Result<Context, ServiceError> {
        let spools = spools::list(&self.pool)
            .await?
            .into_iter()
            .map(|spool| {
                let text = format!(
                    "{} {} {} {}",
                    spool.manufacturer,
                    spool.name,
                    spool.material.as_str(),
                    spool.color_name.unwrap_or_default()
                );
                (spool.id, text)
            })
            .collect();
        let printers = printers::list(&self.pool)
            .await?
            .into_iter()
            .map(|row| (row.printer.id, row.printer.name))
            .collect();
        Ok(Context { spools, printers })
    }
}

fn not_found(id: &str) -> DomainError {
    DomainError::LabNotFound { id: id.to_owned() }
}

/// Названия катушек и принтеров, чтобы искать записи и по ним.
struct Context {
    spools: BTreeMap<String, String>,
    printers: BTreeMap<String, String>,
}

impl Context {
    fn name<'a>(map: &'a BTreeMap<String, String>, id: Option<&String>) -> &'a str {
        id.and_then(|id| map.get(id)).map_or("", String::as_str)
    }

    fn note_text(&self, note: &Note) -> String {
        let params: String = note
            .params
            .iter()
            .map(|(key, value)| format!(" {key} {value}"))
            .collect();
        format!(
            "{} {} {} {} {}{params} {} {}",
            note.title,
            note.body,
            note.tags.join(" "),
            note.result,
            note.kind.as_str(),
            Self::name(&self.spools, note.spool_id.as_ref()),
            Self::name(&self.printers, note.printer_id.as_ref()),
        )
        .to_lowercase()
    }

    fn project_text(&self, project: &Project) -> String {
        let spools: String = project
            .spool_ids
            .iter()
            .map(|id| format!(" {}", Self::name(&self.spools, Some(id))))
            .collect();
        let details = &project.details;
        let content: String = details
            .parts
            .iter()
            .map(|part| format!(" {} {}", part.name, part.note))
            .chain(details.steps.iter().map(|step| format!(" {}", step.text)))
            .chain(
                details
                    .wires
                    .iter()
                    .map(|wire| format!(" {} {} {}", wire.from, wire.to, wire.note)),
            )
            .collect();
        format!(
            "{} {} {}{spools}{content}",
            project.name,
            project.description,
            project.tags.join(" ")
        )
        .to_lowercase()
    }
}

/// Служебные слова, которые есть почти в любом тексте.
const STOP_WORDS: [&str; 14] = [
    "что", "для", "как", "где", "мы", "на", "по", "при", "это", "все", "или", "and", "the", "for",
];

/// Слова запроса; длинные — по первым четырём буквам, чтобы
/// «пробовали» находило «пробы», а «чёрного» — «чёрный».
fn words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 2 && !STOP_WORDS.contains(word))
        .map(|word| word.chars().take(4).collect())
        .collect()
}

fn score(text: &str, words: &[String]) -> usize {
    words
        .iter()
        .filter(|word| text.contains(word.as_str()))
        .count()
}

/// Оставляет записи хотя бы с одним совпадением, самые похожие — первыми;
/// при равенстве сохраняется исходный порядок (свежие выше).
fn rank<T>(items: Vec<T>, words: &[String], text: impl Fn(&T) -> String) -> Vec<T> {
    let mut scored: Vec<(usize, T)> = items
        .into_iter()
        .map(|item| (score(&text(&item), words), item))
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, item)| item).collect()
}

fn view(project: Project, stock: &[Spool]) -> ProjectView {
    let mut totals = ProjectTotals::default();
    let mut spent: BTreeMap<&'static str, (Currency, i64)> = BTreeMap::new();
    for spool in stock
        .iter()
        .filter(|spool| project.spool_ids.contains(&spool.id))
    {
        let used = (spool.nominal_weight_g - spool.remaining_weight_g).max(0);
        totals.used_g += used;
        totals.remaining_g += spool.remaining_weight_g;
        if let Some(cost) = spool.purchase_cost
            && spool.nominal_weight_g > 0
        {
            let entry = spent
                .entry(cost.currency.as_str())
                .or_insert((cost.currency, 0));
            entry.1 += cost.amount_minor * used / spool.nominal_weight_g;
        }
    }
    totals.spent = spent
        .into_values()
        .map(|(currency, amount_minor)| Money {
            amount_minor,
            currency,
        })
        .collect();
    ProjectView { project, totals }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_by_matched_words_and_ignores_stop_words() {
        let notes = vec![
            "Заметка про ABS".to_lowercase(),
            "Пробы PETG: чёрный eSun на bambulabina".to_lowercase(),
            "PETG сушка".to_lowercase(),
        ];
        let found = rank(
            notes,
            &words("что пробовали для PETG на bambulabina?"),
            Clone::clone,
        );
        assert_eq!(found.len(), 2);
        assert!(found[0].starts_with("пробы"));
        assert!(
            rank(
                vec!["что угодно".to_owned()],
                &words("что для"),
                Clone::clone
            )
            .is_empty()
        );
    }
}
