use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Estimate {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub expected_turns: u32,
}

pub fn estimate(handoff: &str, checkpoint: &str, turns: u32) -> Estimate {
    let turns_count = i64::from(turns);
    let text_tokens = (handoff.len() + checkpoint.len()).div_ceil(4) as i64;
    // shortcut: assumes 8K startup context, 2K added context and 1K output per turn,
    // use measured runs to revise these planning defaults once representative data exists.
    Estimate {
        input_tokens: turns_count * (8_000 + text_tokens)
            + 2_000 * turns_count * (turns_count + 1) / 2,
        output_tokens: 1_000 * turns_count,
        expected_turns: turns,
    }
}

#[derive(Default, Serialize)]
pub struct Actual {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cached_input_tokens: Option<i64>,
    pub cache_write_input_tokens: Option<i64>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub source: Option<&'static str>,
}

impl Actual {
    pub fn from_provider(provider: &str, event: &Value) -> Self {
        let (usage, cache_key, source) = match provider {
            "claude" => (&event["usage"], "cache_read_input_tokens", "claude_result"),
            "codex" => (
                &event["usage"],
                "cached_input_tokens",
                "codex_turn_completed",
            ),
            _ => (
                &event["result"]["usage"],
                "cache_read_tokens",
                "antigravity_result",
            ),
        };
        let count = |key: &str| usage[key].as_i64().filter(|n| *n >= 0);
        let cached_input_tokens = count(cache_key);
        let cache_write_input_tokens = count("cache_creation_input_tokens");
        let mut input_tokens = count("input_tokens");
        if provider == "claude" {
            input_tokens = input_tokens
                .and_then(|n| n.checked_add(cached_input_tokens.unwrap_or(0)))
                .and_then(|n| n.checked_add(cache_write_input_tokens.unwrap_or(0)));
        }
        let output_tokens = count("output_tokens");
        let model = event["modelUsage"]
            .as_object()
            .filter(|models| models.len() == 1)
            .and_then(|models| models.keys().next().cloned());
        Self {
            input_tokens,
            output_tokens,
            cached_input_tokens,
            cache_write_input_tokens,
            model,
            source: (input_tokens.is_some() || output_tokens.is_some()).then_some(source),
            ..Self::default()
        }
    }
}
