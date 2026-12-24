//! Уведомления о печати: пока что-то печатается, поток принтеров держит Rust,
//! а не интерфейс — система усыпляет WebView в фоне.

use std::collections::HashMap;

use serde::Deserialize;

/// Подписи уведомлений на языке приложения.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Words {
    pub channel_live: String,
    pub channel_alerts: String,
    pub printing: String,
    pub paused: String,
    pub done: String,
    pub failed: String,
    pub stopped: String,
}

/// Что показать на телефоне.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// Постоянное уведомление с ходом печати.
    Live {
        title: String,
        text: String,
        percent: i64,
    },
    /// Печать закончилась везде.
    Quiet,
    /// Событие, о котором стоит прозвонить.
    Alert {
        printer: String,
        title: String,
        text: String,
    },
}

#[derive(Debug, Deserialize)]
struct Snapshot {
    printer: Printer,
    connection: String,
    stale: bool,
    telemetry: Telemetry,
}

#[derive(Debug, Deserialize)]
struct Printer {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct Telemetry {
    state: Option<String>,
    job: Option<String>,
    progress_percent: Option<f64>,
    remaining_minutes: Option<f64>,
}

/// Следит за состояниями принтеров и решает, о чём сообщить.
#[derive(Debug, Default)]
pub struct Watcher {
    words: Words,
    states: HashMap<String, String>,
    live: Option<Notice>,
    buffer: String,
}

impl Watcher {
    /// Новый наблюдатель; первое состояние принтера уведомлений не вызывает.
    #[must_use]
    pub fn new(words: Words) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }

    /// Разбирает очередной кусок потока SSE.
    pub fn feed(&mut self, text: &str) -> Vec<Notice> {
        self.buffer.push_str(&text.replace('\r', ""));
        let mut notices = Vec::new();
        while let Some(end) = self.buffer.find("\n\n") {
            let event: String = self.buffer.drain(..end + 2).collect();
            let data: String = event
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect();
            if let Ok(printers) = serde_json::from_str::<Vec<Snapshot>>(&data) {
                notices.extend(self.update(&printers));
            }
        }
        notices
    }

    fn update(&mut self, printers: &[Snapshot]) -> Vec<Notice> {
        let mut notices = Vec::new();
        let mut running = Vec::new();
        for item in printers {
            // Без связи состояние неизвестно: прежнее остаётся до её возвращения.
            if item.connection != "connected" || item.stale {
                if self
                    .states
                    .get(&item.printer.id)
                    .is_some_and(|state| is_printing(state))
                {
                    running.push(item);
                }
                continue;
            }
            let Some(state) = item.telemetry.state.as_deref().map(str::to_uppercase) else {
                continue;
            };
            if is_printing(&state) {
                running.push(item);
            }
            let before = self
                .states
                .insert(item.printer.id.clone(), state.clone())
                .unwrap_or_else(|| state.clone());
            if before == state || !is_printing(&before) {
                continue;
            }
            let title = match state.as_str() {
                "FINISH" => &self.words.done,
                "FAILED" => &self.words.failed,
                "PAUSE" => &self.words.paused,
                "CANCELLED" | "IDLE" => &self.words.stopped,
                _ => continue,
            };
            notices.push(Notice::Alert {
                printer: item.printer.id.clone(),
                title: format!("{title}: {}", item.printer.name),
                text: item.telemetry.job.clone().unwrap_or_default(),
            });
        }
        let live = self.live_notice(&running);
        if self.live.as_ref() != Some(&live) {
            self.live = Some(live.clone());
            notices.push(live);
        }
        notices
    }

    fn live_notice(&self, running: &[&Snapshot]) -> Notice {
        // Первой закончит та печать, у которой меньше осталось.
        let Some(next) = running.iter().min_by(|left, right| {
            let left = left.telemetry.remaining_minutes.unwrap_or(f64::MAX);
            left.total_cmp(&right.telemetry.remaining_minutes.unwrap_or(f64::MAX))
        }) else {
            return Notice::Quiet;
        };
        #[allow(clippy::cast_possible_truncation)]
        let percent = next
            .telemetry
            .progress_percent
            .unwrap_or(0.0)
            .clamp(0.0, 100.0) as i64;
        let word = if next.telemetry.state.as_deref() == Some("PAUSE") {
            &self.words.paused
        } else {
            &self.words.printing
        };
        let more = match running.len() {
            1 => String::new(),
            count => format!(" · +{}", count - 1),
        };
        Notice::Live {
            title: format!("{word}: {}{more}", next.printer.name),
            text: format!(
                "{percent} % · {}",
                next.telemetry.job.as_deref().unwrap_or("—")
            ),
            percent,
        }
    }
}

fn is_printing(state: &str) -> bool {
    matches!(state, "RUNNING" | "PREPARE" | "PAUSE")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(state: &str, percent: u32, connection: &str) -> String {
        format!(
            "data: [{{\"printer\":{{\"id\":\"p\",\"name\":\"A1\"}},\"connection\":\"{connection}\",\"stale\":false,\"telemetry\":{{\"state\":\"{state}\",\"job\":\"куб\",\"progress_percent\":{percent},\"remaining_minutes\":5}}}}]\n\n"
        )
    }

    fn alerts(notices: &[Notice]) -> usize {
        notices
            .iter()
            .filter(|notice| matches!(notice, Notice::Alert { .. }))
            .count()
    }

    #[test]
    fn reports_the_end_of_a_print_once() {
        let mut watcher = Watcher::new(Words::default());
        // Закончено до запуска приложения: не новость.
        assert_eq!(
            watcher.feed(&event("FINISH", 100, "connected")),
            [Notice::Quiet]
        );
        let started = watcher.feed(&event("RUNNING", 1, "connected"));
        assert!(matches!(
            started.as_slice(),
            [Notice::Live { percent: 1, .. }]
        ));
        // Те же данные не перерисовывают уведомление.
        assert!(watcher.feed(&event("RUNNING", 1, "connected")).is_empty());
        // Обрыв связи — не конец печати.
        assert_eq!(alerts(&watcher.feed(&event("IDLE", 0, "disconnected"))), 0);
        let done = event("FINISH", 100, "connected");
        let (head, tail) = done.split_at(done.len() / 2 - done.len() / 2 % 2);
        assert!(watcher.feed(head).is_empty());
        let done = watcher.feed(tail);
        assert_eq!(alerts(&done), 1);
        assert_eq!(done.last(), Some(&Notice::Quiet));
        assert_eq!(alerts(&watcher.feed(&event("IDLE", 0, "connected"))), 0);
    }
}
