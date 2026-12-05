//! Normalised player commands, the JSON schema the LLM fills in, and a
//! rule-based fallback parser used when `fm` is unavailable.

use super::model::{normalize, Direction, GameWorld};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Move,
    Look,
    Inspect,
    Take,
    Use,
    Inventory,
    Help,
    Unknown,
}

impl Action {
    pub const ALL: [Action; 8] = [
        Action::Move,
        Action::Look,
        Action::Inspect,
        Action::Take,
        Action::Use,
        Action::Inventory,
        Action::Help,
        Action::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Action::Move => "move",
            Action::Look => "look",
            Action::Inspect => "inspect",
            Action::Take => "take",
            Action::Use => "use",
            Action::Inventory => "inventory",
            Action::Help => "help",
            Action::Unknown => "unknown",
        }
    }
}

/// `{"action": "use", "item": "key", "target": "door"}`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub action: Action,
    #[serde(default, deserialize_with = "empty_as_none")]
    pub target: Option<String>,
    #[serde(default, deserialize_with = "empty_as_none")]
    pub item: Option<String>,
}

impl Command {
    pub fn new(action: Action) -> Self {
        Self { action, target: None, item: None }
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_item(mut self, item: impl Into<String>) -> Self {
        self.item = Some(item.into());
        self
    }
}

fn empty_as_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value: Option<String> = Option::deserialize(d)?;
    Ok(value.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("no JSON object found in response")]
    NoJson,
    #[error("invalid command JSON: {0}")]
    Invalid(String),
}

/// JSON schema passed to `fm respond --schema`.
pub fn intent_schema() -> Value {
    json!({
        "title": "PlayerCommand",
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": Action::ALL.map(Action::as_str),
                "description": "move=移動, look=周囲を見る, inspect=調べる/開ける, take=取る, use=使う/押す, inventory=持ち物, help=ヘルプ, unknown=解釈不能"
            },
            "target": {
                "type": "string",
                "description": "対象のID。移動なら north/east/south/west。use の場合は使う相手(扉など)"
            },
            "item": {
                "type": "string",
                "description": "use で使う所持品のID。不要なら空文字"
            }
        },
        "required": ["action"],
        "additionalProperties": false
    })
}

/// Parses the LLM's structured output. Tolerates code fences and prose
/// around the JSON object.
pub fn parse_intent_json(text: &str) -> Result<Command, ParseError> {
    let start = text.find('{').ok_or(ParseError::NoJson)?;
    let end = text.rfind('}').filter(|&e| e > start).ok_or(ParseError::NoJson)?;
    serde_json::from_str(&text[start..=end]).map_err(|e| ParseError::Invalid(e.to_string()))
}

/// Keyword-based parser for Japanese / English input, used as a fallback.
pub fn parse_rule_based(input: &str, world: &GameWorld) -> Command {
    let text = normalize(input);
    if text.is_empty() {
        return Command::new(Action::Unknown);
    }
    if let Some(command) = parse_meta(&text) {
        return command;
    }
    if let Some(direction) = parse_direction(&text) {
        return Command::new(Action::Move).with_target(direction.key());
    }
    let entities = find_entities(&text, input, world);
    build_command(detect_verb(&text), &entities, contains_any(&text, LOOK_WORDS))
}

const INVENTORY_WORDS: &[&str] = &["もちもの", "持ち物", "所持品", "しょじひん", "inventory"];
const INVENTORY_EXACT: &[&str] = &["i", "inv"];
const HELP_WORDS: &[&str] = &["help", "へるぷ", "使い方", "つかいかた"];
const HELP_EXACT: &[&str] = &["?", "？", "h"];
const LOOK_EXACT: &[&str] = &["look", "l", "見回す", "みまわす"];
const LOOK_WORDS: &[&str] = &["まわり", "周り", "周囲", "あたり", "辺り", "見回", "みまわ"];
const MOVE_PREFIXES: &[&str] = &["goto", "go", "move", "walk"];
const MOVE_SUFFIXES: &[&str] = &[
    "いく", "行く", "ゆく", "進む", "すすむ", "移動する", "移動", "いどうする", "いどう",
    "向かう", "むかう", "歩く", "あるく", "の方", "のほう", "方向", "ほうこう", "へ", "に",
];
const USE_WORDS: &[&str] = &[
    "つかう", "使う", "使っ", "つかっ", "使用", "use", "おす", "押す", "押し", "さわる", "触る",
    "ふれる", "触れ", "いれる", "入れる", "まわす", "回す", "さす", "差す", "挿す", "touch", "push",
    "press",
];
const TAKE_WORDS: &[&str] = &[
    "とる", "取る", "拾う", "ひろう", "てにいれる", "手に入れる", "もらう", "take", "get", "pick",
];
const INSPECT_WORDS: &[&str] = &[
    "しらべ", "調べ", "みる", "見る", "のぞ", "覗", "あける", "開ける", "ひらく", "開く",
    "inspect", "examine", "check", "open",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verb {
    Use,
    Take,
    Inspect,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntityKind {
    Item,
    Feature,
}

#[derive(Debug, Clone)]
struct EntityMatch {
    id: String,
    kind: EntityKind,
    start: usize,
    end: usize,
}

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(&normalize(w)))
}

fn parse_meta(text: &str) -> Option<Command> {
    if INVENTORY_EXACT.contains(&text) || contains_any(text, INVENTORY_WORDS) {
        return Some(Command::new(Action::Inventory));
    }
    if HELP_EXACT.contains(&text) || contains_any(text, HELP_WORDS) {
        return Some(Command::new(Action::Help));
    }
    if LOOK_EXACT.iter().any(|w| normalize(w) == text) {
        return Some(Command::new(Action::Look));
    }
    None
}

fn parse_direction(text: &str) -> Option<Direction> {
    let mut rest = MOVE_PREFIXES
        .iter()
        .find_map(|p| text.strip_prefix(p))
        .unwrap_or(text);
    loop {
        if let Some(direction) = Direction::parse(rest) {
            return Some(direction);
        }
        let suffix = MOVE_SUFFIXES.iter().map(|s| normalize(s)).find(|s| rest.ends_with(s.as_str()))?;
        rest = &rest[..rest.len() - suffix.len()];
    }
}

fn detect_verb(text: &str) -> Verb {
    if contains_any(text, USE_WORDS) {
        return Verb::Use;
    }
    if contains_any(text, TAKE_WORDS) {
        return Verb::Take;
    }
    if contains_any(text, INSPECT_WORDS) {
        return Verb::Inspect;
    }
    Verb::None
}

/// Finds every item/feature name mentioned in `text`, preferring longer
/// names when matches overlap, ordered by position.
fn find_entities(text: &str, input: &str, world: &GameWorld) -> Vec<EntityMatch> {
    let mut matches = Vec::new();
    for (id, kind, names) in vocabulary(world) {
        for name in names.iter().map(|n| normalize(n)).filter(|n| !n.is_empty()) {
            for (start, _) in text.match_indices(name.as_str()) {
                matches.push(EntityMatch { id: id.clone(), kind, start, end: start + name.len() });
            }
        }
    }
    matches.extend(english_matches(text, input, world));
    matches.sort_by_key(|m| std::cmp::Reverse(m.end - m.start));
    let mut chosen: Vec<EntityMatch> = Vec::new();
    for m in matches {
        let overlaps = chosen.iter().any(|c| m.start < c.end && c.start < m.end);
        let duplicate = chosen.iter().any(|c| c.id == m.id);
        if !overlaps && !duplicate {
            chosen.push(m);
        }
    }
    chosen.sort_by_key(|m| m.start);
    chosen
}

/// Words that carry no object in English commands ("USE KEY ON THE DOOR").
const ENGLISH_STOP_WORDS: &[&str] = &[
    "the", "use", "take", "get", "pick", "open", "look", "examine", "check", "push", "press",
    "touch", "with", "into", "onto", "from", "inspect", "move", "walk", "north", "east", "south", "west",
];

/// Shortest English word that may stand for part of an id ("key" → "brasskey").
const MIN_ENGLISH_WORD: usize = 3;

/// English words in the input that are part of an id, located in `text`.
fn english_matches(text: &str, input: &str, world: &GameWorld) -> Vec<EntityMatch> {
    let words = input
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| w.len() >= MIN_ENGLISH_WORD && !ENGLISH_STOP_WORDS.contains(&w.as_str()));
    let vocabulary = vocabulary(world);
    let mut matches = Vec::new();
    for word in words {
        let Some(start) = text.find(word.as_str()) else { continue };
        for (id, kind, _) in vocabulary.iter().filter(|(id, _, _)| id.contains(word.as_str())) {
            matches.push(EntityMatch { id: id.clone(), kind: *kind, start, end: start + word.len() });
        }
    }
    matches
}

fn vocabulary(world: &GameWorld) -> Vec<(String, EntityKind, Vec<String>)> {
    let items = world.items.values().map(|i| {
        let names = [i.id.clone(), i.name.clone()].into_iter().chain(i.aliases.clone()).collect();
        (i.id.clone(), EntityKind::Item, names)
    });
    let features = world.rooms.iter().flat_map(|r| &r.features).map(|f| {
        let names = [f.id.clone(), f.name.clone()].into_iter().chain(f.aliases.clone()).collect();
        (f.id.clone(), EntityKind::Feature, names)
    });
    items.chain(features).collect()
}

fn first_of(entities: &[EntityMatch], kind: EntityKind) -> Option<String> {
    entities.iter().find(|e| e.kind == kind).map(|e| e.id.clone())
}

fn build_command(verb: Verb, entities: &[EntityMatch], mentions_surroundings: bool) -> Command {
    let first = entities.first().map(|e| e.id.clone());
    match verb {
        Verb::Use => Command {
            action: Action::Use,
            item: first_of(entities, EntityKind::Item),
            target: first_of(entities, EntityKind::Feature),
        },
        Verb::Take => Command { action: Action::Take, target: first, item: None },
        Verb::Inspect | Verb::None if first.is_some() => {
            Command { action: Action::Inspect, target: first, item: None }
        }
        Verb::Inspect => Command::new(Action::Look),
        Verb::None if mentions_surroundings => Command::new(Action::Look),
        Verb::None => Command::new(Action::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::model::FeatureKind;
    use crate::game::solver::fixtures::*;

    fn sample_world() -> GameWorld {
        let mut rooms = corridor(&["A", "B"]);
        let mut desk = container("desk", "机", &["key"], None);
        desk.aliases = vec!["つくえ".into()];
        rooms[0].features.push(desk);
        let mut door = exit("key");
        door.aliases = vec!["とびら".into(), "ドア".into()];
        rooms[1].features.push(door);
        let mut trap = feature("redbutton", "赤いボタン", FeatureKind::Trap { cause: "x".into() });
        trap.aliases = vec!["ボタン".into()];
        rooms[1].features.push(trap);
        let mut key = item("brasskey", "真鍮の鍵");
        key.aliases = vec!["かぎ".into(), "鍵".into()];
        world(rooms, vec![key, item("memo", "番号のメモ")], 20)
    }

    #[test]
    fn english_commands_in_the_style_of_80s_adventures() {
        let w = sample_world();
        let p = |s: &str| parse_rule_based(s, &w);
        assert_eq!(p("LOOK"), Command::new(Action::Look));
        assert_eq!(p("GO EAST"), Command::new(Action::Move).with_target("east"));
        assert_eq!(p("E"), Command::new(Action::Move).with_target("east"));
        assert_eq!(p("INVENTORY"), Command::new(Action::Inventory));
        assert_eq!(p("OPEN DESK"), Command::new(Action::Inspect).with_target("desk"));
        assert_eq!(p("LOOK AT DESK"), Command::new(Action::Inspect).with_target("desk"));
        // "key" is part of the id "brasskey"; "button" of "redbutton".
        assert_eq!(p("TAKE KEY"), Command::new(Action::Take).with_target("brasskey"));
        assert_eq!(p("PICK UP THE KEY"), Command::new(Action::Take).with_target("brasskey"));
        assert_eq!(
            p("USE KEY ON DOOR"),
            Command::new(Action::Use).with_item("brasskey").with_target("door")
        );
        assert_eq!(p("PRESS BUTTON"), Command::new(Action::Use).with_target("redbutton"));
    }

    #[test]
    fn short_english_words_do_not_match_ids() {
        let w = sample_world();
        // "ke" is too short to stand for brasskey.
        assert_eq!(parse_rule_based("TAKE KE", &w), Command::new(Action::Take));
    }

    #[test]
    fn schema_lists_all_actions() {
        let schema = intent_schema();
        assert_eq!(schema["type"], "object");
        let actions: Vec<&str> = schema["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(actions, Action::ALL.map(Action::as_str).to_vec());
        assert_eq!(schema["required"], json!(["action"]));
        assert!(schema["properties"]["target"].is_object());
        assert!(schema["properties"]["item"].is_object());
    }

    #[test]
    fn parses_plain_json() {
        let cmd = parse_intent_json(r#"{"action":"inspect","target":"desk"}"#).unwrap();
        assert_eq!(cmd, Command::new(Action::Inspect).with_target("desk"));
    }

    #[test]
    fn parses_json_inside_code_fence_and_prose() {
        let text = "了解です。\n```json\n{\"action\": \"use\", \"item\": \"key\", \"target\": \"door\"}\n```";
        let cmd = parse_intent_json(text).unwrap();
        assert_eq!(cmd, Command::new(Action::Use).with_item("key").with_target("door"));
    }

    #[test]
    fn empty_strings_become_none() {
        let cmd = parse_intent_json(r#"{"action":"look","target":"","item":"  "}"#).unwrap();
        assert_eq!(cmd, Command::new(Action::Look));
    }

    #[test]
    fn null_fields_are_none() {
        let cmd = parse_intent_json(r#"{"action":"take","target":"memo","item":null}"#).unwrap();
        assert_eq!(cmd, Command::new(Action::Take).with_target("memo"));
    }

    #[test]
    fn missing_json_is_error() {
        assert_eq!(parse_intent_json("わかりません"), Err(ParseError::NoJson));
    }

    #[test]
    fn unknown_action_is_error() {
        assert!(matches!(parse_intent_json(r#"{"action":"dance"}"#), Err(ParseError::Invalid(_))));
    }

    #[test]
    fn rule_based_movement() {
        let w = sample_world();
        let east = Command::new(Action::Move).with_target("east");
        assert_eq!(parse_rule_based("東", &w), east);
        assert_eq!(parse_rule_based("ひがしへいく", &w), east);
        assert_eq!(parse_rule_based("東に行く", &w), east);
        assert_eq!(parse_rule_based("go east", &w), east);
        assert_eq!(parse_rule_based("e", &w), east);
        assert_eq!(parse_rule_based("にしへすすむ", &w), Command::new(Action::Move).with_target("west"));
    }

    #[test]
    fn rule_based_inspect_and_look() {
        let w = sample_world();
        assert_eq!(parse_rule_based("つくえを しらべる", &w), Command::new(Action::Inspect).with_target("desk"));
        assert_eq!(parse_rule_based("机を調べる", &w), Command::new(Action::Inspect).with_target("desk"));
        assert_eq!(parse_rule_based("机", &w), Command::new(Action::Inspect).with_target("desk"));
        assert_eq!(parse_rule_based("まわりをみる", &w), Command::new(Action::Look));
        assert_eq!(parse_rule_based("look", &w), Command::new(Action::Look));
    }

    #[test]
    fn rule_based_take() {
        let w = sample_world();
        let take_key = Command::new(Action::Take).with_target("brasskey");
        assert_eq!(parse_rule_based("かぎを とる", &w), take_key);
        assert_eq!(parse_rule_based("鍵を拾う", &w), take_key);
        assert_eq!(parse_rule_based("カギをひろう", &w), take_key);
    }

    #[test]
    fn rule_based_use_with_target() {
        let w = sample_world();
        assert_eq!(
            parse_rule_based("かぎを とびらに つかう", &w),
            Command::new(Action::Use).with_item("brasskey").with_target("door")
        );
        assert_eq!(parse_rule_based("鍵を使う", &w), Command::new(Action::Use).with_item("brasskey"));
        assert_eq!(parse_rule_based("ボタンを押す", &w), Command::new(Action::Use).with_target("redbutton"));
    }

    #[test]
    fn rule_based_prefers_longest_name() {
        let w = sample_world();
        // "赤いボタン" must win over its alias "ボタン"; both point to the same feature anyway.
        assert_eq!(parse_rule_based("赤いボタンを調べる", &w), Command::new(Action::Inspect).with_target("redbutton"));
    }

    #[test]
    fn rule_based_meta_commands() {
        let w = sample_world();
        assert_eq!(parse_rule_based("持ち物", &w), Command::new(Action::Inventory));
        assert_eq!(parse_rule_based("i", &w), Command::new(Action::Inventory));
        assert_eq!(parse_rule_based("ヘルプ", &w), Command::new(Action::Help));
        assert_eq!(parse_rule_based("?", &w), Command::new(Action::Help));
    }

    #[test]
    fn rule_based_unknown() {
        let w = sample_world();
        assert_eq!(parse_rule_based("おどる", &w), Command::new(Action::Unknown));
        assert_eq!(parse_rule_based("   ", &w), Command::new(Action::Unknown));
    }
}
