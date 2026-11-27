//! Пути приложения: данные, журналы, файл базы.
//!
//! Приоритет: переменная окружения → каталог платформы → ошибка. Каталог
//! данных намеренно не совпадает с каталогом репозитория: рабочая база
//! предыдущей версии (`data/print_pilot.db`) не открывается и не изменяется.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::error::InitError;

/// Откуда взялся каталог данных.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSource {
    /// Задан переменной окружения `PRINTPILOT_DATA_DIR`.
    Environment,
    /// Каталог платформы (Windows: `%LOCALAPPDATA%`, Linux: `~/.local/share`).
    PlatformDefault,
    /// Задан программно (используется тестами и встраиваемыми сценариями).
    Custom,
}

/// Все пути, которыми пользуется ядро.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// Каталог данных приложения.
    pub data_dir: PathBuf,
    /// Каталог журналов.
    pub log_dir: PathBuf,
    /// Файл базы данных SQLite.
    pub db_path: PathBuf,
    /// Источник каталога данных.
    pub source: PathSource,
}

impl AppPaths {
    /// Переменная окружения для переопределения каталога данных.
    pub const ENV_DATA_DIR: &'static str = "PRINTPILOT_DATA_DIR";

    /// Определяет пути по окружению и платформе.
    pub fn resolve() -> Result<Self, InitError> {
        match std::env::var_os(Self::ENV_DATA_DIR) {
            Some(value) if !value.is_empty() => Ok(Self::for_data_dir(
                PathBuf::from(value),
                PathSource::Environment,
            )),
            _ => {
                let project = ProjectDirs::from("dev", "PrintPilot", "PrintPilot Studio")
                    .ok_or(InitError::NoDataDirectory)?;
                Ok(Self::for_data_dir(
                    project.data_local_dir().to_path_buf(),
                    PathSource::PlatformDefault,
                ))
            }
        }
    }

    /// Строит пути вокруг заданного каталога данных.
    #[must_use]
    pub fn for_data_dir(data_dir: impl Into<PathBuf>, source: PathSource) -> Self {
        let data_dir = data_dir.into();
        Self {
            log_dir: data_dir.join("logs"),
            db_path: data_dir.join("studio.sqlite3"),
            data_dir,
            source,
        }
    }

    /// Создаёт каталоги данных и журналов.
    pub fn ensure_directories(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.log_dir)?;
        Ok(())
    }

    /// Каталог данных в виде строки для диагностики.
    #[must_use]
    pub fn data_dir_display(&self) -> String {
        display(&self.data_dir)
    }

    /// Каталог журналов в виде строки для диагностики.
    #[must_use]
    pub fn log_dir_display(&self) -> String {
        display(&self.log_dir)
    }

    /// Путь к базе в виде строки для диагностики.
    #[must_use]
    pub fn db_path_display(&self) -> String {
        display(&self.db_path)
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_paths_under_data_dir() {
        let paths = AppPaths::for_data_dir(PathBuf::from("C:/tmp/pp"), PathSource::Custom);
        assert_eq!(paths.db_path, PathBuf::from("C:/tmp/pp/studio.sqlite3"));
        assert_eq!(paths.log_dir, PathBuf::from("C:/tmp/pp/logs"));
        assert_eq!(paths.source, PathSource::Custom);
    }

    #[test]
    fn creates_directories() {
        let dir = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::for_data_dir(dir.path().join("nested"), PathSource::Custom);
        paths.ensure_directories().expect("create");
        assert!(paths.data_dir.is_dir());
        assert!(paths.log_dir.is_dir());
    }
}
