//! Game session: ties the engine, the LLM interpreter and the narrator together.

pub mod interpreter;
pub mod map;
pub mod narrator;
pub mod text;

use crate::game::engine;
use crate::game::generator::generate;
use crate::game::model::{GameStatus, GameWorld, RoomId};
use crate::game::solver::shortest_plan;
use crate::llm::LlmClient;
use interpreter::{interpret, interpret_offline, Interpretation};
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MessageKind {
    /// Game master narration.
    Gm,
    /// Short mechanical notices (item get, turns left, ...).
    System,
    /// The model answer shown after a failed run.
    Solution,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatMessage {
    pub kind: MessageKind,
    pub text: String,
}

impl ChatMessage {
    pub fn gm(text: impl Into<String>) -> Self {
        Self { kind: MessageKind::Gm, text: text.into() }
    }

    pub fn system(text: impl Into<String>) -> Self {
        Self { kind: MessageKind::System, text: text.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Snapshot of the state the GUI shows in its side panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub seed: u64,
    pub tone: String,
    pub location: String,
    pub exits: Vec<String>,
    pub turns_left: u32,
    pub turns_taken: u32,
    pub max_turns: u32,
    pub inventory: Vec<ItemView>,
    pub status: GameStatus,
    pub llm_enabled: bool,
    /// The 3×3 nearby map, row by row from the north-west.
    pub map: Vec<map::MapCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TurnResponse {
    pub messages: Vec<ChatMessage>,
    pub state: GameView,
    /// The interpreted command in English ("GO NORTH"), for player turns.
    pub echo: Option<String>,
}

pub struct GameSession {
    world: GameWorld,
    /// The world as generated, used to compute the model answer.
    initial_world: GameWorld,
    llm: Arc<dyn LlmClient>,
    llm_enabled: bool,
    /// Rooms the player has stood in, for the nearby map.
    visited: BTreeSet<RoomId>,
}

impl GameSession {
    pub fn new(seed: u64, llm: Arc<dyn LlmClient>) -> Self {
        Self::from_world(generate(seed), llm)
    }

    pub fn from_world(world: GameWorld, llm: Arc<dyn LlmClient>) -> Self {
        let visited = BTreeSet::from([world.player.location]);
        Self { initial_world: world.clone(), world, llm, llm_enabled: true, visited }
    }

    pub fn world(&self) -> &GameWorld {
        &self.world
    }

    /// Opening messages for the run.
    pub fn start(&mut self) -> TurnResponse {
        let intro = narrator::narrate_intro(self.active_llm(), &self.world);
        let goal = format!(
            "新しいループが始まった（トーン: {}）。{} ターン以内に出口を見つけて脱出せよ。「ヘルプ」で操作説明。",
            self.world.tone.label(),
            self.world.max_turns
        );
        let mut messages = vec![ChatMessage::gm(intro), ChatMessage::system(goal)];
        messages.extend(text::stealth_notice(&self.world).map(ChatMessage::system));
        self.respond(messages)
    }

    /// Handles one line of player input.
    pub fn submit(&mut self, input: &str) -> TurnResponse {
        let input = input.trim();
        if input.is_empty() {
            return self.respond(vec![ChatMessage::system("コマンドを入力してください。")]);
        }
        let mut messages = Vec::new();
        let command = self.interpret(input, &mut messages);
        let was_over = self.world.status.is_over();
        let echo = text::command_echo(&self.world, &command);
        let result = engine::apply(&mut self.world, &command);
        self.visited.insert(self.world.player.location);
        let narration = narrator::narrate_turn(self.active_llm(), &self.world, input, &result.events);
        messages.push(ChatMessage::gm(narration));
        messages.extend(
            text::system_notices(&self.world, &result.events, result.consumed_turn)
                .into_iter()
                .map(ChatMessage::system),
        );
        if !was_over && self.world.status.is_over() {
            messages.push(ChatMessage::gm(narrator::narrate_ending(self.active_llm(), &self.world)));
            messages.extend(self.model_answer());
        }
        TurnResponse { echo: Some(echo), ..self.respond(messages) }
    }

    pub fn view(&self) -> GameView {
        let world = &self.world;
        let room = world.current_room();
        GameView {
            seed: world.seed,
            tone: world.tone.label().to_string(),
            location: room.name.clone(),
            exits: room.exits.keys().map(|d| d.label().to_string()).collect(),
            turns_left: world.player.turns_left,
            turns_taken: world.player.turns_taken,
            max_turns: world.max_turns,
            inventory: world
                .player
                .inventory
                .iter()
                .filter_map(|id| world.item(id))
                .map(|i| ItemView { id: i.id.clone(), name: i.name.clone(), description: i.description.clone() })
                .collect(),
            status: world.status.clone(),
            llm_enabled: self.llm_enabled,
            map: map::nearby_map(world, &self.visited),
        }
    }

    /// The optimal route from the start, shown when the player failed.
    fn model_answer(&self) -> Option<ChatMessage> {
        if self.world.status == GameStatus::Escaped {
            return None;
        }
        let plan = shortest_plan(&self.initial_world)?;
        Some(ChatMessage {
            kind: MessageKind::Solution,
            text: text::model_answer(&self.initial_world, &plan),
        })
    }

    fn active_llm(&self) -> Option<&dyn LlmClient> {
        self.llm_enabled.then_some(self.llm.as_ref())
    }

    fn interpret(&mut self, input: &str, messages: &mut Vec<ChatMessage>) -> crate::game::command::Command {
        let Some(llm) = self.active_llm() else {
            return interpret_offline(&self.world, input);
        };
        match interpret(llm, &self.world, input) {
            Interpretation::Llm(command) | Interpretation::Fallback(command) => command,
            Interpretation::Unavailable { command, reason } => {
                self.llm_enabled = false;
                messages.push(ChatMessage::system(format!(
                    "fm が利用できないため、簡易モード（キーワード解析・定型文）で続行します。（{reason}）"
                )));
                command
            }
        }
    }

    fn respond(&self, messages: Vec<ChatMessage>) -> TurnResponse {
        TurnResponse { messages, state: self.view(), echo: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::model::Tone;
    use crate::game::solver::fixtures::*;
    use crate::llm::mock::MockLlmClient;
    use crate::llm::LlmError;

    fn test_world() -> GameWorld {
        let mut rooms = corridor(&["喫茶店", "屋上"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[1].features.push(exit("key"));
        let mut w = world(rooms, vec![item("key", "鍵")], 10);
        w.tone = Tone::Hardboiled;
        w
    }

    fn session(mock: &Arc<MockLlmClient>) -> GameSession {
        GameSession::from_world(test_world(), mock.clone())
    }

    fn texts(r: &TurnResponse, kind: MessageKind) -> Vec<String> {
        r.messages.iter().filter(|m| m.kind == kind).map(|m| m.text.clone()).collect()
    }

    #[test]
    fn new_generates_world_from_seed() {
        let mock = Arc::new(MockLlmClient::new());
        let s = GameSession::new(42, mock);
        assert_eq!(s.world(), &generate(42));
    }

    #[test]
    fn view_reflects_world() {
        let mock = Arc::new(MockLlmClient::new());
        let mut s = session(&mock);
        s.world.player.inventory.push("key".into());
        let v = s.view();
        assert_eq!(v.location, "喫茶店");
        assert_eq!(v.exits, vec!["東".to_string()]);
        assert_eq!((v.turns_left, v.turns_taken, v.max_turns), (10, 0, 10));
        assert_eq!(v.inventory, vec![ItemView { id: "key".into(), name: "鍵".into(), description: "鍵だ。".into() }]);
        assert_eq!(v.status, GameStatus::Playing);
        assert_eq!(v.tone, "ハードボイルド");
        assert!(v.llm_enabled);
    }

    #[test]
    fn start_narrates_intro_and_goal() {
        let mock = Arc::new(MockLlmClient::with_responses(["また、あの夜だ。"]));
        let r = session(&mock).start();
        assert_eq!(texts(&r, MessageKind::Gm), vec!["また、あの夜だ。".to_string()]);
        let system = texts(&r, MessageKind::System).join("\n");
        assert!(system.contains("10 ターン"));
        assert!(system.contains("ハードボイルド"));
    }

    #[test]
    fn stealth_seeds_announce_the_rule_at_the_start() {
        use crate::game::model::Stealth;
        let plain = offline(test_world()).start();
        assert!(!texts(&plain, MessageKind::System).join("\n").contains("閉め"));
        let mut w = test_world();
        w.stealth = Some(Stealth { watcher: "敵性忍者".into(), cause: "敵性忍者に簀巻きにされた。".into() });
        let r = offline(w).start();
        let system = texts(&r, MessageKind::System);
        assert_eq!(system.len(), 2, "{system:?}");
        assert!(system[1].contains("敵性忍者") && system[1].contains("閉めずに部屋を出る"), "{system:?}");
    }

    #[test]
    fn stealth_leaving_something_open_ends_the_run_with_the_model_answer() {
        use crate::game::model::Stealth;
        let mut w = test_world();
        w.stealth = Some(Stealth { watcher: "敵性忍者".into(), cause: "敵性忍者に簀巻きにされた。".into() });
        let mut s = offline(w);
        s.submit("机を調べる");
        let r = s.submit("東へ行く");
        assert!(matches!(r.state.status, GameStatus::Dead { .. }));
        assert!(texts(&r, MessageKind::Gm)[0].contains("敵性忍者"));
        let answer = texts(&r, MessageKind::Solution).join("");
        assert!(answer.contains("机を閉める"), "{answer}");
    }

    #[test]
    fn submit_runs_llm_command_and_narration() {
        let mock = Arc::new(MockLlmClient::with_responses([
            r#"{"action":"move","target":"east"}"#,
            "冷たい風が頬を打つ。屋上だ。錆びた扉がある。",
        ]));
        let mut s = session(&mock);
        let r = s.submit("東へ");
        assert_eq!(texts(&r, MessageKind::Gm), vec!["冷たい風が頬を打つ。屋上だ。錆びた扉がある。".to_string()]);
        assert_eq!(texts(&r, MessageKind::System), vec!["残り 9 ターン".to_string()]);
        assert_eq!(r.state.location, "屋上");
        assert_eq!(mock.requests().len(), 2);
    }

    #[test]
    fn unavailable_llm_switches_to_offline_mode_once() {
        let mock = Arc::new(MockLlmClient::new());
        mock.push_error(LlmError::Unavailable("no fm".into()));
        let mut s = session(&mock);
        let r = s.submit("東へ行く");
        assert_eq!(r.state.location, "屋上");
        assert!(!r.state.llm_enabled);
        let system = texts(&r, MessageKind::System);
        assert!(system[0].contains("簡易モード") && system[0].contains("no fm"), "{system:?}");
        // Narration falls back to facts without asking the LLM again.
        assert!(texts(&r, MessageKind::Gm)[0].contains("屋上"));
        assert_eq!(mock.requests().len(), 1);
        let r = s.submit("西へ行く");
        assert_eq!(r.state.location, "喫茶店");
        assert_eq!(mock.requests().len(), 1);
        assert!(!texts(&r, MessageKind::System).iter().any(|t| t.contains("簡易モード")));
    }

    #[test]
    fn empty_input_is_ignored() {
        let mock = Arc::new(MockLlmClient::new());
        let mut s = session(&mock);
        let r = s.submit("   ");
        assert_eq!(r.messages, vec![ChatMessage::system("コマンドを入力してください。")]);
        assert!(mock.requests().is_empty());
    }

    fn offline(world: GameWorld) -> GameSession {
        let mock = MockLlmClient::new();
        mock.push_error(LlmError::Unavailable("off".into()));
        GameSession::from_world(world, Arc::new(mock))
    }

    #[test]
    fn submit_echoes_the_interpreted_command_in_english() {
        let mut s = offline(test_world());
        assert_eq!(s.start().echo, None);
        assert_eq!(s.submit("東へ").echo.as_deref(), Some("GO EAST"));
        assert_eq!(s.submit("   ").echo, None);
        let json = serde_json::to_value(s.submit("LOOK")).unwrap();
        assert_eq!(json["echo"], "LOOK");
    }

    #[test]
    fn view_shows_nearby_map_and_remembers_visited_rooms() {
        use map::CellKind;
        let mut s = offline(test_world());
        let map = s.view().map;
        assert_eq!(map[4].kind, CellKind::Current);
        assert_eq!(map[4].name.as_deref(), Some("喫茶店"));
        assert_eq!(map[5].kind, CellKind::Unknown);

        s.submit("東へ");
        let map = s.view().map;
        assert_eq!(map[4].name.as_deref(), Some("屋上"));
        assert_eq!(map[3].kind, CellKind::Visited);
        assert_eq!(map[3].name.as_deref(), Some("喫茶店"));
    }

    #[test]
    fn running_out_of_turns_shows_model_answer_from_the_start() {
        let mut w = test_world();
        w.player.turns_left = 2;
        let mut s = offline(w);
        s.submit("机を調べる");
        let r = s.submit("東へ行く");
        assert_eq!(r.state.status, GameStatus::OutOfTurns);
        let answers = texts(&r, MessageKind::Solution);
        assert_eq!(
            answers,
            vec!["最短 4 ターン\n1. 机を調べる\n2. 鍵を取る\n3. 東へ行く（→ 屋上）\n4. 鍵を扉に使う".to_string()]
        );
        assert_eq!(r.messages.last().unwrap().kind, MessageKind::Solution);
    }

    #[test]
    fn dying_shows_model_answer() {
        use crate::game::model::FeatureKind;
        let mut w = test_world();
        w.rooms[0].features.push(feature("redbutton", "赤いボタン", FeatureKind::Trap { cause: "床が抜けた。".into() }));
        let mut s = offline(w);
        let r = s.submit("赤いボタンを押す");
        assert!(matches!(r.state.status, GameStatus::Dead { .. }));
        assert_eq!(texts(&r, MessageKind::Solution).len(), 1);
    }

    #[test]
    fn escaping_shows_no_model_answer() {
        let mut s = offline(test_world());
        let mut all = Vec::new();
        for input in ["机を調べる", "鍵を取る", "東へ行く", "鍵を扉に使う"] {
            all.extend(s.submit(input).messages);
        }
        assert_eq!(s.world().status, GameStatus::Escaped);
        assert!(all.iter().all(|m| m.kind != MessageKind::Solution));
    }

    #[test]
    fn model_answer_is_shown_only_once() {
        let mut w = test_world();
        w.player.turns_left = 1;
        let mut s = offline(w);
        s.submit("東へ行く");
        let after = s.submit("西へ行く");
        assert!(texts(&after, MessageKind::Solution).is_empty());
    }

    #[test]
    fn ending_adds_summary_and_notice() {
        let mock = Arc::new(MockLlmClient::new());
        mock.push_error(LlmError::Unavailable("off".into()));
        let mut s = session(&mock);
        for input in ["机を調べる", "鍵を取る", "東へ行く"] {
            s.submit(input);
        }
        let r = s.submit("鍵を扉に使う");
        assert_eq!(r.state.status, GameStatus::Escaped);
        let gm = texts(&r, MessageKind::Gm);
        assert_eq!(gm.len(), 2, "turn narration + ending summary: {gm:?}");
        assert!(texts(&r, MessageKind::System).iter().any(|t| t.contains("脱出成功")));
        let after = s.submit("北へ行く");
        assert!(texts(&after, MessageKind::Gm)[0].contains("新しいゲーム"));
    }
}
