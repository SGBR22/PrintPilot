//! Самообучение помощника: какие запомненные факты подставить в разговор.
//!
//! Модель не дообучается: она получает подходящие факты в начале разговора.
//! Контекст модели мал (8K токенов), поэтому в него идут только факты,
//! похожие на вопрос, и самые свежие — не больше бюджета символов.

use pp_store::memory::Fact;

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

/// Факты для разговора: сначала похожие на запрос, затем самые свежие.
///
/// `facts` — от новых к старым, как их отдаёт хранилище.
#[must_use]
pub fn relevant<'a>(facts: &'a [Fact], query: &str, budget: usize) -> Vec<&'a str> {
    let stems = stems(query);
    let matches = |fact: &Fact| {
        let text = fact.text.to_lowercase();
        stems.iter().any(|stem| text.contains(stem.as_str()))
    };
    let (similar, other): (Vec<&Fact>, Vec<&Fact>) = facts.iter().partition(|fact| matches(fact));
    let mut used = 0;
    let mut picked = Vec::new();
    for fact in similar.into_iter().chain(other) {
        let size = fact.text.chars().count() + 3;
        if used + size > budget {
            continue;
        }
        used += size;
        picked.push(fact.text.as_str());
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: i64, text: &str) -> Fact {
        Fact {
            id,
            text: text.into(),
            created_at: String::new(),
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
        assert_eq!(picked[0], "Чёрный PETG eSun печатаю при 235/75");
        assert_eq!(picked.len(), 3);

        let tight = relevant(&facts, "что-то", 25);
        assert_eq!(tight, vec!["Принтер называю Вася"]);
    }

    #[test]
    fn facts_are_one_line_and_bounded() {
        assert_eq!(normalize("  a\n b  ").unwrap(), "a b");
        assert!(normalize("   ").is_err());
        assert!(normalize(&"я".repeat(MAX_FACT_CHARS + 1)).is_err());
    }
}
