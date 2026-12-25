//! Нагрузка программы на компьютер: само ядро и все процессы, которые оно
//! запустило, — окно (`WebView2`) и движок помощника.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{CpuRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Доля процессора считается между двумя замерами. Если прошлый был давно,
/// среднее за минуты выдавалось бы за текущую нагрузку.
const STALE: Duration = Duration::from_secs(10);

/// Замер. Доли процессора — от всех ядер, как в Диспетчере задач.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LoadReport {
    /// Доля программы, %; `None` — первый замер, сравнивать не с чем.
    pub app_cpu: Option<f32>,
    /// Память программы, байты.
    pub app_memory: u64,
    /// Доля всех программ, %.
    pub system_cpu: Option<f32>,
    /// Занятая память компьютера, байты.
    pub system_memory: u64,
    /// Вся память компьютера, байты.
    pub total_memory: u64,
}

/// Измеритель: помнит прошлый замер.
#[derive(Debug, Clone, Default)]
pub struct LoadMeter(Arc<Mutex<Option<(System, Instant)>>>);

impl LoadMeter {
    /// Делает замер. Обходит все процессы, поэтому вызывать вне асинхронного потока.
    #[must_use]
    pub fn measure(&self) -> LoadReport {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = slot.as_ref().is_some_and(|(_, at)| at.elapsed() < STALE);
        if !fresh {
            *slot = None;
        }
        let (system, at) = slot.get_or_insert_with(|| (System::new(), Instant::now()));
        *at = Instant::now();
        system.refresh_memory();
        system.refresh_cpu_specifics(CpuRefreshKind::nothing().with_cpu_usage());
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            // Без потоков: на Linux они выглядят как отдельные процессы.
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .without_tasks(),
        );

        let links = system
            .processes()
            .iter()
            .map(|(pid, process)| (*pid, (process.parent(), process.start_time())))
            .collect();
        let ours = family(Pid::from_u32(std::process::id()), &links);
        let (cpu, memory) = ours
            .iter()
            .filter_map(|pid| system.process(*pid))
            .fold((0.0, 0), |(cpu, memory), process| {
                (cpu + process.cpu_usage(), memory + process.memory())
            });
        #[allow(clippy::cast_precision_loss)] // ядер не бывает миллионы
        let cores = system.cpus().len().max(1) as f32;
        LoadReport {
            app_cpu: fresh.then_some(cpu / cores),
            app_memory: memory,
            system_cpu: fresh.then(|| system.global_cpu_usage()),
            system_memory: system.used_memory(),
            total_memory: system.total_memory(),
        }
    }
}

/// Процесс и все его потомки. Windows отдаёт номера завершённых процессов новым,
/// поэтому «потомок» старше родителя — чужой.
fn family(root: Pid, links: &HashMap<Pid, (Option<Pid>, u64)>) -> HashSet<Pid> {
    let mut found = HashSet::from([root]);
    loop {
        let more: Vec<Pid> = links
            .iter()
            .filter(|(pid, (parent, started))| {
                !found.contains(pid)
                    && parent.is_some_and(|parent| {
                        found.contains(&parent)
                            && links.get(&parent).is_some_and(|(_, born)| born <= started)
                    })
            })
            .map(|(pid, _)| *pid)
            .collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_takes_descendants_and_skips_reused_numbers() {
        let pid = Pid::from_u32;
        let links = HashMap::from([
            (pid(1), (None, 5)),
            (pid(10), (Some(pid(1)), 100)),
            (pid(11), (Some(pid(10)), 101)),
            (pid(12), (Some(pid(11)), 102)),
            // Родитель с номером 10 был раньше нашего.
            (pid(13), (Some(pid(10)), 50)),
            (pid(14), (Some(pid(1)), 100)),
        ]);
        assert_eq!(
            family(pid(10), &links),
            HashSet::from([pid(10), pid(11), pid(12)])
        );
    }

    #[test]
    fn first_measure_has_no_cpu_and_the_next_one_does() {
        let meter = LoadMeter::default();
        let first = meter.measure();
        assert_eq!(first.app_cpu, None);
        assert!(first.app_memory > 0 && first.total_memory > first.app_memory);
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let cpu = meter.measure().app_cpu.expect("второй замер");
        assert!((0.0..=100.5).contains(&cpu), "{cpu}");
    }
}
