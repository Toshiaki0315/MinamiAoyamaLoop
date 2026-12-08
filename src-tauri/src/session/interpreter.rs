//! Turns free-form player input into a [`Command`] using the LLM with a JSON
//! schema, falling back to the rule-based parser.

use crate::game::command::{intent_schema, mentioned_ids, parse_intent_json, parse_rule_based, Action, Command};
use crate::game::model::{names_match, normalize, Direction, Feature, GameWorld};
use crate::llm::{LlmClient, LlmError, LlmRequest};

pub const INTERPRETER_INSTRUCTIONS: &str = "あなたはレトロなテキストアドベンチャーのコマンド解析器です。\
プレイヤーの入力（日本語、または LOOK / GO NORTH / TAKE KEY / USE KEY ON DOOR のような英語）を、指定された JSON スキーマに沿って1つのコマンドに変換してください。\
target と item には、候補リストにある ID をそのまま使ってください。\
番人に物を渡す（「ソーセージを番犬に渡す」）は use で、item に渡す物、target に番人を入れます。\
所持品どうしを組み合わせる（「乾電池を懐中電灯と組み合わせる」）も use で、item と target に所持品の ID を入れます。\
番号を入力する（「金庫に2985と入力」「ENTER 2985」）は enter で、code に数字、target に入力先を入れます。\
開けた物を閉める（「金庫を閉める」「CLOSE SAFE」）は close で、target に閉める物を入れます。\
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
    if command.action == Action::Enter && command.code.is_none() {
        return Interpretation::Fallback(offline());
    }
    if is_move_without_direction(&command) {
        let rescued = offline();
        if is_clear_reading(&rescued) {
            return Interpretation::Fallback(rescued);
        }
    }
    if command.action != Action::Unknown && !is_grounded(&command, world, input) {
        let rescued = offline();
        if rescued.action != Action::Unknown && rescued.target.is_some() {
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

/// A rule-based reading backed by an explicit word: a direction, or a verb
/// such as 押す / 取る / 入力 / 閉める (a bare object name only gives inspect).
fn is_clear_reading(command: &Command) -> bool {
    match command.action {
        Action::Move => !is_move_without_direction(command),
        Action::Use | Action::Take | Action::Enter | Action::Close => true,
        _ => false,
    }
}

/// Actions about one object, which the player has to name themself.
const SINGLE_OBJECT_ACTIONS: &[Action] = &[Action::Take, Action::Inspect, Action::Close];

/// Whether the LLM's target is something real that the player asked about.
/// fm sometimes answers with an English word that is no id at all
/// (「傘立てを調べる」 → umbrella), swaps in another candidate
/// (「フロッピーを取る」 → 本棚) or drops the object altogether
/// (「机を調べる」 → look). Moves are checked separately.
fn is_grounded(command: &Command, world: &GameWorld, input: &str) -> bool {
    let Some(target) = command.target.as_deref() else {
        return !drops_a_named_object(command, world, input);
    };
    if command.action == Action::Move {
        return true;
    }
    let Some(id) = resolve(world, target) else { return false };
    if !SINGLE_OBJECT_ACTIONS.contains(&command.action) {
        return true;
    }
    let mentioned = mentioned_ids(input, world);
    mentioned.is_empty() || mentioned.contains(&id)
}

/// A look, or a single-object action, with no target although the input
/// names something.
fn drops_a_named_object(command: &Command, world: &GameWorld, input: &str) -> bool {
    let about_an_object = command.action == Action::Look || SINGLE_OBJECT_ACTIONS.contains(&command.action);
    about_an_object && !mentioned_ids(input, world).is_empty()
}

/// The id `name` stands for: a direction, a feature here, or an item.
fn resolve(world: &GameWorld, name: &str) -> Option<String> {
    if let Some(direction) = Direction::parse(name) {
        return Some(direction.key().to_string());
    }
    if let Some(feature) = feature_here(world, name) {
        return Some(feature.id.clone());
    }
    world.items.values().find(|i| names_match(name, &i.id, &i.name, &i.aliases)).map(|i| i.id.clone())
}

/// fm sometimes puts an object in the room as the target of a move.
fn is_move_without_direction(command: &Command) -> bool {
    command.action == Action::Move && command.target.as_deref().and_then(Direction::parse).is_none()
}

/// Corrects common quirks in the LLM's structured output using the world
/// state: placeholder values, stray `item`s, "put X into Y" read as take, and
/// a look at one object (an inspection).
pub fn sanitize(command: Command, world: &GameWorld) -> Command {
    let target = command.target.filter(|t| !is_placeholder(t));
    let item = command.item.filter(|i| !is_placeholder(i));
    match command.action {
        Action::Use => sanitize_use(item, target, world),
        Action::Take => sanitize_take(item, target, world),
        Action::Look if target.as_deref().is_some_and(|t| Direction::parse(t).is_none()) => {
            Command { target, ..Command::new(Action::Inspect) }
        }
        action => Command { action, target, item: None, code: command.code },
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
        return Command { target, ..Command::new(Action::Use) };
    };
    let names_feature = feature_here(world, &item).is_some() && !is_held(world, &item);
    if !names_feature {
        return Command { target, item: Some(item), ..Command::new(Action::Use) };
    }
    Command { target: target.or(Some(item)), ..Command::new(Action::Use) }
}

/// "Put the coin into the locker" sometimes comes back as take.
fn sanitize_take(item: Option<String>, target: Option<String>, world: &GameWorld) -> Command {
    let puts_held_item = item.as_deref().is_some_and(|i| is_held(world, i))
        && target.as_deref().is_some_and(|t| feature_here(world, t).is_some());
    if puts_held_item {
        return Command { target, item, ..Command::new(Action::Use) };
    }
    Command { target, ..Command::new(Action::Take) }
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
        assert!(INTERPRETER_INSTRUCTIONS.contains("「金庫を閉める」") && INTERPRETER_INSTRUCTIONS.contains("close"));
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
    fn move_toward_an_object_that_was_pushed_is_read_as_use() {
        // Seen with the real fm: 「赤いボタンを押す」 → {"action":"move","target":"redbutton"}.
        let llm = MockLlmClient::with_responses([r#"{"action":"move","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "机を押す");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Use).with_target("desk")));
    }

    #[test]
    fn closing_is_read_from_the_llm_or_rescued_from_a_stray_move() {
        let llm = MockLlmClient::with_responses([r#"{"action":"close","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "机を閉める");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Close).with_target("desk")));
        let llm = MockLlmClient::with_responses([r#"{"action":"move","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "机を閉める");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Close).with_target("desk")));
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
    fn a_take_aimed_at_something_not_mentioned_is_read_from_the_input() {
        // Seen with the real fm: 「フロッピーを取る」 → {"action":"take","target":"本棚"}.
        let llm = MockLlmClient::with_responses([r#"{"action":"take","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "写真を取る");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Take).with_target("photo")));
    }

    #[test]
    fn a_target_that_names_nothing_is_read_from_the_input() {
        // Seen with the real fm: 「傘立てを調べる」 → {"action":"inspect","target":"umbrella"}.
        let llm = MockLlmClient::with_responses([r#"{"action":"inspect","target":"table"}"#]);
        let got = interpret(&llm, &test_world(), "机を調べる");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Inspect).with_target("desk")));
    }

    #[test]
    fn an_object_the_llm_dropped_is_read_from_the_input() {
        // Seen with the real fm: 「机を調べる」 → {"action":"look"}.
        let llm = MockLlmClient::with_responses([r#"{"action":"look"}"#]);
        let got = interpret(&llm, &test_world(), "机を調べる");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Inspect).with_target("desk")));
        let llm = MockLlmClient::with_responses([r#"{"action":"take"}"#]);
        let got = interpret(&llm, &test_world(), "写真を取る");
        assert_eq!(got, Interpretation::Fallback(Command::new(Action::Take).with_target("photo")));
    }

    #[test]
    fn a_look_at_something_is_an_inspection() {
        // Seen with the real fm: 「傘立てを調べる」 → {"action":"look","target":"umbrellastand"}.
        let w = lobby();
        assert_eq!(sanitize(cmd(Action::Look).with_target("mailbox"), &w), cmd(Action::Inspect).with_target("mailbox"));
        assert_eq!(sanitize(cmd(Action::Look).with_target("north"), &w), cmd(Action::Look).with_target("north"));
        let llm = MockLlmClient::with_responses([r#"{"action":"look","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "机を調べる");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Inspect).with_target("desk")));
    }

    #[test]
    fn looking_around_stays_a_look() {
        let llm = MockLlmClient::with_responses([r#"{"action":"look"}"#]);
        let got = interpret(&llm, &test_world(), "周りを見る");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Look)));
    }

    #[test]
    fn llm_targets_are_kept_when_the_input_names_nothing_or_they_were_inferred() {
        let llm = MockLlmClient::with_responses([r#"{"action":"take","target":"photo"}"#]);
        let got = interpret(&llm, &test_world(), "それを拾う");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Take).with_target("photo")));
        // The name of a feature instead of its id is fine.
        let llm = MockLlmClient::with_responses([r#"{"action":"inspect","target":"机"}"#]);
        let got = interpret(&llm, &test_world(), "つくえを見る");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Inspect).with_target("机")));
        // Using a held item on a feature the player did not name is a fair guess.
        let llm = MockLlmClient::with_responses([r#"{"action":"use","item":"memo","target":"desk"}"#]);
        let got = interpret(&llm, &test_world(), "メモを使う");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Use).with_item("memo").with_target("desk")));
    }

    #[test]
    fn a_target_that_names_nothing_is_kept_when_the_rules_find_nothing_either() {
        let llm = MockLlmClient::with_responses([r#"{"action":"inspect","target":"ghost"}"#]);
        let got = interpret(&llm, &test_world(), "おばけを調べる");
        assert_eq!(got, Interpretation::Llm(Command::new(Action::Inspect).with_target("ghost")));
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

    /// ロビー with a watchdog blocking the way east and a keypad safe; the
    /// player holds a sausage, a battery and a dead flashlight.
    fn puzzle_lobby() -> GameWorld {
        use crate::game::model::Recipe;
        let mut rooms = corridor(&["ロビー", "事務室"]);
        let mut dog = guard("watchdog", "番犬", Direction::East, "sausage");
        dog.aliases = vec!["犬".into(), "いぬ".into()];
        rooms[0].features.push(dog);
        rooms[0].features.push(code_lock("safe", "金庫", &["key"], "2985", &[]));
        let mut sausage = item("sausage", "魚肉ソーセージ");
        sausage.aliases = vec!["ソーセージ".into()];
        let mut battery = item("battery", "乾電池");
        battery.aliases = vec!["電池".into()];
        let items = vec![sausage, battery, item("deadlight", "電池切れの懐中電灯"), item("flashlight", "懐中電灯"), item("key", "鍵")];
        let mut w = world(rooms, items, 10);
        w.player.inventory = vec!["sausage".into(), "battery".into(), "deadlight".into()];
        w.recipes.push(Recipe::new("battery", "deadlight", "flashlight"));
        w
    }

    #[test]
    #[ignore = "requires macOS 27 fm with the license agreed"]
    fn live_fm_reads_gifts_codes_and_combining() {
        use crate::game::engine::{apply, GameEvent};
        use crate::llm::fm::FmClient;
        type Expect = fn(&GameEvent) -> bool;
        let llm = FmClient::system();
        let cleared: Expect = |e| matches!(e, GameEvent::Cleared { .. });
        let opened: Expect = |e| matches!(e, GameEvent::Opened { feature, .. } if feature == "safe");
        let combined: Expect = |e| matches!(e, GameEvent::Combined { .. });
        let cases: [(&str, Expect); 7] = [
            ("魚肉ソーセージを番犬に渡す", cleared),
            ("犬にソーセージをやる", cleared),
            ("GIVE SAUSAGE TO DOG", cleared),
            ("金庫に2985と入力する", opened),
            ("ENTER 2985", opened),
            ("乾電池を懐中電灯に入れる", combined),
            ("電池切れの懐中電灯と乾電池を組み合わせる", combined),
        ];
        let mut failures = Vec::new();
        for (input, expected) in cases {
            let mut w = puzzle_lobby();
            let interpretation = interpret(&llm, &w, input);
            assert!(!matches!(interpretation, Interpretation::Unavailable { .. }), "{input}: {interpretation:?}");
            let events = apply(&mut w, interpretation.command()).events;
            println!("{input} => {interpretation:?} -> {events:?}");
            if !events.iter().any(expected) {
                failures.push(input);
            }
        }
        assert!(failures.is_empty(), "misread: {failures:?}");
    }

    /// 古書店 seen in the app: a bookshelf, an umbrella stand holding a coin,
    /// a desk holding a sausage and a floppy disk on the floor.
    fn bookshop() -> GameWorld {
        use crate::game::model::FeatureKind;
        let mut rooms = corridor(&["古書店", "裏門"]);
        let mut shelf = feature("bookshelf", "本棚", FeatureKind::Scenery);
        shelf.aliases = vec!["ほんだな".into()];
        rooms[0].features.push(shelf);
        let mut stand = container("umbrellastand", "傘立て", &["coin"], None);
        stand.aliases = vec!["かさたて".into()];
        rooms[0].features.push(stand);
        rooms[0].features.push(container("desk", "机", &["sausage"], None));
        rooms[0].items.push("floppy".into());
        let mut floppy = item("floppy", "フロッピーディスク");
        floppy.aliases = vec!["ふろっぴー".into(), "フロッピー".into()];
        world(rooms, vec![floppy, item("coin", "百円玉"), item("sausage", "魚肉ソーセージ")], 10)
    }

    #[test]
    #[ignore = "requires macOS 27 fm with the license agreed"]
    fn live_fm_takes_and_inspects_what_was_named() {
        use crate::game::engine::{apply, GameEvent};
        use crate::llm::fm::FmClient;
        type Expect = fn(&GameEvent) -> bool;
        let llm = FmClient::system();
        let taken: Expect = |e| matches!(e, GameEvent::Taken { item } if item == "floppy");
        let opened: Expect = |e| matches!(e, GameEvent::Opened { feature, .. } if feature == "umbrellastand");
        let desk: Expect = |e| matches!(e, GameEvent::Opened { feature, .. } if feature == "desk");
        let cases: [(&str, Expect); 6] = [
            ("フロッピーを取る", taken),
            ("フロッピーディスクを拾う", taken),
            ("傘立てを調べる", opened),
            ("傘立てを開ける", opened),
            ("机を調べる", desk),
            ("机を開ける", desk),
        ];
        let mut failures = Vec::new();
        for _ in 0..3 {
            for (input, expected) in cases {
                let mut w = bookshop();
                let interpretation = interpret(&llm, &w, input);
                let events = apply(&mut w, interpretation.command()).events;
                println!("{input} => {interpretation:?} -> {events:?}");
                if !events.iter().any(expected) {
                    failures.push(input);
                }
            }
        }
        assert!(failures.is_empty(), "misread: {failures:?}");
    }

    #[test]
    fn instructions_cover_codes_gifts_and_combining() {
        assert!(INTERPRETER_INSTRUCTIONS.contains("enter"));
        assert!(INTERPRETER_INSTRUCTIONS.contains("code"));
        assert!(INTERPRETER_INSTRUCTIONS.contains("渡す"));
        assert!(INTERPRETER_INSTRUCTIONS.contains("組み合わせ"));
    }

    #[test]
    fn llm_code_entries_keep_their_code() {
        let w = test_world();
        let llm = MockLlmClient::with_responses([r#"{"action":"enter","target":"desk","code":"2985"}"#]);
        assert_eq!(
            interpret(&llm, &w, "机に2985と入力"),
            Interpretation::Llm(Command::new(Action::Enter).with_code("2985").with_target("desk"))
        );
    }

    #[test]
    fn a_code_entry_without_a_code_is_read_from_the_input() {
        let w = test_world();
        let llm = MockLlmClient::with_responses([r#"{"action":"enter","target":"desk"}"#]);
        assert_eq!(
            interpret(&llm, &w, "机に2985と入力"),
            Interpretation::Fallback(Command::new(Action::Enter).with_code("2985").with_target("desk"))
        );
    }

}
