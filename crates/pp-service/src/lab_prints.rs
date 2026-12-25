//! «Живой проект»: печати из истории сами попадают в проекты лаборатории.
//!
//! Программа привязывает только однозначные печати и никогда не меняет решение
//! пользователя. Связь не трогает сам проект: печать может закончиться, пока
//! его правят на другом экране.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, Utc};
use pp_domain::DomainError;
use pp_domain::history::{JobResult, PrintJob};
use pp_domain::lab::{Project, ProjectStatus};
use pp_domain::lab_plan::{
    self, Demand, ItemCount, LinkState, LinkedPrint, MissingPart, PlateFilament, PrintLink,
    Progress, Target,
};
use pp_store::{history, lab, lab_prints as store, spools};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::error::ServiceError;
use crate::lab::{LabService, ProjectView, not_found, same_version};
use crate::lab_files;

/// Сколько последних печатей без проекта просматривается.
const LOOK_BACK: i64 = 1_000;
/// Сколько непохожих печатей предлагается для ручной привязки.
const RECENT: usize = 30;
/// Сколько дней спрашивать «всё годное?».
const REVIEW_DAYS: i64 = 14;
const REVIEW_LIMIT: usize = 50;

/// Решение пользователя по печати.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintInput {
    /// Проект; `None` — «ничья».
    pub project_id: Option<String>,
    /// Пластина проекта.
    #[serde(default)]
    pub plate_id: Option<String>,
    /// Сколько вышло годных; `None` — по результату печати.
    #[serde(default)]
    pub good: Option<Vec<ItemCount>>,
}

/// Печать без проекта с подсказкой.
#[derive(Debug, Clone, Serialize)]
pub struct FoundPrint {
    /// Запись истории.
    pub job: PrintJob,
    /// Похожая пластина.
    pub plate_id: Option<String>,
    /// Версия прежнего решения («ничья»), если оно было.
    pub updated_at: Option<String>,
}

/// Печати проекта.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectPrints {
    /// Привязанные, сначала новые.
    pub linked: Vec<LinkedPrint>,
    /// Без проекта: сначала похожие, затем последние.
    pub found: Vec<FoundPrint>,
}

/// Проект, к которому привязана печать.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectRef {
    /// Идентификатор.
    pub id: String,
    /// Название.
    pub name: String,
    /// Версия связи.
    pub updated_at: String,
}

/// Вариант ответа на «чья это печать?».
#[derive(Debug, Clone, Serialize)]
pub struct AskOption {
    /// Проект.
    pub project_id: String,
    /// Его название.
    pub project: String,
    /// Пластина.
    pub plate_id: String,
    /// Файл пластины.
    pub file: String,
    /// Номер пластины.
    pub plate: Option<u32>,
}

/// Спорная печать.
#[derive(Debug, Clone, Serialize)]
pub struct AskPrint {
    /// Запись истории.
    pub job: PrintJob,
    /// Подходящие пластины.
    pub options: Vec<AskOption>,
    /// Версия вопроса: ответ с другого устройства её меняет.
    pub updated_at: String,
}

/// Печать, о которой не сказано, всё ли годное.
#[derive(Debug, Clone, Serialize)]
pub struct ReviewPrint {
    /// Печать и связь.
    #[serde(flatten)]
    pub print: LinkedPrint,
    /// Название проекта.
    pub project: String,
}

/// Вопросы программы и все привязки.
#[derive(Debug, Clone, Serialize)]
pub struct PrintInbox {
    /// Печать → проект.
    pub projects: BTreeMap<String, ProjectRef>,
    /// «Чья это печать?»
    pub ask: Vec<AskPrint>,
    /// «Всё годное?»
    pub review: Vec<ReviewPrint>,
}

/// Пластина, найденная в папке проекта.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundPlate {
    /// Файл от папки проекта.
    pub file: String,
    /// Номер пластины.
    pub plate: Option<u32>,
    /// Файл нарезан: вес и время известны.
    pub sliced: bool,
    /// Время печати, секунды.
    pub seconds: Option<i64>,
    /// Пластик.
    pub filaments: Vec<PlateFilament>,
    /// Название пластины или единственной модели на ней.
    pub name: Option<String>,
    /// Сколько одинаковых моделей на пластине; у разных — 1.
    pub copies: u32,
}

/// Строка списка покупок.
#[derive(Debug, Clone, Serialize)]
pub struct ShoppingItem {
    /// Что купить.
    #[serde(flatten)]
    pub part: MissingPart,
    /// Для каких проектов.
    pub projects: Vec<ShoppingShare>,
}

/// Доля проекта в покупке.
#[derive(Debug, Clone, Serialize)]
pub struct ShoppingShare {
    /// Проект.
    pub id: String,
    /// Название.
    pub name: String,
    /// Сколько нужно ему.
    pub qty: u32,
}

/// Проекты и их печати, прочитанные один раз на весь расчёт.
struct Board {
    projects: Vec<Project>,
    links: HashMap<String, PrintLink>,
    prints: HashMap<String, Vec<LinkedPrint>>,
}

impl Board {
    async fn load(pool: &SqlitePool) -> Result<Self, ServiceError> {
        let links: HashMap<String, PrintLink> = store::all(pool)
            .await?
            .into_iter()
            .map(|link| (link.job_id.clone(), link))
            .collect();
        let mut prints: HashMap<String, Vec<LinkedPrint>> = HashMap::new();
        for job in history::linked(pool).await? {
            if let Some(link) = links.get(&job.id)
                && let Some(project) = &link.project_id
            {
                prints
                    .entry(project.clone())
                    .or_default()
                    .push(LinkedPrint {
                        link: link.clone(),
                        job,
                    });
            }
        }
        Ok(Self {
            projects: lab::projects(pool).await?,
            links,
            prints,
        })
    }

    fn prints(&self, project_id: &str) -> &[LinkedPrint] {
        self.prints.get(project_id).map_or(&[], Vec::as_slice)
    }

    fn active(&self) -> impl Iterator<Item = &Project> {
        self.projects
            .iter()
            .filter(|project| project.status == ProjectStatus::Active)
    }

    fn targets<'a>(&'a self, project: &'a Project) -> impl Iterator<Item = Target<'a>> {
        project.plan.plates.iter().map(|plate| Target {
            project_id: &project.id,
            plate,
            // Имя, которое пользователь один раз связал с пластиной сам.
            aliases: self
                .prints(&project.id)
                .iter()
                .filter(|print| !print.link.auto && print.link.plate_id.as_ref() == Some(&plate.id))
                .filter_map(|print| print.job.name.as_deref())
                .collect(),
        })
    }

    fn active_targets(&self) -> Vec<Target<'_>> {
        self.active()
            .flat_map(|project| self.targets(project))
            .collect()
    }

    /// Пластина ещё нужна. Без состава судить не о чем — считаем, что нужна.
    fn wants(&self, target: &Target<'_>) -> bool {
        target.plate.items.is_empty()
            || self
                .projects
                .iter()
                .find(|project| project.id == target.project_id)
                .is_some_and(|project| {
                    lab_plan::progress(&project.plan, self.prints(&project.id), &[])
                        .plates
                        .iter()
                        .any(|plate| plate.id == target.plate.id && plate.left > 0)
                })
    }

    /// Идущие печати: проект → пластины с прогрессом.
    fn running(&self, jobs: &[PrintJob]) -> HashMap<String, Vec<(String, u8)>> {
        let targets = self.active_targets();
        let mut found: HashMap<String, Vec<(String, u8)>> = HashMap::new();
        for job in jobs {
            let place = match self.links.get(&job.id) {
                Some(link) => link.project_id.clone().zip(link.plate_id.clone()),
                None => match lab_plan::candidates(job, &targets)[..] {
                    [only] => Some((only.project_id.to_owned(), only.plate.id.clone())),
                    _ => None,
                },
            };
            if let Some((project, plate)) = place {
                found
                    .entry(project)
                    .or_default()
                    .push((plate, job.progress));
            }
        }
        found
    }
}

/// Привязывает закончившиеся печати к проектам «В работе». Повтор ничего не
/// меняет: о каждой печати решение принимается один раз.
pub async fn link_prints(pool: &SqlitePool) -> Result<usize, ServiceError> {
    let mut board = Board::load(pool).await?;
    if board.active().all(|project| project.plan.plates.is_empty()) {
        return Ok(0);
    }
    let mut jobs = history::without_project(pool, false, LOOK_BACK).await?;
    // Сначала старые: от них зависит, нужна ли ещё следующая печать.
    jobs.reverse();
    let mut decided = 0;
    for job in jobs {
        // Пластину могли добавить, пока печать уже шла.
        let ended = job.finished_at.unwrap_or(job.started_at);
        let targets: Vec<Target<'_>> = board
            .active_targets()
            .into_iter()
            .filter(|target| {
                DateTime::parse_from_rfc3339(&target.plate.added_at)
                    .is_ok_and(|added| ended >= added)
            })
            .collect();
        let link = match lab_plan::candidates(&job, &targets)[..] {
            [] => continue,
            [only] if board.wants(only) => {
                PrintLink::to_plate(&job.id, only.project_id, only.plate, true)
            }
            _ => PrintLink::without_project(&job.id, LinkState::Ask),
        };
        if store::suggest(pool, &link).await? {
            decided += 1;
        }
        if let Some(project) = link.project_id.clone() {
            let print = LinkedPrint { job, link };
            board.prints.entry(project).or_default().push(print);
        }
    }
    Ok(decided)
}

/// То же, но сбой только пишется в журнал: запись истории важнее.
pub(crate) async fn link_soft(pool: &SqlitePool) {
    match link_prints(pool).await {
        Ok(0) => {}
        Ok(count) => tracing::info!(count, "prints matched with lab projects"),
        Err(error) => tracing::warn!(%error, "prints were not matched with lab projects"),
    }
}

impl LabService {
    /// Все проекты с готовностью, итогами и проверкой материалов.
    pub async fn projects(&self) -> Result<Vec<ProjectView>, ServiceError> {
        let board = Board::load(&self.pool).await?;
        let stock = spools::list(&self.pool).await?;
        let jobs = history::list(&self.pool, None, None, Some(JobResult::Running)).await?;
        let running = board.running(&jobs);
        let progress: Vec<Progress> = board
            .projects
            .iter()
            .map(|project| {
                let now = running.get(&project.id).map_or(&[][..], Vec::as_slice);
                lab_plan::progress(&project.plan, board.prints(&project.id), now)
            })
            .collect();
        let view = |(project, done): (&Project, &Progress)| {
            let others: Vec<Demand<'_>> = board
                .projects
                .iter()
                .zip(&progress)
                .filter(|(other, _)| {
                    other.id != project.id && other.status == ProjectStatus::Active
                })
                .map(|(other, progress)| Demand {
                    name: &other.name,
                    spool_ids: &other.spool_ids,
                    needs: &progress.needs,
                })
                .collect();
            let chosen = &project.spool_ids;
            ProjectView {
                totals: lab_plan::totals(&project.plan, board.prints(&project.id), chosen, &stock),
                materials: lab_plan::check_materials(&done.needs, chosen, &stock, &others),
                missing: lab_plan::missing_parts(&project.details, project.plan.sets),
                progress: done.clone(),
                project: project.clone(),
            }
        };
        Ok(board.projects.iter().zip(&progress).map(view).collect())
    }

    /// Печати проекта и те, что можно к нему привязать.
    pub async fn prints(&self, id: &str) -> Result<ProjectPrints, ServiceError> {
        let board = Board::load(&self.pool).await?;
        let project = board
            .projects
            .iter()
            .find(|project| project.id == id)
            .ok_or_else(|| not_found(id))?;
        let targets: Vec<Target<'_>> = board.targets(project).collect();
        let (mut found, mut recent) = (Vec::new(), Vec::new());
        for job in history::without_project(&self.pool, true, LOOK_BACK).await? {
            let plate_id = lab_plan::candidates(&job, &targets)
                .first()
                .map(|target| target.plate.id.clone());
            let similar = plate_id.is_some();
            let print = FoundPrint {
                updated_at: board.links.get(&job.id).map(|link| link.updated_at.clone()),
                job,
                plate_id,
            };
            if similar {
                found.push(print);
            } else if recent.len() < RECENT {
                recent.push(print);
            }
        }
        found.append(&mut recent);
        Ok(ProjectPrints {
            linked: board.prints(id).to_vec(),
            found,
        })
    }

    /// Вопросы по печатям и список привязок.
    pub async fn inbox(&self) -> Result<PrintInbox, ServiceError> {
        let board = Board::load(&self.pool).await?;
        let targets = board.active_targets();
        let names: HashMap<&str, &str> = board
            .projects
            .iter()
            .map(|project| (project.id.as_str(), project.name.as_str()))
            .collect();
        let ask = history::without_project(&self.pool, true, LOOK_BACK)
            .await?
            .into_iter()
            .filter_map(|job| {
                let link = board.links.get(&job.id)?;
                if link.state != LinkState::Ask {
                    return None;
                }
                let options: Vec<AskOption> = lab_plan::candidates(&job, &targets)
                    .into_iter()
                    .filter_map(|target| {
                        Some(AskOption {
                            project_id: target.project_id.to_owned(),
                            project: (*names.get(target.project_id)?).to_owned(),
                            plate_id: target.plate.id.clone(),
                            file: target.plate.file.clone(),
                            plate: target.plate.plate,
                        })
                    })
                    .collect();
                (!options.is_empty()).then(|| AskPrint {
                    job,
                    options,
                    updated_at: link.updated_at.clone(),
                })
            })
            .collect();
        let since = Utc::now() - Duration::days(REVIEW_DAYS);
        let mut review: Vec<ReviewPrint> = board
            .active()
            .flat_map(|project| {
                board.prints(&project.id).iter().map(|print| ReviewPrint {
                    print: print.clone(),
                    project: project.name.clone(),
                })
            })
            .filter(|ReviewPrint { print, .. }| {
                print.link.good.is_none()
                    && !print.link.contents.is_empty()
                    && match print.job.result {
                        JobResult::Finished => print.job.started_at >= since,
                        result => result == JobResult::Unknown,
                    }
            })
            .collect();
        review.sort_by_key(|item| std::cmp::Reverse(item.print.job.started_at));
        review.truncate(REVIEW_LIMIT);
        let projects = board
            .links
            .values()
            .filter_map(|link| {
                let id = link.project_id.as_deref()?;
                let project = ProjectRef {
                    id: id.to_owned(),
                    name: (*names.get(id)?).to_owned(),
                    updated_at: link.updated_at.clone(),
                };
                Some((link.job_id.clone(), project))
            })
            .collect();
        Ok(PrintInbox {
            projects,
            ask,
            review,
        })
    }

    /// Решение пользователя: проект, «ничья» или число годных деталей.
    pub async fn set_print(
        &self,
        job_id: &str,
        input: PrintInput,
        base: Option<&str>,
    ) -> Result<(), ServiceError> {
        let _writing = self.writing.lock().await;
        if history::get(&self.pool, job_id).await?.is_none() {
            return Err(not_found(job_id).into());
        }
        let current = store::all(&self.pool)
            .await?
            .into_iter()
            .find(|link| link.job_id == job_id);
        if let Some(current) = &current {
            same_version(base, &current.updated_at)?;
        }
        let Some(project_id) = input.project_id else {
            let link = PrintLink::without_project(job_id, LinkState::Nobody);
            store::save(&self.pool, &link).await?;
            return Ok(());
        };
        let project = lab::project(&self.pool, &project_id)
            .await?
            .ok_or_else(|| not_found(&project_id))?;
        let same = current.filter(|link| {
            link.project_id.as_ref() == Some(&project_id) && link.plate_id == input.plate_id
        });
        let mut link = match (same, &input.plate_id) {
            // Состав запомнен при привязке: новый состав пластины его не меняет.
            (Some(link), _) => link,
            (None, Some(id)) => {
                let plate = project
                    .plan
                    .plates
                    .iter()
                    .find(|plate| plate.id == *id)
                    .ok_or_else(|| DomainError::InvalidLab {
                        field: "plate_id",
                        reason: "такой пластины в проекте нет".to_owned(),
                    })?;
                PrintLink::to_plate(job_id, &project_id, plate, false)
            }
            (None, None) => PrintLink {
                project_id: Some(project_id),
                ..PrintLink::without_project(job_id, LinkState::Linked)
            },
        };
        link.answer(input.good, &project.plan)?;
        store::save(&self.pool, &link).await?;
        Ok(())
    }

    /// Файлы печати в папке проекта по пластинам.
    pub async fn plates(&self, id: &str) -> Result<Vec<FoundPlate>, ServiceError> {
        self.on_disk(id, |folder| Ok(lab_files::print_plates(&folder)))
            .await
    }

    /// Картинка пластины из файла печати (PNG).
    pub async fn plate_image(
        &self,
        id: &str,
        path: String,
        plate: u32,
    ) -> Result<Vec<u8>, ServiceError> {
        let _turn = lab_files::turn(&path).await;
        self.on_disk(id, move |folder| {
            lab_files::plate_image(&folder, &path, plate)
        })
        .await
    }

    /// «Собрать ещё раз». Повтор с тем же `new_id` второй копии не создаёт.
    pub async fn copy_project(
        &self,
        id: &str,
        new_id: Option<String>,
        name: String,
    ) -> Result<ProjectView, ServiceError> {
        let _writing = self.writing.lock().await;
        if let Some(new_id) = &new_id
            && lab::project(&self.pool, new_id).await?.is_some()
        {
            return self.project(new_id).await;
        }
        let mut copy = lab::project(&self.pool, id)
            .await?
            .ok_or_else(|| not_found(id))?
            .copy(name)?;
        if let Some(new_id) = new_id {
            copy.id = new_id;
        }
        lab::save_project(&self.pool, &copy).await?;
        self.project(&copy.id).await
    }

    /// Чего не хватает проектам «В работе», одним списком.
    pub async fn shopping(&self) -> Result<Vec<ShoppingItem>, ServiceError> {
        let mut items: BTreeMap<(String, String), ShoppingItem> = BTreeMap::new();
        for project in lab::projects(&self.pool).await? {
            if project.status != ProjectStatus::Active {
                continue;
            }
            for part in lab_plan::missing_parts(&project.details, project.plan.sets) {
                let share = ShoppingShare {
                    id: project.id.clone(),
                    name: project.name.clone(),
                    qty: part.qty,
                };
                match items.entry((part.name.to_lowercase(), part.note.to_lowercase())) {
                    std::collections::btree_map::Entry::Vacant(place) => {
                        place.insert(ShoppingItem {
                            part,
                            projects: vec![share],
                        });
                    }
                    std::collections::btree_map::Entry::Occupied(place) => {
                        let item = place.into_mut();
                        item.part.qty = item.part.qty.saturating_add(part.qty);
                        if item.part.url.is_empty() {
                            item.part.url = part.url;
                        }
                        item.projects.push(share);
                    }
                }
            }
        }
        Ok(items.into_values().collect())
    }
}
