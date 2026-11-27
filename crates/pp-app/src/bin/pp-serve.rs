//! Headless-запуск ядра PrintPilot Studio.
//!
//! Используется для разработки, e2e-проверок и как основа серверного режима:
//! тот же `pp_app::bootstrap`, что и в десктопной оболочке, но без Tauri.
//!
//! Переменные окружения: `PRINTPILOT_DATA_DIR`, `PRINTPILOT_PORT`, `PRINTPILOT_LOG`.

use std::process::ExitCode;

use pp_app::{CoreConfig, bootstrap};
use tracing::info;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pp-serve: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), pp_app::InitError> {
    let config = CoreConfig::from_env();
    let core = bootstrap(config).await?;

    // Единственный машинно-читаемый вывод бинаря: его парсят e2e-скрипты.
    println!("base_url={}", core.base_url());
    println!("session_token={}", core.session_token());

    let cancel = core.cancel_token();
    tokio::select! {
        signal = tokio::signal::ctrl_c() => {
            match signal {
                Ok(()) => info!("ctrl_c received"),
                Err(error) => tracing::warn!(error = %error, "failed to listen for ctrl_c"),
            }
        }
        () = cancel.cancelled() => info!("shutdown requested through api"),
    }

    core.shutdown().await?;
    println!("stopped");
    Ok(())
}
