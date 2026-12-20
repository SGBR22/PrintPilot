//! Действия помощника: модель только предлагает, выполняет — подтверждение
//! пользователя в интерфейсе.
//!
//! Список разрешённых действий закрыт: нагрев, вентиляторы, подсветка,
//! склад и записи лаборатории. Движение осей, запуск, пауза и отмена печати, макросы и аварийные
//! команды собрать отсюда нельзя.

use pp_domain::lab::{Note, NoteInput, NoteKind, Project, ProjectInput, ProjectStatus};
use pp_domain::printers::{Heater, PrinterCommand, PrinterSnapshot};
use pp_domain::{Spool, SpoolInput};
use serde_json::{Value, json};

use super::agent::ToolContext;

/// Действие, ожидающее подтверждения.
#[derive(Debug, Clone)]
pub enum Action {
    /// Команда принтеру из разрешённого списка.
    Printer {
        /// Принтер.
        printer_id: String,
        /// Команда.
        command: PrinterCommand,
    },
    /// Новая катушка на складе.
    AddSpool(SpoolInput),
    /// Новая заметка или запись эксперимента.
    AddNote(NoteInput),
    /// Новый проект.
    CreateProject(ProjectInput),
    /// Новый остаток катушки.
    SetRemaining {
        /// Катушка.
        spool_id: String,
        /// Остаток, г.
        grams: i64,
    },
}

/// Предложенное действие с описанием для пользователя.
#[derive(Debug, Clone)]
pub struct Proposal {
    /// Действие.
    pub action: Action,
    /// Что будет сделано, по-русски.
    pub summary: String,
}

/// Описания инструментов-действий для модели.
pub fn tools() -> Vec<Value> {
    let printer = json!({"type": "string", "description": "Имя принтера; можно не указывать, если принтер один"});
    vec![
        json!({"type": "function", "function": {
            "name": "set_temperature",
            "description": "Предложить нагрев или охлаждение сопла или стола. 0 — выключить нагрев. Выполнится после подтверждения пользователем.",
            "parameters": {"type": "object", "properties": {
                "printer": printer,
                "heater": {"type": "string", "enum": ["nozzle", "bed"]},
                "celsius": {"type": "integer", "minimum": 0, "maximum": 350}
            }, "required": ["heater", "celsius"]}
        }}),
        json!({"type": "function", "function": {
            "name": "set_fan",
            "description": "Предложить скорость вентилятора в процентах. Без fan — обдув модели; fan — id из get_printers. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "printer": printer,
                "fan": {"type": "string"},
                "percent": {"type": "integer", "minimum": 0, "maximum": 100}
            }, "required": ["percent"]}
        }}),
        json!({"type": "function", "function": {
            "name": "set_light",
            "description": "Предложить включить или выключить подсветку. light — node из get_printers, по умолчанию первая. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "printer": printer,
                "light": {"type": "string"},
                "on": {"type": "boolean"}
            }, "required": ["on"]}
        }}),
        json!({"type": "function", "function": {
            "name": "add_spool",
            "description": "Предложить добавить катушку на склад. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "manufacturer": {"type": "string"},
                "name": {"type": "string", "description": "Линейка или артикул, например PLA Basic"},
                "material": {"type": "string", "enum": ["pla", "petg", "abs", "asa", "tpu", "pa", "pc", "hips", "support", "other"]},
                "color_hex": {"type": "string", "description": "Цвет #rrggbb"},
                "color_name": {"type": "string", "description": "Название цвета по-русски, например Белый"},
                "nominal_weight_g": {"type": "integer", "minimum": 1},
                "remaining_weight_g": {"type": "integer", "minimum": 0}
            }, "required": ["manufacturer", "name", "material", "color_hex", "nominal_weight_g"]}
        }}),
        json!({"type": "function", "function": {
            "name": "set_spool_remaining",
            "description": "Предложить новый остаток катушки в граммах. spool_id — точный id из get_inventory: сначала вызови get_inventory, не придумывай id. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "spool_id": {"type": "string"},
                "remaining_g": {"type": "integer", "minimum": 0}
            }, "required": ["spool_id", "remaining_g"]}
        }}),
        json!({"type": "function", "function": {
            "name": "add_note",
            "description": "Предложить запись в лабораторию. Проба или калибровка — kind=experiment с params, result и rating; \
        просто мысль — kind=note с body. Пиши только то, что сказал пользователь, ничего не додумывай. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "kind": {"type": "string", "enum": ["note", "experiment"]},
                "title": {"type": "string", "maxLength": 200},
                "body": {"type": "string"},
                "project": {"type": "string", "description": "Название проекта, если запись к нему"},
                "params": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Что меняли: параметр → значение, например {\"обдув\": \"60%\"}"},
                "result": {"type": "string", "description": "Итог словами пользователя"},
                "rating": {"type": "integer", "minimum": 1, "maximum": 5}
            }, "required": ["title"]}
        }}),
        json!({"type": "function", "function": {
            "name": "create_project",
            "description": "Предложить новый проект в лаборатории. Выполнится после подтверждения.",
            "parameters": {"type": "object", "properties": {
                "name": {"type": "string", "maxLength": 120},
                "description": {"type": "string"},
                "status": {"type": "string", "enum": ["idea", "active", "done", "archived"]}
            }, "required": ["name"]}
        }}),
    ]
}

/// Имена инструментов-действий.
pub const NAMES: [&str; 7] = [
    "set_temperature",
    "set_fan",
    "set_light",
    "add_spool",
    "set_spool_remaining",
    "add_note",
    "create_project",
];

/// Проверяет аргументы и собирает предложение; ничего не выполняет.
pub async fn propose(name: &str, args: &Value, context: &ToolContext) -> Result<Proposal, String> {
    match name {
        "set_temperature" | "set_fan" | "set_light" => propose_printer(name, args, context),
        "add_spool" => {
            let mut fields = args.clone();
            if fields.get("remaining_weight_g").is_none() {
                fields["remaining_weight_g"] = fields["nominal_weight_g"].clone();
            }
            let input: SpoolInput = serde_json::from_value(fields)
                .map_err(|error| format!("неверные поля: {error}"))?;
            Spool::create(input.clone()).map_err(|error| error.to_string())?;
            let summary = format!(
                "Добавить катушку: {} {}, {}, {}, {} г",
                input.manufacturer,
                input.name,
                material_label(&input),
                input
                    .color_name
                    .clone()
                    .unwrap_or_else(|| input.color_hex.clone()),
                input.remaining_weight_g,
            );
            Ok(Proposal {
                action: Action::AddSpool(input),
                summary,
            })
        }
        "set_spool_remaining" => {
            let spool_id = args["spool_id"].as_str().unwrap_or_default();
            let grams = args["remaining_g"].as_i64().ok_or("нужен remaining_g")?;
            let spool = context
                .spools
                .get(spool_id)
                .await
                .map_err(|_| {
                    format!(
                        "катушки с id «{spool_id}» нет: вызови get_inventory и возьми id оттуда"
                    )
                })?
                .spool;
            if grams < 0 || grams > spool.nominal_weight_g {
                return Err(format!(
                    "остаток должен быть от 0 до {} г",
                    spool.nominal_weight_g
                ));
            }
            Ok(Proposal {
                summary: format!(
                    "Остаток катушки {} {}: {} г → {} г",
                    spool.manufacturer, spool.name, spool.remaining_weight_g, grams
                ),
                action: Action::SetRemaining {
                    spool_id: spool.id,
                    grams,
                },
            })
        }
        "add_note" => {
            let project_id = match args["project"].as_str().map(str::trim) {
                None | Some("") => None,
                Some(name) => Some(project_by_name(name, context).await?),
            };
            let params: std::collections::BTreeMap<String, String> =
                serde_json::from_value(args["params"].clone()).unwrap_or_default();
            // Параметры или оценка — это эксперимент, как бы модель его ни назвала.
            let kind = if !params.is_empty() || args["rating"].is_u64() {
                NoteKind::Experiment
            } else {
                serde_json::from_value(args["kind"].clone()).unwrap_or(NoteKind::Note)
            };
            let input = NoteInput {
                kind,
                title: args["title"].as_str().unwrap_or_default().to_owned(),
                body: args["body"].as_str().unwrap_or_default().to_owned(),
                tags: Vec::new(),
                project_id,
                printer_id: None,
                spool_id: None,
                params,
                result: args["result"].as_str().unwrap_or_default().to_owned(),
                rating: args["rating"]
                    .as_u64()
                    .map(|rating| u8::try_from(rating).unwrap_or(u8::MAX)),
            };
            let note = Note::create(input.clone()).map_err(|error| error.to_string())?;
            Ok(Proposal {
                summary: note_summary(&note),
                action: Action::AddNote(input),
            })
        }
        "create_project" => {
            let input = ProjectInput {
                name: args["name"].as_str().unwrap_or_default().to_owned(),
                status: serde_json::from_value(args["status"].clone())
                    .unwrap_or(ProjectStatus::Idea),
                description: args["description"].as_str().unwrap_or_default().to_owned(),
                due_date: None,
                tags: Vec::new(),
                files: Vec::new(),
                spool_ids: Vec::new(),
            };
            let project = Project::create(input.clone()).map_err(|error| error.to_string())?;
            Ok(Proposal {
                summary: format!("Создать проект «{}» в лаборатории", project.name),
                action: Action::CreateProject(input),
            })
        }
        _ => Err("инструмент недоступен".into()),
    }
}

fn material_label(input: &SpoolInput) -> String {
    serde_json::to_value(input.material)
        .ok()
        .and_then(|value| value.as_str().map(str::to_uppercase))
        .unwrap_or_default()
}

fn propose_printer(name: &str, args: &Value, context: &ToolContext) -> Result<Proposal, String> {
    let printers = context.printers.as_ref().ok_or("принтеры не подключены")?;
    let snapshots = printers.subscribe().borrow().clone();
    let wanted = args["printer"].as_str().map(str::trim).unwrap_or_default();
    let mut matches: Vec<&PrinterSnapshot> = snapshots
        .values()
        .filter(|snapshot| {
            wanted.is_empty()
                || snapshot.printer.name.eq_ignore_ascii_case(wanted)
                || snapshot.printer.id == wanted
        })
        .collect();
    let snapshot = match (matches.len(), wanted.is_empty()) {
        (1, _) => matches.remove(0),
        (0, _) => return Err(format!("принтер «{wanted}» не найден")),
        (_, true) => return Err("принтеров несколько: укажите имя".into()),
        _ => return Err(format!("имя «{wanted}» подходит нескольким принтерам")),
    };
    let printer_name = &snapshot.printer.name;
    let (command, summary) = match name {
        "set_temperature" => {
            let celsius = u32::try_from(args["celsius"].as_u64().ok_or("нужна температура")?)
                .map_err(|_| "слишком большая температура")?;
            let (heater, what) = match args["heater"].as_str() {
                Some("nozzle") => (Heater::Nozzle, "сопло"),
                Some("bed") => (Heater::Bed, "стол"),
                _ => return Err("heater: nozzle или bed".into()),
            };
            let summary = if celsius == 0 {
                format!("Выключить нагрев: {what} принтера {printer_name}")
            } else {
                format!("Нагреть {what} принтера {printer_name} до {celsius} °C")
            };
            (PrinterCommand::SetTemperature { heater, celsius }, summary)
        }
        "set_fan" => {
            let percent = u32::try_from(args["percent"].as_u64().ok_or("нужен percent")?)
                .map_err(|_| "неверный percent")?;
            match args["fan"].as_str() {
                Some(fan) => {
                    let state = snapshot
                        .telemetry
                        .fans
                        .iter()
                        .find(|state| state.id == fan && state.controllable)
                        .ok_or_else(|| {
                            format!("вентилятор «{fan}» не найден или не управляется")
                        })?;
                    let label = state.name.clone().unwrap_or_else(|| fan.to_owned());
                    (
                        PrinterCommand::SetFanSpeed {
                            fan: fan.to_owned(),
                            percent,
                        },
                        format!("Вентилятор «{label}» принтера {printer_name}: {percent} %"),
                    )
                }
                None => (
                    PrinterCommand::SetFan { percent },
                    format!("Обдув модели принтера {printer_name}: {percent} %"),
                ),
            }
        }
        _ => {
            let on = args["on"].as_bool().ok_or("нужно on: true или false")?;
            let lights = &snapshot.telemetry.lights;
            let node = match args["light"].as_str() {
                Some(node) => lights
                    .iter()
                    .find(|light| light.node == node)
                    .ok_or_else(|| format!("подсветка «{node}» не найдена"))?,
                None => lights.first().ok_or("у принтера нет подсветки")?,
            }
            .node
            .clone();
            let verb = if on {
                "Включить"
            } else {
                "Выключить"
            };
            (
                PrinterCommand::SetLight { node, on },
                format!("{verb} подсветку принтера {printer_name}"),
            )
        }
    };
    command.validate().map_err(|error| error.to_string())?;
    command
        .validate_limits(snapshot.capabilities.limits)
        .map_err(|error| error.to_string())?;
    Ok(Proposal {
        action: Action::Printer {
            printer_id: snapshot.printer.id.clone(),
            command,
        },
        summary,
    })
}

/// Выполняет подтверждённое действие.
pub async fn execute(action: Action, context: &ToolContext) -> Result<(), String> {
    match action {
        Action::Printer {
            printer_id,
            command,
        } => {
            let printers = context.printers.as_ref().ok_or("принтеры не подключены")?;
            printers
                .command(&printer_id, command)
                .await
                .map_err(|error| error.to_string())
        }
        Action::AddSpool(input) => context
            .spools
            .create(input)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Action::AddNote(input) => context
            .lab
            .create_note(input)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Action::CreateProject(input) => context
            .lab
            .create_project(input)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Action::SetRemaining { spool_id, grams } => {
            let spool = context
                .spools
                .get(&spool_id)
                .await
                .map_err(|error| error.to_string())?
                .spool;
            let input = SpoolInput {
                manufacturer: spool.manufacturer,
                name: spool.name,
                material: spool.material,
                color_hex: spool.color_hex,
                color_name: spool.color_name,
                nominal_weight_g: spool.nominal_weight_g,
                remaining_weight_g: grams,
                purchase_cost: spool.purchase_cost,
                note: spool.note,
            };
            context
                .spools
                .replace(&spool_id, input)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
    }
}

/// Проект по названию без учёта регистра; ошибка подсказывает модели, что есть.
async fn project_by_name(name: &str, context: &ToolContext) -> Result<String, String> {
    let projects = context
        .lab
        .projects()
        .await
        .map_err(|error| error.to_string())?;
    let wanted = name.to_lowercase();
    projects
        .iter()
        .find(|view| view.project.id == name || view.project.name.to_lowercase() == wanted)
        .map(|view| view.project.id.clone())
        .ok_or_else(|| {
            let names: Vec<&str> = projects
                .iter()
                .map(|view| view.project.name.as_str())
                .collect();
            format!("проекта «{name}» нет; есть: {}", names.join(", "))
        })
}

/// Что именно будет записано: пользователь подтверждает содержание, а не только заголовок.
fn note_summary(note: &Note) -> String {
    let mut parts = vec![match note.kind {
        NoteKind::Note => format!("Записать заметку «{}»", note.title),
        NoteKind::Experiment => format!("Записать эксперимент «{}»", note.title),
    }];
    if !note.params.is_empty() {
        let params: Vec<String> = note
            .params
            .iter()
            .map(|(key, value)| format!("{key} = {value}"))
            .collect();
        parts.push(params.join(", "));
    }
    for (label, text) in [("итог", &note.result), ("текст", &note.body)] {
        if !text.is_empty() {
            parts.push(format!("{label}: {}", short(text, 160)));
        }
    }
    if let Some(rating) = note.rating {
        parts.push(format!("оценка {rating}/5"));
    }
    parts.join("; ")
}

fn short(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
