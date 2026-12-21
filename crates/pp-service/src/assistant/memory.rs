//! Самообучение помощника: чему он научился и что из этого нужно сейчас.
//!
//! Веса модели не меняются. Помощник копит опыт: выводы из разговоров, удачные
//! ответы и исправления; перед ответом получает подходящее, а оценки
//! пользователя поднимают полезное и вытесняют вредное.

use pp_store::memory::{Episode, Fact};

use super::AssistantError;

/// Сколько символов фактов попадает в разговор.
pub const PROMPT_BUDGET: usize = 1_800;
/// Самый длинный факт.
pub const MAX_FACT_CHARS: usize = 300;

/// Приводит факт к одной строке и проверяет длину.
pub fn normalize(text: &str) -> Result<String, AssistantError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(AssistantError::Invalid("пустой факт".into()));
    }
    if text.chars().count() > MAX_FACT_CHARS {
        return Err(AssistantError::Invalid(format!(
            "факт длиннее {MAX_FACT_CHARS} символов"
        )));
    }
    Ok(text)
}

/// Основы слов запроса: первые четыре буквы, чтобы «чёрного» находило «чёрный».
fn stems(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(|word| word.chars().take(4).collect())
        .collect()
}

/// Факты для разговора: сначала похожие на запрос, затем остальные; среди
/// равных — те, что чаще помогали, и самые свежие.
///
/// `facts` — от новых к старым, как их отдаёт хранилище.
#[must_use]
pub fn relevant<'a>(facts: &'a [Fact], query: &str, budget: usize) -> Vec<&'a Fact> {
    let stems = stems(query);
    let mut ranked: Vec<(bool, &Fact)> = facts
        .iter()
        .map(|fact| {
            let text = fact.text.to_lowercase();
            (stems.iter().any(|stem| text.contains(stem.as_str())), fact)
        })
        .collect();
    ranked.sort_by_key(|(similar, fact)| std::cmp::Reverse((*similar, fact.score)));
    let mut used = 0;
    let mut picked = Vec::new();
    for (_, fact) in ranked {
        let size = fact.text.chars().count() + 3;
        if used + size > budget {
            continue;
        }
        used += size;
        picked.push(fact);
    }
    picked
}

/// Сколько случаев из опыта попадает в разговор.
const MAX_EXAMPLES: usize = 3;

/// Случаи, похожие на вопрос: совпала хотя бы половина его слов.
///
/// Исправления идут первыми: повторить ошибку хуже, чем забыть удачу.
#[must_use]
pub fn similar<'a>(episodes: &'a [Episode], query: &str) -> Vec<&'a Episode> {
    let stems = stems(query);
    let mut ranked: Vec<(bool, usize, &Episode)> = episodes
        .iter()
        // Неудача без пояснения ничему не учит.
        .filter(|episode| episode.score > 0 || episode.correction.is_some())
        .filter_map(|episode| {
            let text = episode.question.to_lowercase();
            let hits = stems
                .iter()
                .filter(|stem| text.contains(stem.as_str()))
                .count();
            (hits > 0 && hits * 2 >= stems.len()).then_some((
                episode.correction.is_some(),
                hits,
                episode,
            ))
        })
        .collect();
    ranked.sort_by_key(|(fixed, hits, _)| std::cmp::Reverse((*fixed, *hits)));
    ranked
        .into_iter()
        .take(MAX_EXAMPLES)
        .map(|(_, _, episode)| episode)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: i64, text: &str) -> Fact {
        Fact {
            id,
            text: text.into(),
            created_at: String::new(),
            learned: false,
            score: 0,
        }
    }

    #[test]
    fn similar_facts_come_first_and_budget_is_kept() {
        let facts = vec![
            fact(3, "Принтер называю Вася"),
            fact(2, "Чёрный PETG eSun печатаю при 235/75"),
            fact(1, "Работаю по выходным"),
        ];
        let picked = relevant(&facts, "сколько осталось чёрного петг?", PROMPT_BUDGET);
        assert_eq!(picked[0].text, "Чёрный PETG eSun печатаю при 235/75");
        assert_eq!(picked.len(), 3);

        let tight = relevant(&facts, "что-то", 25);
        assert_eq!(tight.len(), 1);
        assert_eq!(tight[0].text, "Принтер называю Вася");

        // При равном сходстве вперёд идёт то, что чаще помогало.
        let mut scored = facts.clone();
        scored[2].score = 3;
        assert_eq!(relevant(&scored, "что-то", 25)[0].id, 1);
    }

    #[test]
    fn only_similar_and_useful_experience_is_recalled() {
        let episode = |id, question: &str, score, correction: Option<&str>| Episode {
            id,
            question: question.into(),
            tools: Vec::new(),
            answer: String::new(),
            correction: correction.map(Into::into),
            score,
        };
        let list = vec![
            episode(1, "сколько осталось чёрного PETG", 1, None),
            episode(
                2,
                "сколько осталось белого PETG",
                -1,
                Some("смотри по остатку"),
            ),
            episode(3, "сколько осталось PETG", -1, None),
            episode(4, "открой настройки", 1, None),
        ];
        let ids: Vec<_> = similar(&list, "сколько осталось PETG?")
            .iter()
            .map(|episode| episode.id)
            .collect();
        assert_eq!(ids, [2, 1]);
        assert!(similar(&list, "какая погода").is_empty());
        assert!(similar(&list, "").is_empty());
    }

    #[test]
    fn facts_are_one_line_and_bounded() {
        assert_eq!(normalize("  a\n b  ").unwrap(), "a b");
        assert!(normalize("   ").is_err());
        assert!(normalize(&"я".repeat(MAX_FACT_CHARS + 1)).is_err());
    }
}
