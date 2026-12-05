//! Turns free-form player input into a [`Command`] using the LLM with a JSON
//! schema, falling back to the rule-based parser.

use crate::game::command::{intent_schema, parse_intent_json, parse_rule_based, Action, Command};
use crate::game::model::GameWorld;
use crate::llm::{LlmClient, LlmError, LlmRequest};

pub const INTERPRETER_INSTRUCTIONS: &str = "あなたはレトロなテキストアドベンチャーのコマンド解析器です。\
プレイヤーの日本語の入力を、指定された JSON スキーマに沿って1つのコマンドに変換してください。\
target と item には、候補リストにある ID をそのまま使ってください。\
移動の target は north / east / south / west のいずれかです。\
解釈できない場合は action を unknown にしてください。";

/// How the command was obtained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Interpretation {
    Llm(Command),
    /// The LLM failed for this turn only (bad JSON, timeout, ...).
    Fallback(Command),
    /// The LLM is unavailable; the caller should stop asking it.
    Unavailable { command: Command, reason: String },
}

impl Interpretation {
    pub fn command(&self) -> &Command {
        match self {
            Interpretation::Llm(c) | Interpretation::Fallback(c) => c,
            Interpretation::Unavailable { command, .. } => command,
        }
    }
}

/// Builds the prompt listing every valid id the model may use.
pub fn build_prompt(world: &GameWorld, input: &str) -> String {
    let room = world.current_room();
    let exits: Vec<String> =
        room.exits.keys().map(|d| format!("{}({})", d.key(), d.label())).collect();
    let features: Vec<String> =
        room.features.iter().map(|f| format!("{}({})", f.id, f.name)).collect();
    let floor: Vec<String> = room.items.iter().map(|i| format!("{}({})", i, world.item_name(i))).collect();
    let held: Vec<String> =
        world.player.inventory.iter().map(|i| format!("{}({})", i, world.item_name(i))).collect();
    let list = |v: &[String]| if v.is_empty() { "なし".to_string() } else { v.join(", ") };
    format!(
        "現在地: {}\n移動できる方向: {}\nこの場所の対象: {}\n床にある物: {}\n所持品: {}\nプレイヤーの入力: {}",
        room.name,
        list(&exits),
        list(&features),
        list(&floor),
        list(&held),
        input
    )
}

pub fn build_request(world: &GameWorld, input: &str) -> LlmRequest {
    LlmRequest::new(build_prompt(world, input))
        .with_instructions(INTERPRETER_INSTRUCTIONS)
        .with_schema(intent_schema().to_string())
}

pub fn interpret(llm: &dyn LlmClient, world: &GameWorld, input: &str) -> Interpretation {
    let offline = || interpret_offline(world, input);
    let response = match llm.respond(&build_request(world, input)) {
        Ok(text) => text,
        Err(error @ LlmError::Unavailable(_)) => {
            return Interpretation::Unavailable { command: offline(), reason: error.to_string() };
        }
        Err(_) => return Interpretation::Fallback(offline()),
    };
    let Ok(command) = parse_intent_json(&response) else {
        return Interpretation::Fallback(offline());
    };
    if command.action != Action::Unknown {
        return Interpretation::Llm(command);
    }
    let rescued = offline();
    if rescued.action == Action::Unknown {
        return Interpretation::Llm(command);
    }
    Interpretation::Fallback(rescued)
}

/// Rule-based parsing only.
pub fn interpret_offline(world: &GameWorld, input: &str) -> Command {
    parse_rule_based(input, world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::solver::fixtures::*;
    use crate::llm::mock::MockLlmClient;

    fn test_world() -> GameWorld {
        let mut rooms = corridor(&["A", "B"]);
        let mut desk = container("desk", "机", &["key"], None);
        desk.aliases = vec!["つくえ".into()];
        rooms[0].features.push(desk);
        rooms[0].items.push("photo".into());
        rooms[1].features.push(exit("key"));
        let mut w = world(rooms, vec![item("key", "鍵"), item("memo", "メモ"), item("photo", "写真")], 10);
        w.player.inventory.push("memo".into());
        w
    }

    #[test]
    fn prompt_lists_candidates_and_input() {
        let w = test_world();
        let prompt = build_prompt(&w, "つくえをしらべる");
        assert!(prompt.contains("east(東)"));
        assert!(!prompt.contains("west(西)"));
        assert!(prompt.contains("desk(机)"));
        assert!(prompt.contains("photo(写真)"));
        assert!(prompt.contains("memo(メモ)"));
        assert!(!prompt.contains("door("), "features in other rooms must not leak");
        assert!(!prompt.contains("key("), "hidden items must not leak");
        assert!(prompt.contains("つくえをしらべる"));
    }

    #[test]
    fn request_carries_schema_and_instructions() {
        let req = build_request(&test_world(), "x");
        assert_eq!(req.instructions.as_deref(), Some(INTERPRETER_INSTRUCTIONS));
        let schema: serde_json::Value = serde_json::from_str(req.schema.as_deref().unwrap()).unwrap();
        assert_eq!(schema, intent_schema());
    }

    #[test]
    fn uses_llm_json() {
        let llm = MockLlmClient::with_responses([r#"{"action":"inspect","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "つくえをしらべる");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Inspect).with_target("desk")));
        assert_eq!(llm.requests().len(), 1);
    }

    #[test]
    fn bad_json_falls_back_to_rules() {
        let llm = MockLlmClient::with_responses(["えーと"]);
        let got = interpret(&llm, &test_world(), "つくえをしらべる");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Inspect).with_target("desk")));
    }

    #[test]
    fn timeout_falls_back_to_rules() {
        let llm = MockLlmClient::new();
        llm.push_error(LlmError::Timeout(std::time::Duration::from_secs(1)));
        let got = interpret(&llm, &test_world(), "東へ行く");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Move).with_target("east")));
    }

    #[test]
    fn unavailable_reports_reason() {
        let llm = MockLlmClient::new();
        llm.push_error(LlmError::Unavailable("no fm".into()));
        let got = interpret(&llm, &test_world(), "東");
        assert_eq!(
            got,
            Interpretation::Unavailable {
                command: Command::new(Action::Move).with_target("east"),
                reason: "LLM is unavailable: no fm".into()
            }
        );
    }

    #[test]
    fn llm_unknown_is_rescued_by_rules() {
        let llm = MockLlmClient::with_responses([r#"{"action":"unknown"}"#]);
        let got = interpret(&llm, &test_world(), "写真を取る");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Take).with_target("photo")));
    }

    #[test]
    fn llm_unknown_kept_when_rules_also_fail() {
        let llm = MockLlmClient::with_responses([r#"{"action":"unknown"}"#]);
        let got = interpret(&llm, &test_world(), "おどる");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Unknown)));
    }

    #[test]
    fn interpretation_command_accessor() {
        let c = Command::new(Action::Look);
        assert_eq!(Interpretation::Llm(c.clone()).command(), &c);
        assert_eq!(Interpretation::Fallback(c.clone()).command(), &c);
        assert_eq!(Interpretation::Unavailable { command: c.clone(), reason: String::new() }.command(), &c);
    }
}
