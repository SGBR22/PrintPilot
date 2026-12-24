//! Поток изменений: какой раздел данных обновился, чтобы другой экран или
//! телефон перечитал именно его.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::watch;

/// Номера версий разделов. Клиент сравнивает их с виденными раньше, поэтому
/// пропущенное событие не теряется: важно только последнее состояние.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Revisions {
    /// Запуск ядра: после перезапуска счёт начинается заново.
    pub epoch: Arc<str>,
    /// Раздел → номер версии.
    pub topics: BTreeMap<&'static str, u64>,
}

/// Счётчики изменений; клоны разделяют одно состояние.
#[derive(Debug, Clone)]
pub struct ChangeFeed(Arc<watch::Sender<Revisions>>);

impl Default for ChangeFeed {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(Revisions {
            epoch: uuid::Uuid::new_v4().to_string().into(),
            topics: BTreeMap::new(),
        })))
    }
}

impl ChangeFeed {
    /// Отмечает раздел изменённым.
    pub fn touch(&self, topic: &'static str) {
        self.0
            .send_modify(|revisions| *revisions.topics.entry(topic).or_default() += 1);
    }

    /// Обработчик записи в таблицу базы.
    pub fn table_written(&self, table: &str) {
        if let Some(topic) = topic_of(table) {
            self.touch(topic);
        }
    }

    /// Подписка на номера версий.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<Revisions> {
        self.0.subscribe()
    }
}

fn topic_of(table: &str) -> Option<&'static str> {
    Some(match table {
        "spools" => "spools",
        "app_settings" => "settings",
        "printers" => "printers",
        "printer_workspace" => "workspace",
        "ams_spool_links" | "ams_slots" => "ams",
        "print_jobs" | "print_job_filaments" => "history",
        "lab_projects" | "lab_project_spools" | "lab_project_jobs" | "lab_notes" => "lab",
        "assistant_memory" | "assistant_episodes" => "assistant",
        "mobile_devices" => "devices",
        _ if table.starts_with("dashboard_") => "dashboard",
        // Журнал и служебные метаданные экраны не показывают вживую.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_bump_only_their_topic() {
        let feed = ChangeFeed::default();
        let watched = feed.subscribe();
        feed.table_written("spools");
        feed.table_written("spools");
        feed.table_written("dashboard_widgets");
        feed.table_written("app_events");
        let seen = watched.borrow().topics.clone();
        assert_eq!(seen, BTreeMap::from([("spools", 2), ("dashboard", 1)]));
    }

    #[test]
    fn restart_changes_the_epoch() {
        let epoch = |feed: ChangeFeed| feed.subscribe().borrow().epoch.clone();
        assert_ne!(epoch(ChangeFeed::default()), epoch(ChangeFeed::default()));
    }
}
