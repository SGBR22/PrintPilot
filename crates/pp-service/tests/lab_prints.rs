//! Интеграционные тесты связи печатей с проектами лаборатории.

use chrono::{Duration, Utc};
use pp_domain::history::{JobFilament, JobResult, JobTracking, PrintJob};
use pp_domain::lab::{ProjectInput, ProjectStatus};
use pp_domain::lab_plan::LinkState;
use pp_service::lab::EditGuard;
use pp_service::lab_prints::{PrintInput, link_prints};
use pp_service::{LabService, ProjectView};
use pp_store::{connect, history, lab_prints as links, migrate};
use serde_json::{Value, json};
use sqlx::SqlitePool;

async fn fixture() -> (tempfile::TempDir, SqlitePool, LabService) {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    let lab = LabService::new(pool.clone());
    (dir, pool, lab)
}

/// Проект «В работе»: 8 клипс, на пластине 4.
fn lamp(name: &str) -> ProjectInput {
    serde_json::from_value(json!({
        "name": name,
        "status": "active",
        "plan": {
            "sets": 1,
            "items": [{ "id": "clip", "name": "Клипса", "qty": 8, "have": 0 }],
            "plates": [{
                "id": "p1", "file": "stl/clips.gcode.3mf", "plate": 1,
                "items": [{ "item": "clip", "qty": 4 }],
                "seconds": 600,
                "filaments": [{ "material": "PETG", "color_hex": null, "grams": 40.0 }],
            }],
        },
    }))
    .expect("input")
}

/// Печать, которая закончилась только что.
async fn print(pool: &SqlitePool, id: &str, name: &str, result: JobResult) {
    let started_at = Utc::now() + Duration::seconds(1);
    let job = PrintJob {
        id: id.into(),
        printer_id: None,
        printer_name: "P1S".into(),
        import_key: None,
        name: Some(name.into()),
        plate: Some(1),
        result,
        started_at,
        finished_at: (result != JobResult::Running).then_some(started_at),
        duration_s: 600,
        progress: 50,
        filament_source: None,
        estimated: false,
        filaments: vec![JobFilament {
            material: Some("PETG".into()),
            grams: Some(40.0),
            ..JobFilament::default()
        }],
        tracking: JobTracking::default(),
    };
    history::save(pool, &job).await.expect("job");
}

async fn view(lab: &LabService, id: &str) -> ProjectView {
    let mut all = lab.projects().await.expect("projects");
    let at = all.iter().position(|view| view.project.id == id);
    all.remove(at.expect("project"))
}

async fn link(pool: &SqlitePool, id: &str) -> Option<pp_domain::lab_plan::PrintLink> {
    let all = links::all(pool).await.expect("links");
    all.into_iter().find(|link| link.job_id == id)
}

fn decide(value: Value) -> PrintInput {
    serde_json::from_value(value).expect("input")
}

#[tokio::test]
async fn print_joins_its_project_and_survives_autosave() {
    let (_dir, pool, lab) = fixture().await;
    let project = lab.create_project(lamp("Лампа")).await.expect("project");
    let id = project.project.id.clone();
    assert_eq!(project.progress.prints_left, 2);

    print(&pool, "now", "clips", JobResult::Running).await;
    assert_eq!(view(&lab, &id).await.progress.plates[0].running, Some(50));
    assert_eq!(link_prints(&pool).await.expect("link"), 0, "ещё печатается");

    print(&pool, "j1", "Clips", JobResult::Finished).await;
    print(&pool, "other", "vase", JobResult::Finished).await;
    assert_eq!(link_prints(&pool).await.expect("link"), 1);
    assert_eq!(link_prints(&pool).await.expect("again"), 0);

    let after = view(&lab, &id).await;
    assert_eq!(after.progress.items[0].done, 4);
    assert_eq!(after.progress.prints_left, 1);
    assert_eq!(after.totals.all.used_g, 40);
    assert_eq!(after.project.updated_at, project.project.updated_at);
    assert_eq!(lab.inbox().await.expect("inbox").review.len(), 1);

    // Экран, открытый до печати, сохраняется без конфликта; телефон 0.9 план
    // не присылает, и план от этого не пропадает.
    let mut old = lamp("Лампа 2");
    old.plan = None;
    let guard = EditGuard {
        base: Some(&project.project.updated_at),
        keep_folder: true,
    };
    let saved = lab.update_project(&id, old, guard).await.expect("save");
    assert_eq!(saved.project.plan.plates.len(), 1);
    assert_eq!(saved.progress.items[0].done, 4);
}

#[tokio::test]
async fn answer_about_good_parts_is_final() {
    let (_dir, pool, lab) = fixture().await;
    let id = lab
        .create_project(lamp("Лампа"))
        .await
        .expect("project")
        .project
        .id;
    print(&pool, "j1", "clips", JobResult::Finished).await;
    print(&pool, "bad", "clips", JobResult::Failed).await;
    link_prints(&pool).await.expect("link");
    let opened = link(&pool, "j1").await.expect("link").updated_at;

    let three =
        json!({ "project_id": id, "plate_id": "p1", "good": [{ "item": "clip", "qty": 3 }] });
    lab.set_print("j1", decide(three.clone()), Some(&opened))
        .await
        .expect("answer");
    let after = view(&lab, &id).await;
    assert_eq!(after.progress.items[0].done, 3);
    assert_eq!(after.progress.prints_left, 2, "5 клипс — это две печати");
    // Неудачная печать и одна клипса из четырёх.
    assert_eq!(after.totals.all.used_g, 80);
    assert_eq!(after.totals.waste.used_g, 50);

    // Второе устройство видело прежний ответ.
    let stale = lab
        .set_print("j1", decide(three), Some("2020-01-01T00:00:00Z"))
        .await;
    assert!(stale.is_err());

    // Повторный импорт истории пересохраняет печать, но не решение.
    print(&pool, "j1", "clips", JobResult::Finished).await;
    link_prints(&pool).await.expect("link");
    assert_eq!(view(&lab, &id).await.progress.items[0].done, 3);

    // «Ничья» тоже не пересматривается.
    let nobody = decide(json!({ "project_id": null }));
    lab.set_print("j1", nobody, None).await.expect("undo");
    link_prints(&pool).await.expect("link");
    assert_eq!(
        link(&pool, "j1").await.expect("link").state,
        LinkState::Nobody
    );
}

#[tokio::test]
async fn doubtful_prints_are_asked_about() {
    let (_dir, pool, lab) = fixture().await;
    let first = lab.create_project(lamp("А")).await.expect("a").project.id;
    let second = lab.create_project(lamp("Б")).await.expect("b").project.id;
    print(&pool, "j1", "clips", JobResult::Finished).await;
    link_prints(&pool).await.expect("link");
    let inbox = lab.inbox().await.expect("inbox");
    assert_eq!(inbox.ask.len(), 1);
    assert_eq!(inbox.ask[0].options.len(), 2);
    assert!(inbox.projects.is_empty());

    let answer = json!({ "project_id": second, "plate_id": "p1" });
    let seen = Some(inbox.ask[0].updated_at.as_str());
    lab.set_print("j1", decide(answer), seen)
        .await
        .expect("answer");
    // На втором экране вопрос ещё открыт: его ответ чужой не затирает.
    let other = json!({ "project_id": first, "plate_id": "p1" });
    assert!(lab.set_print("j1", decide(other), seen).await.is_err());
    assert_eq!(view(&lab, &first).await.totals.all.used_g, 0);
    assert_eq!(view(&lab, &second).await.totals.all.used_g, 40);
    assert!(lab.inbox().await.expect("inbox").ask.is_empty());

    // Печати удалённого проекта не переходят к оставшемуся сами.
    lab.remove_project(&second).await.expect("remove");
    link_prints(&pool).await.expect("link");
    assert_eq!(view(&lab, &first).await.totals.all.used_g, 0);
    // Но найти и привязать их вручную можно.
    let found = lab.prints(&first).await.expect("prints").found;
    assert_eq!(found[0].plate_id.as_deref(), Some("p1"));
}

#[tokio::test]
async fn unknown_result_is_not_waste_and_new_file_starts_over() {
    let (_dir, pool, lab) = fixture().await;
    let id = lab
        .create_project(lamp("Лампа"))
        .await
        .expect("project")
        .project
        .id;
    print(&pool, "j1", "clips", JobResult::Unknown).await;
    link_prints(&pool).await.expect("link");
    let after = view(&lab, &id).await;
    assert_eq!(after.progress.items[0].done, 0);
    assert_eq!(
        (after.totals.all.used_g, after.totals.waste.used_g),
        (40, 0)
    );

    // Файл пластины заменили: его давние печати сами не привязываются.
    print(&pool, "old", "vase", JobResult::Finished).await;
    sqlx::query("UPDATE print_jobs SET finished_at = '2020-01-01T01:00:00+00:00' WHERE id = 'old'")
        .execute(&pool)
        .await
        .expect("age");
    let before = &after.project.plan.plates[0].added_at;
    let mut input = lamp("Лампа");
    if let Some(plan) = &mut input.plan {
        plan.plates[0].file = "vase.gcode".into();
        plan.plates[0].added_at.clone_from(before);
    }
    sqlx::query("UPDATE lab_projects SET plan = json_set(plan, '$.plates[0].added_at', '2019-01-01T00:00:00+00:00')")
        .execute(&pool)
        .await
        .expect("age plan");
    lab.update_project(&id, input, EditGuard::default())
        .await
        .expect("save");
    assert!(link(&pool, "old").await.is_none());
}

#[tokio::test]
async fn extra_print_is_not_linked_silently() {
    let (_dir, pool, lab) = fixture().await;
    lab.create_project(lamp("Лампа")).await.expect("project");
    for id in ["j1", "j2", "j3"] {
        print(&pool, id, "clips", JobResult::Finished).await;
    }
    link_prints(&pool).await.expect("link");
    let inbox = lab.inbox().await.expect("inbox");
    assert_eq!((inbox.projects.len(), inbox.ask.len()), (2, 1));
}

#[tokio::test]
async fn old_prints_are_only_suggested() {
    let (_dir, pool, lab) = fixture().await;
    print(&pool, "old", "clips", JobResult::Finished).await;
    sqlx::query("UPDATE print_jobs SET started_at = '2020-01-01T00:00:00+00:00', finished_at = '2020-01-01T01:00:00+00:00'")
        .execute(&pool)
        .await
        .expect("age");
    let id = lab
        .create_project(lamp("Лампа"))
        .await
        .expect("project")
        .project
        .id;
    assert_eq!(link_prints(&pool).await.expect("link"), 0);
    let prints = lab.prints(&id).await.expect("prints");
    assert!(prints.linked.is_empty());
    assert_eq!(prints.found[0].plate_id.as_deref(), Some("p1"));
}

#[tokio::test]
async fn copy_starts_clean_and_shopping_sums_active_projects() {
    let (_dir, pool, lab) = fixture().await;
    let mut input = lamp("Лампа");
    input.details = serde_json::from_value(json!({
        "steps": [{ "text": "Собрать", "done": true, "image": "" }],
        "parts": [{ "name": "Винт M3", "qty": 10, "note": "", "have": false, "have_qty": 6, "url": "" }],
    }))
    .ok();
    let id = lab.create_project(input).await.expect("project").project.id;
    print(&pool, "j1", "clips", JobResult::Finished).await;
    link_prints(&pool).await.expect("link");

    let copy = || lab.copy_project(&id, Some("copy".into()), "Лампа 2".into());
    let copied = copy().await.expect("copy");
    assert_eq!(copy().await.expect("repeat").project.id, copied.project.id);
    assert_eq!(lab.projects().await.expect("projects").len(), 2);
    assert_eq!(copied.progress.prints_left, 2);
    assert_eq!(copied.totals.all.used_g, 0);
    assert!(!copied.project.details.steps[0].done);

    let mut active: ProjectInput = lamp("Лампа 2");
    active.status = ProjectStatus::Active;
    active.plan = None;
    lab.update_project("copy", active, EditGuard::default())
        .await
        .expect("activate");
    let shopping = lab.shopping().await.expect("shopping");
    assert_eq!(shopping.len(), 1);
    // Первому не хватает 4, копии — всех 10.
    assert_eq!(shopping[0].part.qty, 14);
    assert_eq!(shopping[0].projects.len(), 2);
}
