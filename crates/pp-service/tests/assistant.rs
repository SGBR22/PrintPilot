//! Цикл агента на поддельном сервере модели: инструменты, запреты, предел шагов.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::{Json, Router, routing::post};
use pp_domain::{MaterialType, SpoolInput};
use pp_service::assistant::agent::{self, ChatTurn, Endpoint, Role, Step, UiAction};
use pp_service::assistant::{AssistantError, ToolContext};
use pp_service::{SpoolService, SystemDescriptor, SystemService};
use pp_store::{connect, migrate};
use serde_json::{Value, json};

#[derive(Default)]
struct Fake {
    replies: VecDeque<Value>,
    requests: Vec<Value>,
    auth: Vec<String>,
}

type Shared = Arc<Mutex<Fake>>;

async fn completions(
    State(fake): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    let mut fake = fake.lock().expect("lock");
    fake.requests.push(body);
    let auth = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    fake.auth.push(auth);
    // Пустая очередь — модель снова просит инструмент (зацикливание).
    let message = fake
        .replies
        .pop_front()
        .unwrap_or_else(|| tool_call("get_inventory", "{}"));
    Json(json!({"choices": [{"message": message}]}))
}

fn tool_call(name: &str, arguments: &str) -> Value {
    json!({"role": "assistant", "content": null, "tool_calls": [
        {"id": "call_1", "type": "function", "function": {"name": name, "arguments": arguments}}
    ]})
}

fn text(content: &str) -> Value {
    json!({"role": "assistant", "content": content})
}

struct Harness {
    _dir: tempfile::TempDir,
    fake: Shared,
    endpoint: Endpoint,
    context: ToolContext,
}

async fn harness(replies: Vec<Value>) -> Harness {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    let spools = SpoolService::new(pool.clone());
    spools
        .create(SpoolInput {
            manufacturer: "eSun".into(),
            name: "PLA+".into(),
            material: MaterialType::Pla,
            color_hex: "#101010".into(),
            color_name: Some("Чёрный".into()),
            nominal_weight_g: 1_000,
            remaining_weight_g: 800,
            purchase_cost: None,
            note: None,
        })
        .await
        .expect("spool");
    let system = SystemService::new(
        pool,
        SystemDescriptor {
            data_dir: String::new(),
            log_dir: String::new(),
            db_path: String::new(),
            is_desktop: false,
            started_at: chrono::Utc::now(),
            app_version: "test".into(),
            build_target: "test".into(),
        },
    );
    let fake: Shared = Arc::new(Mutex::new(Fake {
        replies: replies.into(),
        ..Fake::default()
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = Router::new()
        .route("/v1/chat/completions", post(completions))
        .with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    Harness {
        _dir: dir,
        fake,
        endpoint: Endpoint {
            base: format!("http://{addr}"),
            key: "secret".into(),
        },
        context: ToolContext {
            spools,
            system,
            printers: None,
        },
    }
}

fn ask(content: &str) -> Vec<ChatTurn> {
    vec![ChatTurn {
        role: Role::User,
        content: content.into(),
    }]
}

async fn run(harness: &Harness, question: &str) -> Result<agent::ChatReply, AssistantError> {
    agent::converse(
        &reqwest::Client::new(),
        &harness.endpoint,
        &ask(question),
        &harness.context,
    )
    .await
}

#[tokio::test]
async fn tool_result_reaches_model_and_loop_finishes() {
    let harness = harness(vec![
        tool_call("get_inventory", "{}"),
        text("<think>считаю</think>Чёрного PLA+ осталось 800 г."),
    ])
    .await;
    let reply = run(&harness, "сколько чёрного PLA осталось?")
        .await
        .expect("reply");
    assert_eq!(reply.reply, "Чёрного PLA+ осталось 800 г.");
    assert_eq!(
        reply.steps,
        vec![Step {
            tool: "get_inventory".into(),
            ok: true
        }]
    );
    let fake = harness.fake.lock().expect("lock");
    assert_eq!(fake.requests.len(), 2);
    assert!(fake.auth.iter().all(|auth| auth == "Bearer secret"));
    let tool_message = fake.requests[1]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["role"] == "tool")
        .expect("tool message")
        .clone();
    let content = tool_message["content"].as_str().expect("content");
    assert!(content.contains("Чёрный") && content.contains("800"));
}

#[tokio::test]
async fn inventory_filter_keeps_only_low_spools() {
    let harness = harness(vec![
        tool_call("get_inventory", r#"{"below_percent": 50}"#),
        text("Ничего не заканчивается."),
    ])
    .await;
    run(&harness, "что скоро закончится?").await.expect("reply");
    let fake = harness.fake.lock().expect("lock");
    let content = fake.requests[1]["messages"]
        .as_array()
        .expect("messages")
        .last()
        .expect("message")["content"]
        .as_str()
        .expect("content")
        .to_owned();
    // Единственная катушка заполнена на 80 %, фильтр её убирает.
    assert!(content.contains(r#""spools":[]"#), "{content}");
}

#[tokio::test]
async fn unknown_tool_is_refused_not_executed() {
    let harness = harness(vec![
        tool_call("set_temperature", r#"{"bed": 100}"#),
        text("Не могу."),
    ])
    .await;
    let reply = run(&harness, "нагрей стол до 100").await.expect("reply");
    assert_eq!(
        reply.steps,
        vec![Step {
            tool: "set_temperature".into(),
            ok: false
        }]
    );
    let fake = harness.fake.lock().expect("lock");
    let last = fake.requests[1]["messages"]
        .as_array()
        .expect("messages")
        .last()
        .expect("message")
        .clone();
    assert!(
        last["content"]
            .as_str()
            .expect("content")
            .contains("недоступен")
    );
}

#[tokio::test]
async fn endless_tool_calls_stop_after_limit() {
    let harness = harness(Vec::new()).await;
    assert!(matches!(
        run(&harness, "покажи склад").await,
        Err(AssistantError::TooManySteps)
    ));
    assert_eq!(harness.fake.lock().expect("lock").requests.len(), 6);
}

#[tokio::test]
async fn open_screen_accepts_only_known_screens() {
    let harness = harness(vec![
        tool_call("open_screen", r#"{"screen": "file:///etc"}"#),
        tool_call("open_screen", r#"{"screen": "materials"}"#),
        text("Открыл склад."),
    ])
    .await;
    let reply = run(&harness, "открой склад").await.expect("reply");
    assert_eq!(
        reply.actions,
        vec![UiAction::Navigate {
            screen: "materials".into()
        }]
    );
    assert_eq!(
        reply.steps.iter().map(|step| step.ok).collect::<Vec<_>>(),
        [false, true]
    );
}

#[test]
fn history_from_client_is_validated() {
    assert!(agent::validate(&[]).is_err());
    assert!(
        agent::validate(&[ChatTurn {
            role: Role::Assistant,
            content: "привет".into()
        }])
        .is_err()
    );
    assert!(agent::validate(&ask(&"я".repeat(agent::MAX_CHARS + 1))).is_err());
    assert!(agent::validate(&ask("привет")).is_ok());
}
