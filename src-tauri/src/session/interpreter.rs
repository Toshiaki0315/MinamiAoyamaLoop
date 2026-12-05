//! Turns free-form player input into a [`Command`] using the LLM with a JSON
//! schema, falling back to the rule-based parser.

use crate::game::command::{intent_schema, parse_intent_json, parse_rule_based, Action, Command};
use crate::game::model::{names_match, normalize, Direction, Feature, GameWorld};
use crate::llm::{LlmClient, LlmError, LlmRequest};

pub const INTERPRETER_INSTRUCTIONS: &str = "あなたはレトロなテキストアドベンチャーのコマンド解析器です。\
プレイヤーの入力（日本語、または LOOK / GO NORTH / TAKE KEY / USE KEY ON DOOR のような英語）を、指定された JSON スキーマに沿って1つのコマンドに変換してください。\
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
    let command = sanitize(command, world);
    if is_move_without_direction(&command) {
        let rescued = offline();
        if rescued.action == Action::Move && !is_move_without_direction(&rescued) {
            return Interpretation::Fallback(rescued);
        }
    }
    if command.action != Action::Unknown {
        return Interpretation::Llm(command);
    }
    let rescued = offline();
    if rescued.action == Action::Unknown {
        return Interpretation::Llm(command);
    }
    Interpretation::Fallback(rescued)
}

/// fm sometimes puts an object in the room as the target of a move.
fn is_move_without_direction(command: &Command) -> bool {
    command.action == Action::Move && command.target.as_deref().and_then(Direction::parse).is_none()
}

/// Corrects common quirks in the LLM's structured output using the world
/// state: placeholder values, stray `item`s, and "put X into Y" read as take.
pub fn sanitize(command: Command, world: &GameWorld) -> Command {
    let target = command.target.filter(|t| !is_placeholder(t));
    let item = command.item.filter(|i| !is_placeholder(i));
    match command.action {
        Action::Use => sanitize_use(item, target, world),
        Action::Take => sanitize_take(item, target, world),
        action => Command { action, target, item: None },
    }
}

const PLACEHOLDERS: &[&str] = &["unknown", "none", "null", "nil", "undefined", "n/a", "なし", "-"];

fn is_placeholder(value: &str) -> bool {
    PLACEHOLDERS.contains(&normalize(value).as_str())
}

fn feature_here<'a>(world: &'a GameWorld, query: &str) -> Option<&'a Feature> {
    world.current_room().features.iter().find(|f| names_match(query, &f.id, &f.name, &f.aliases))
}

fn is_held(world: &GameWorld, query: &str) -> bool {
    world
        .player
        .inventory
        .iter()
        .filter_map(|id| world.item(id))
        .any(|i| names_match(query, &i.id, &i.name, &i.aliases))
}

/// `item` naming something in the room (a button) is really the target.
fn sanitize_use(item: Option<String>, target: Option<String>, world: &GameWorld) -> Command {
    let Some(item) = item else {
        return Command { action: Action::Use, target, item: None };
    };
    let names_feature = feature_here(world, &item).is_some() && !is_held(world, &item);
    if !names_feature {
        return Command { action: Action::Use, target, item: Some(item) };
    }
    Command { action: Action::Use, target: target.or(Some(item)), item: None }
}

/// "Put the coin into the locker" sometimes comes back as take.
fn sanitize_take(item: Option<String>, target: Option<String>, world: &GameWorld) -> Command {
    let puts_held_item = item.as_deref().is_some_and(|i| is_held(world, i))
        && target.as_deref().is_some_and(|t| feature_here(world, t).is_some());
    if puts_held_item {
        return Command { action: Action::Use, target, item };
    }
    Command { action: Action::Take, target, item: None }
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
        assert!(INTERPRETER_INSTRUCTIONS.contains("GO NORTH"), "English input is welcome");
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
    fn move_toward_an_object_uses_the_direction_in_the_input() {
        // Seen with the real fm: 「北へ行く」 → {"action":"move","target":"jukebox"}.
        let llm = MockLlmClient::with_responses([r#"{"action":"move","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "東へ行く");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Move).with_target("east")));
    }

    #[test]
    fn move_with_a_direction_is_kept() {
        let llm = MockLlmClient::with_responses([r#"{"action":"move","target":"east"}"#]);
        let got = interpret(&llm, &test_world(), "ひがし");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Move).with_target("east")));
    }

    #[test]
    fn move_without_a_direction_anywhere_is_left_to_the_engine() {
        let llm = MockLlmClient::with_responses([r#"{"action":"move","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "机のほうへ行く");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Move).with_target("desk")));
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

    // ---- sanitize -------------------------------------------------------

    /// Lobby: mail box (scenery), coin locker locked by the coin, red button
    /// trap. The player holds the coin.
    fn lobby() -> GameWorld {
        use crate::game::model::FeatureKind;
        let mut rooms = corridor(&["ロビー", "屋上"]);
        rooms[0].features.push(feature("mailbox", "郵便受け", FeatureKind::Scenery));
        rooms[0].features.push(container("coinlocker", "コインロッカー", &["key"], Some("coin")));
        rooms[0].features.push(feature("redbutton", "赤いボタン", FeatureKind::Trap { cause: "x".into() }));
        rooms[0].items.push("matches".into());
        let mut w = world(
            rooms,
            vec![item("coin", "百円玉"), item("key", "鍵"), item("matches", "マッチ")],
            10,
        );
        w.player.inventory.push("coin".into());
        w
    }

    fn cmd(action: Action) -> Command {
        Command::new(action)
    }

    #[test]
    fn placeholder_values_become_none() {
        let w = lobby();
        let got = sanitize(cmd(Action::Move).with_target("north").with_item("unknown"), &w);
        assert_eq!(got, cmd(Action::Move).with_target("north"));
        for placeholder in ["unknown", "None", "null", "なし", "-"] {
            let got = sanitize(cmd(Action::Unknown).with_target(placeholder), &w);
            assert_eq!(got, cmd(Action::Unknown), "{placeholder}");
        }
    }

    #[test]
    fn item_is_dropped_for_actions_that_take_none() {
        let w = lobby();
        let got = sanitize(cmd(Action::Inspect).with_target("mailbox").with_item("coin"), &w);
        assert_eq!(got, cmd(Action::Inspect).with_target("mailbox"));
        let got = sanitize(cmd(Action::Inventory).with_item("coin"), &w);
        assert_eq!(got, cmd(Action::Inventory));
    }

    #[test]
    fn use_with_item_equal_to_target_drops_item() {
        let w = lobby();
        let got = sanitize(cmd(Action::Use).with_target("redbutton").with_item("redbutton"), &w);
        assert_eq!(got, cmd(Action::Use).with_target("redbutton"));
    }

    #[test]
    fn use_with_feature_as_item_moves_it_to_target() {
        let w = lobby();
        let got = sanitize(cmd(Action::Use).with_item("赤いボタン"), &w);
        assert_eq!(got, cmd(Action::Use).with_target("赤いボタン"));
        let got = sanitize(cmd(Action::Use).with_item("redbutton").with_target("mailbox"), &w);
        assert_eq!(got, cmd(Action::Use).with_target("mailbox"));
    }

    #[test]
    fn use_keeps_real_items_even_when_not_held() {
        let w = lobby();
        let c = cmd(Action::Use).with_item("key").with_target("coinlocker");
        assert_eq!(sanitize(c.clone(), &w), c);
        let c = cmd(Action::Use).with_item("coin").with_target("coinlocker");
        assert_eq!(sanitize(c.clone(), &w), c);
    }

    #[test]
    fn take_held_item_onto_feature_becomes_use() {
        let w = lobby();
        let got = sanitize(cmd(Action::Take).with_target("coinlocker").with_item("coin"), &w);
        assert_eq!(got, cmd(Action::Use).with_item("coin").with_target("coinlocker"));
    }

    #[test]
    fn take_with_stray_item_keeps_take() {
        let w = lobby();
        let got = sanitize(cmd(Action::Take).with_target("matches").with_item("matches"), &w);
        assert_eq!(got, cmd(Action::Take).with_target("matches"));
        // Item not held: not a "put into", just a take.
        let got = sanitize(cmd(Action::Take).with_target("coinlocker").with_item("key"), &w);
        assert_eq!(got, cmd(Action::Take).with_target("coinlocker"));
    }

    #[test]
    fn interpret_sanitizes_llm_output() {
        let llm = MockLlmClient::with_responses([r#"{"target":"redbutton","action":"use","item":"redbutton"}"#]);
        let got = interpret(&llm, &lobby(), "赤いボタンを押す");
        assert_eq!(got, Interpretation::Llm(cmd(Action::Use).with_target("redbutton")));
    }

    /// Calls the real `fm` CLI. Run with `cargo test -- --ignored live_fm`.
    #[test]
    #[ignore = "requires macOS 27 fm with the license agreed"]
    fn live_fm_quirky_inputs_are_corrected() {
        use crate::game::engine::{apply, GameEvent};
        use crate::llm::fm::FmClient;
        type Expect = fn(&GameEvent) -> bool;
        let llm = FmClient::system();
        let cases: [(&str, Expect); 3] = [
            ("百円玉をロッカーに入れる", |e| matches!(e, GameEvent::Opened { feature, .. } if feature == "coinlocker")),
            ("赤いボタンを押す", |e| matches!(e, GameEvent::Died { .. })),
            ("東へ行く", |e| matches!(e, GameEvent::Moved { to: 1, .. })),
        ];
        for (input, expected) in cases {
            let mut w = lobby();
            let interpretation = interpret(&llm, &w, input);
            let answered = !matches!(interpretation, Interpretation::Unavailable { .. });
            assert!(answered, "{input}: {interpretation:?}");
            let events = apply(&mut w, interpretation.command()).events;
            assert!(events.iter().any(expected), "{input}: {interpretation:?} -> {events:?}");
        }
    }
}
