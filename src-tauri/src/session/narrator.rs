//! Generates GM narration with the LLM, grounded in deterministic facts.

use super::text::{fact_lines, feature_name, room_facts};
use crate::game::engine::GameEvent;
use crate::game::model::{Direction, GameStatus, GameWorld};
use crate::llm::{LlmClient, LlmRequest};

/// Builds the GM instructions for the run's tone.
pub fn instructions(world: &GameWorld) -> String {
    format!(
        "あなたは1980年代風テキストアドベンチャー『南青山ループ』のゲームマスターです。\
舞台は同じ夜が繰り返される南青山。都会的で洗練された街並みに、1980年代初期のパソコン用アドベンチャーゲームらしい、\
少しチグハグなB級SFの気配が混ざっている。{style}\
与えられた「事実」だけを元に、日本語で2〜4文の情景描写をしてください。\
事実にない物・出口・アイテム・結果を創作しないこと。ゲームの判定を変えないこと。\
プレイヤーへの選択肢の提示やメタな説明はしないこと。",
        style = world.tone.style_instructions()
    )
}

/// True when the events are purely informational and need no LLM prose.
pub fn is_mechanical(events: &[GameEvent]) -> bool {
    events.iter().all(|e| {
        matches!(
            e,
            GameEvent::ShowInventory
                | GameEvent::ShowHelp
                | GameEvent::NotUnderstood
                | GameEvent::NotFound { .. }
                | GameEvent::NotHeld { .. }
                | GameEvent::NoExit { .. }
                | GameEvent::AlreadyHeld { .. }
                | GameEvent::AlreadyClosed { .. }
                | GameEvent::CannotClose { .. }
                | GameEvent::NothingToClose
                | GameEvent::GameAlreadyOver
        )
    })
}

/// Longest acceptable turn narration, in characters.
pub const TURN_MAX_CHARS: usize = 160;

/// Attempts at an acceptable narration before using the factual text.
const NARRATION_ATTEMPTS: usize = 2;

/// Extra rules for per-turn narration: report the result first, keep every
/// name the player needs, and invent nothing.
pub fn turn_instructions(world: &GameWorld) -> String {
    format!(
        "{base}\
最初の文で、行動によって起きたことを書くこと（着いた場所、手に入れた物、中から出てきた物など）。\
「必ず含める語句」はすべて、そのままの表記で文中に入れること。\
調べていない物・開けていない物の状態を変えないこと（開く・押す・鳴る・動くといった描写をしない）。\
事実にない物・アイテム・扉・出口・人物を書かないこと。方角には触れないこと（進める方角は画面に表示される）。\
問いかけや「？」で終わらせないこと。強調記号（**）などの装飾は使わないこと。\
脱出に成功したときは、ループが続く・何かが迫るといった不穏な描写で締めないこと。\
全体で{TURN_MAX_CHARS}字以内、1〜3文にすること。",
        base = instructions(world)
    )
}

/// What a turn narration must and must not contain.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TurnRules {
    /// Names the player needs to learn this turn, in order of appearance.
    pub required: Vec<String>,
    /// Phrases that would mislead: directions the player cannot go, actions
    /// the player did not take, the loop going on after an escape.
    pub forbidden: Vec<String>,
}

/// Builds the rules for narrating `events` in the (already updated) world.
pub fn turn_rules(world: &GameWorld, events: &[GameEvent]) -> TurnRules {
    let mut required = Vec::new();
    for name in events.iter().flat_map(|e| event_terms(world, e)) {
        if !required.contains(&name) {
            required.push(name);
        }
    }
    let mut forbidden = forbidden_directions(world, events);
    if events.iter().all(|e| matches!(e, GameEvent::Looked | GameEvent::Moved { .. })) {
        forbidden.extend(UNTAKEN_ACTION_PHRASES.iter().map(|p| p.to_string()));
    }
    if events.iter().any(|e| matches!(e, GameEvent::Escaped { .. })) {
        forbidden.extend(LOOP_GOES_ON_PHRASES.iter().map(|p| p.to_string()));
    }
    if is_still_handling(events) {
        forbidden.extend(ITEM_TURNS_UP_PHRASES.iter().map(|p| p.to_string()));
    }
    TurnRules { required, forbidden }
}

/// Things falling out or turning up, which only an opened container may
/// show (an item lying on the floor stays 「落ちている」, so that is allowed).
const ITEM_TURNS_UP_PHRASES: &[&str] =
    &["落ちた", "落ちてき", "転がり出", "転がりで", "出てき", "出てく", "現れ", "こぼれ"];

/// A turn where the player handled something but nothing came out of it.
/// Moving and looking are left to the room description rules, and a death
/// (a trap, a watcher) or an escape may well have something drop or appear.
fn is_still_handling(events: &[GameEvent]) -> bool {
    let reveals = |e: &GameEvent| matches!(e, GameEvent::Opened { revealed, .. } if !revealed.is_empty());
    let exempt = |e: &GameEvent| {
        matches!(e, GameEvent::Looked | GameEvent::Moved { .. } | GameEvent::Died { .. } | GameEvent::Escaped { .. })
    };
    !events.is_empty() && !events.iter().any(|e| reveals(e) || exempt(e))
}

/// Interactions (and objects coming to life by themselves) that must not
/// appear when the player only moved or looked.
const UNTAKEN_ACTION_PHRASES: &[&str] = &[
    "開け", "開い", "開く", "押し", "押す", "押さ", "鳴り", "鳴っ", "鳴る", "動き出", "動い",
    "手に取", "手をかけ", "触れ", "拾",
    "発光", "光った", "光り出", "光りだ", "点灯", "点滅", "作動", "起動", "輝き出", "輝きだ",
];

/// Phrases that undo an escape (the loop restarting, a threat closing in).
const LOOP_GOES_ON_PHRASES: &[&str] =
    &["再び", "また同じ", "繰り返", "近づ", "迫", "終わらない", "まだ終わ", "ループが続", "暗転", "逆回転"];

fn event_terms(world: &GameWorld, event: &GameEvent) -> Vec<String> {
    match event {
        GameEvent::Looked | GameEvent::Moved { .. } => room_terms(world),
        GameEvent::InspectedFeature { feature }
        | GameEvent::AlreadyOpened { feature }
        | GameEvent::Locked { feature }
        | GameEvent::CannotTake { feature }
        | GameEvent::Blocked { feature, .. }
        | GameEvent::WrongCode { feature, .. }
        | GameEvent::Closed { feature }
        | GameEvent::Escaped { feature } => vec![feature_name(world, feature)],
        GameEvent::Spotted { feature, watcher } => vec![feature_name(world, feature), watcher.clone()],
        GameEvent::Cleared { feature, item } => vec![feature_name(world, feature), world.item_name(item)],
        GameEvent::Combined { product, .. } => vec![world.item_name(product)],
        GameEvent::InspectedItem { item } | GameEvent::Taken { item } => vec![world.item_name(item)],
        GameEvent::Ambushed { threat, .. } => vec![threat.clone()],
        GameEvent::Opened { feature, revealed, .. } => {
            let mut terms = vec![feature_name(world, feature)];
            terms.extend(revealed.iter().map(|i| world.item_name(i)));
            terms
        }
        _ => Vec::new(),
    }
}

/// The room's name, then its features and the items on the floor.
fn room_terms(world: &GameWorld) -> Vec<String> {
    let room = world.current_room();
    let mut terms = vec![room.name.clone()];
    terms.extend(room.features.iter().map(|f| f.name.clone()));
    terms.extend(room.items.iter().map(|i| world.item_name(i)));
    terms
}

/// Phrases for every direction that is neither an exit here nor the way the
/// player just moved.
fn forbidden_directions(world: &GameWorld, events: &[GameEvent]) -> Vec<String> {
    let moved = events.iter().filter_map(|e| match e {
        GameEvent::Moved { direction, .. } => Some(*direction),
        _ => None,
    });
    let allowed: Vec<Direction> = world.current_room().exits.keys().copied().chain(moved).collect();
    Direction::ALL
        .iter()
        .filter(|d| !allowed.contains(d))
        .flat_map(|d| ["へ", "に", "の", "側"].map(|p| format!("{}{p}", d.label())))
        .collect()
}

/// True when a narration keeps every required name and stays within bounds.
pub fn is_acceptable_turn(text: &str, rules: &TurnRules) -> bool {
    if text.chars().count() > TURN_MAX_CHARS || text.contains('？') || text.contains('?') {
        return false;
    }
    if !rules.required.iter().all(|t| text.contains(t.as_str())) {
        return false;
    }
    // Names such as 「開いたマンホール」 may contain a forbidden phrase.
    let rest = rules.required.iter().fold(text.to_string(), |acc, t| acc.replace(t.as_str(), "＿"));
    !rules.forbidden.iter().any(|p| rest.contains(p.as_str()))
}

/// Narration for a turn. Falls back to the factual text when the LLM fails
/// or keeps breaking the rules.
pub fn narrate_turn(
    llm: Option<&dyn LlmClient>,
    world: &GameWorld,
    input: &str,
    events: &[GameEvent],
) -> String {
    let facts = fact_lines(world, events).join("\n");
    if is_mechanical(events) {
        return facts;
    }
    let rules = turn_rules(world, events);
    let mut prompt = format!(
        "プレイヤーの入力: {input}\n現在地: {room}\n事実:\n{facts}",
        room = world.current_room().name
    );
    if !rules.required.is_empty() {
        prompt.push_str(&format!("\n必ず含める語句: {}", rules.required.join("、")));
    }
    let request = LlmRequest::new(prompt).with_instructions(turn_instructions(world));
    ask_until(llm, &request, |text| is_acceptable_turn(text, &rules)).unwrap_or(facts)
}

/// Extra rules for the opening narration: the player has done nothing yet.
pub fn intro_instructions(world: &GameWorld) -> String {
    format!(
        "{base}\
これはゲーム開始時の導入文です。主人公はこの場所で、今まさに意識を取り戻した直後である。\
主人公が歩く・進む・踏み出す・たどり着く・調べる・触れる・開ける・取るといった行動をした描写は書かないこと。\
扉や箱が開く、動くなど、事実にない状態の変化も書かないこと。\
方角や進める道には触れないこと。\
問いかけで終わらせず、2〜3文の情景描写で締めること。",
        base = instructions(world)
    )
}

/// Phrases that narrate the player acting (or point at directions), which an
/// intro must not contain.
pub const INTRO_FORBIDDEN_PHRASES: &[&str] = &[
    "歩き出", "歩いて", "歩を進め", "進んだ", "進むと", "進み", "向かった", "向かうと",
    "踏み出", "足を踏み入れ", "手に取", "調べ", "触れ", "開け", "開く", "開いて",
    "どちら", "だろうか", "べきか", "たどり着", "やって来", "動け",
    "北に", "東に", "南に", "西に", "北へ", "東へ", "南へ", "西へ",
];

/// True when an intro stays within the facts of the starting scene.
pub fn is_acceptable_intro(text: &str) -> bool {
    !INTRO_FORBIDDEN_PHRASES.iter().any(|p| text.contains(p))
}

/// Opening narration for a new run.
pub fn narrate_intro(llm: Option<&dyn LlmClient>, world: &GameWorld) -> String {
    let facts = room_facts(world).join("\n");
    let fallback = format!(
        "気がつくと、深夜の南青山に立っていた。この夜はもう何度も繰り返されている——終わらないループだ。\n{facts}"
    );
    let prompt = format!(
        "導入文を書いてください。主人公は同じ夜を繰り返す南青山で、たった今この場所で我に返ったところ。\n事実:\n{facts}"
    );
    let request = LlmRequest::new(prompt).with_instructions(intro_instructions(world));
    ask_until(llm, &request, is_acceptable_intro).unwrap_or(fallback)
}

/// Ironic one-paragraph summary when the game ends.
pub fn narrate_ending(llm: Option<&dyn LlmClient>, world: &GameWorld) -> String {
    let cause = match &world.status {
        GameStatus::Dead { cause } => cause.as_str(),
        _ => "",
    };
    let prompt = format!(
        "ゲーム終了。結果: {result}。経過ターン: {turns}。死因: {cause}。最後にいた場所: {room}。\
この結末を、少し皮肉の効いた2文の要約で締めくくってください。",
        result = status_summary(&world.status),
        turns = world.player.turns_taken,
        room = world.current_room().name,
    );
    let request = LlmRequest::new(prompt).with_instructions(instructions(world));
    ask(llm, &request).unwrap_or_else(|| fallback_ending(&world.status).to_string())
}

fn fallback_ending(status: &GameStatus) -> &'static str {
    match status {
        GameStatus::Escaped => "夜は明けた。だが南青山の路地は、きっと次の迷い人を待っている。",
        GameStatus::Dead { .. } => "好奇心は猫をも殺す。南青山では、探偵だって例外ではない。",
        GameStatus::OutOfTurns => "時間切れ。急がば回れと言うが、回りすぎるとループになる。",
        GameStatus::Playing => "",
    }
}

fn status_summary(status: &GameStatus) -> &'static str {
    match status {
        GameStatus::Playing => "プレイ中",
        GameStatus::Escaped => "脱出成功",
        GameStatus::Dead { .. } => "死亡",
        GameStatus::OutOfTurns => "ターン切れ",
    }
}

fn ask(llm: Option<&dyn LlmClient>, request: &LlmRequest) -> Option<String> {
    let raw = llm?.respond(request).ok()?;
    let text: String = raw.replace('*', "").lines().map(str::trim).collect();
    (!text.is_empty()).then_some(text)
}

/// Asks up to `NARRATION_ATTEMPTS` times for a text that passes `accept`.
/// Stops early when the LLM itself fails.
fn ask_until(llm: Option<&dyn LlmClient>, request: &LlmRequest, accept: impl Fn(&str) -> bool) -> Option<String> {
    for _ in 0..NARRATION_ATTEMPTS {
        let text = ask(llm, request)?;
        if accept(&text) {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::model::{Direction, Tone};
    use crate::game::solver::fixtures::*;
    use crate::llm::mock::MockLlmClient;
    use crate::llm::LlmError;

    fn test_world() -> GameWorld {
        let mut rooms = corridor(&["喫茶店", "屋上"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[1].features.push(exit("key"));
        let mut w = world(rooms, vec![item("key", "鍵")], 10);
        w.tone = Tone::Comedy;
        w
    }

    #[test]
    fn instructions_include_tone_and_grounding_rules() {
        let text = instructions(&test_world());
        assert!(text.contains(Tone::Comedy.style_instructions()));
        assert!(text.contains("創作しない"));
        assert!(text.contains("都会的"), "urbane Minami-Aoyama");
        assert!(text.contains("1980年代初期"), "early-80s PC adventure air");
    }

    #[test]
    fn mechanical_events() {
        assert!(is_mechanical(&[GameEvent::ShowInventory]));
        assert!(is_mechanical(&[GameEvent::NotFound { target: None }]));
        assert!(is_mechanical(&[GameEvent::NoExit { direction: None }]));
        assert!(!is_mechanical(&[GameEvent::Looked]));
        assert!(!is_mechanical(&[GameEvent::Moved { direction: Direction::East, to: 1 }]));
    }

    #[test]
    fn narrate_turn_uses_llm_with_facts() {
        let llm = MockLlmClient::with_responses(["机の引き出しが、きしんだ音を立てて開き、鍵が転がり出た。"]);
        let w = test_world();
        let events = [GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["key".into()] }];
        let text = narrate_turn(Some(&llm), &w, "机を調べる", &events);
        assert_eq!(text, "机の引き出しが、きしんだ音を立てて開き、鍵が転がり出た。");
        let req = &llm.requests()[0];
        assert!(req.prompt.contains("机を調べる"));
        assert!(req.prompt.contains("喫茶店"));
        assert!(req.prompt.contains("必ず含める語句: 机、鍵"));
        assert!(req.schema.is_none());
        assert_eq!(req.instructions.as_deref(), Some(turn_instructions(&w).as_str()));
    }

    #[test]
    fn turn_instructions_state_the_narration_rules() {
        let w = test_world();
        let text = turn_instructions(&w);
        assert!(text.starts_with(&instructions(&w)));
        assert!(text.contains("最初の文で"));
        assert!(text.contains("調べていない物"));
        let turn_part = &text[instructions(&w).len()..];
        assert!(!turn_part.contains("結果"), "the model echoes 「〜した結果、」 back");
        assert!(text.contains("必ず含める語句"));
        assert!(text.contains("方角には触れない"));
        assert!(text.contains("問いかけ"));
        assert!(text.contains("脱出に成功したとき"));
        assert!(text.contains(&format!("{TURN_MAX_CHARS}字以内")));
    }

    #[test]
    fn required_terms_cover_what_the_player_must_learn() {
        let mut w = test_world();
        w.rooms[1].items.push("memo".into());
        w.items.insert("memo".into(), item("memo", "メモ"));
        w.player.location = 1;
        let moved = [GameEvent::Moved { direction: Direction::East, to: 1 }];
        assert_eq!(turn_rules(&w, &moved).required, ["屋上", "扉", "メモ"]);

        w.player.location = 0;
        let opened = [GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["key".into()] }];
        assert_eq!(turn_rules(&w, &opened).required, ["机", "鍵"]);
        assert_eq!(turn_rules(&w, &[GameEvent::Taken { item: "key".into() }]).required, ["鍵"]);
        assert_eq!(turn_rules(&w, &[GameEvent::Locked { feature: "desk".into() }]).required, ["机"]);
        assert_eq!(turn_rules(&w, &[GameEvent::Escaped { feature: "door".into() }]).required, ["扉"]);
        assert!(turn_rules(&w, &[GameEvent::OutOfTurns]).required.is_empty());
        let ambushed = [GameEvent::Ambushed { threat: "敵性忍者".into(), text: "x".into() }];
        assert_eq!(turn_rules(&w, &ambushed).required, ["敵性忍者"]);
    }

    #[test]
    fn acceptable_turn_needs_every_required_term() {
        let w = test_world();
        let rules = turn_rules(&w, &[GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["key".into()] }]);
        assert!(is_acceptable_turn("机の引き出しから、鍵が出てきた。", &rules));
        assert!(!is_acceptable_turn("机の引き出しが開いた。", &rules));
    }

    #[test]
    fn acceptable_turn_rejects_items_turning_up_when_nothing_was_revealed() {
        // Seen with the real fm: TAKE 本棚 → 「本棚の奥からフロッピーが落ちた。」
        let w = test_world();
        let rules = turn_rules(&w, &[GameEvent::CannotTake { feature: "desk".into() }]);
        assert!(is_acceptable_turn("机は重くて持ち上がらない。", &rules));
        assert!(!is_acceptable_turn("机の奥から鍵が落ちた。", &rules));
        assert!(!is_acceptable_turn("机を揺らすと鍵が転がり出た。", &rules));
        assert!(!is_acceptable_turn("机の隙間から鍵が出てきた。", &rules));
        assert!(!is_acceptable_turn("机の陰に鍵が現れた。", &rules));
        let rules = turn_rules(&w, &[GameEvent::InspectedFeature { feature: "desk".into() }]);
        assert!(!is_acceptable_turn("机を調べると、鍵が落ちてきた。", &rules));
        // A trap may drop something on the player.
        let rules = turn_rules(&w, &[GameEvent::Died { cause: "x".into() }]);
        assert!(is_acceptable_turn("天井から鉄骨が落ちてきた。", &rules));
    }

    #[test]
    fn acceptable_turn_rejects_questions_and_long_text() {
        let w = test_world();
        let rules = turn_rules(&w, &[GameEvent::Looked]);
        assert!(is_acceptable_turn("喫茶店。机が一つ。", &rules));
        assert!(!is_acceptable_turn("喫茶店。机が一つ。どうする？", &rules));
        assert!(!is_acceptable_turn("喫茶店。机が一つ。どうする?", &rules));
        let long = format!("喫茶店。机。{}", "あ".repeat(TURN_MAX_CHARS));
        assert!(!is_acceptable_turn(&long, &rules));
    }

    #[test]
    fn acceptable_turn_allows_only_real_directions() {
        let mut w = test_world();
        w.player.location = 1;
        let rules = turn_rules(&w, &[GameEvent::Moved { direction: Direction::East, to: 1 }]);
        // East: the way the player came. West: the only exit from here.
        assert!(is_acceptable_turn("東へ抜けると屋上だった。扉が見える。", &rules));
        assert!(is_acceptable_turn("屋上。西に戻る階段と、扉がある。", &rules));
        assert!(!is_acceptable_turn("屋上。北の空が白む。扉がある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉の南へ風が抜ける。", &rules));
    }

    #[test]
    fn acceptable_turn_rejects_interactions_the_player_did_not_make() {
        let mut w = test_world();
        w.rooms[1].features.push(container("hole", "開いたマンホール", &[], None));
        w.player.location = 1;
        let rules = turn_rules(&w, &[GameEvent::Moved { direction: Direction::East, to: 1 }]);
        // A name that happens to contain 開い is fine; opening or pressing is not.
        assert!(is_acceptable_turn("屋上。扉と開いたマンホールがある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉が開いている。開いたマンホールもある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉のボタンを押した。開いたマンホールがある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉の呼び鈴が鳴り響く。開いたマンホールがある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉が静かに動き出した。開いたマンホールがある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉に手をかけた。開いたマンホールがある。", &rules));
        assert!(!is_acceptable_turn("屋上。扉に触れると冷たい。開いたマンホールがある。", &rules));
    }

    #[test]
    fn acceptable_turn_rejects_devices_coming_to_life_on_their_own() {
        let mut w = test_world();
        w.player.location = 1;
        let rules = turn_rules(&w, &[GameEvent::Looked]);
        // Ambient light is fine; an untouched object lighting up or starting is not.
        assert!(is_acceptable_turn("屋上。街灯の光が扉を照らす。", &rules));
        for text in [
            "屋上。扉の装置が発光した。",
            "屋上。扉のランプが光った。",
            "屋上。扉の上で赤い光が光り出す。",
            "屋上。扉の表示が点灯した。",
            "屋上。扉の端末が点滅している。",
            "屋上。扉のモーターが作動した。",
            "屋上。扉の機械が起動した。",
            "屋上。扉の計器が輝き出した。",
        ] {
            assert!(!is_acceptable_turn(text, &rules), "{text}");
        }
    }

    #[test]
    fn acceptable_escape_does_not_restart_the_loop() {
        let w = test_world();
        let rules = turn_rules(&w, &[GameEvent::Escaped { feature: "door".into() }]);
        assert!(is_acceptable_turn("扉が開き、朝の光が差し込んだ。", &rules));
        assert!(!is_acceptable_turn("扉が開き、朝の光が差し込んだ。再び同じ夜が始まる。", &rules));
        assert!(!is_acceptable_turn("扉が開いた。だが影が近づいてくる。", &rules));
        assert!(!is_acceptable_turn("扉が開き、朝の光が差し込んだ。ループが続く。", &rules));
        assert!(!is_acceptable_turn("扉が開いた。だが夜はまだ終わらない。", &rules));
        assert!(!is_acceptable_turn("扉が開き、朝の光が差した。光が消え、また暗転した。", &rules));
        assert!(!is_acceptable_turn("扉が開いた。時計の針が逆回転した。", &rules));
    }

    #[test]
    fn narration_joins_lines_into_one_paragraph() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["喫茶店。  \n\n 机がある。"]);
        assert_eq!(narrate_turn(Some(&llm), &w, "見る", &[GameEvent::Looked]), "喫茶店。机がある。");
    }

    #[test]
    fn narration_drops_markdown_emphasis() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["**喫茶店**。*机*がある。"]);
        assert_eq!(narrate_turn(Some(&llm), &w, "見る", &[GameEvent::Looked]), "喫茶店。机がある。");
    }

    #[test]
    fn narrate_turn_retries_once_then_falls_back_to_facts() {
        let w = test_world();
        let events = [GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["key".into()] }];
        let llm = MockLlmClient::with_responses(["机が開いた。", "机の中に鍵があった。"]);
        assert_eq!(narrate_turn(Some(&llm), &w, "机を調べる", &events), "机の中に鍵があった。");
        assert_eq!(llm.requests().len(), 2);

        let llm = MockLlmClient::with_responses(["机が開いた。", "何かが光った？"]);
        assert_eq!(narrate_turn(Some(&llm), &w, "机を調べる", &events), fact_lines(&w, &events).join("\n"));
        assert_eq!(llm.requests().len(), 2);
    }

    #[test]
    fn narration_is_trimmed() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["喫茶店。机がある。  \n"]);
        assert_eq!(narrate_turn(Some(&llm), &w, "見る", &[GameEvent::Looked]), "喫茶店。机がある。");
    }

    #[test]
    fn narrate_turn_falls_back_on_error() {
        let llm = MockLlmClient::new();
        llm.push_error(LlmError::Timeout(std::time::Duration::from_secs(1)));
        let w = test_world();
        let events = [GameEvent::Looked];
        assert_eq!(narrate_turn(Some(&llm), &w, "見る", &events), fact_lines(&w, &events).join("\n"));
    }

    #[test]
    fn narrate_turn_without_llm_uses_facts() {
        let w = test_world();
        let events = [GameEvent::Looked];
        assert_eq!(narrate_turn(None, &w, "見る", &events), fact_lines(&w, &events).join("\n"));
    }

    #[test]
    fn mechanical_turns_skip_llm() {
        let llm = MockLlmClient::with_responses(["should not be used"]);
        let w = test_world();
        let text = narrate_turn(Some(&llm), &w, "持ち物", &[GameEvent::ShowInventory]);
        assert_eq!(text, "何も持っていない。");
        assert!(llm.requests().is_empty());
    }

    #[test]
    fn intro_uses_llm_or_falls_back() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["霧の夜が、また始まった。"]);
        assert_eq!(narrate_intro(Some(&llm), &w), "霧の夜が、また始まった。");
        assert!(llm.requests()[0].prompt.contains("喫茶店"));
        let fallback = narrate_intro(None, &w);
        assert!(fallback.contains("喫茶店"));
        assert!(fallback.contains("ループ"));
    }

    #[test]
    fn intro_tells_the_model_the_player_has_not_acted_yet() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["x"]);
        narrate_intro(Some(&llm), &w);
        let req = &llm.requests()[0];
        let instructions = req.instructions.as_deref().unwrap();
        assert!(instructions.contains(w.tone.style_instructions()));
        assert!(instructions.contains("意識を取り戻した直後"));
        assert!(instructions.contains("歩く・進む"));
        assert!(instructions.contains("方角や進める道には触れない"));
        // The goal belongs in the system notice; in the prompt it invites the
        // model to narrate the player setting off.
        assert!(!req.prompt.contains("出口を見つけて"));
        assert!(req.prompt.contains("我に返った"));
    }


    #[test]
    fn acceptable_intro_rejects_actions_directions_and_questions() {
        assert!(is_acceptable_intro("南青山、古書店。天井まで本が積み上がっている。"));
        assert!(is_acceptable_intro("開いたマンホールから冷たい風が吹き上げる。"));
        assert!(!is_acceptable_intro("古書店にたどり着いた。"));
        assert!(!is_acceptable_intro("北に道が続いている。"));
        assert!(!is_acceptable_intro("金庫の扉が開く。"));
        assert!(!is_acceptable_intro("どちらへ進むべきか。"));
    }

    #[test]
    fn intro_retries_once_when_the_model_breaks_the_rules() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["喫茶店にたどり着いた。", "コーヒーの香りが漂う。"]);
        assert_eq!(narrate_intro(Some(&llm), &w), "コーヒーの香りが漂う。");
        assert_eq!(llm.requests().len(), 2);
    }

    #[test]
    fn intro_falls_back_when_retry_also_breaks_the_rules() {
        let w = test_world();
        let llm = MockLlmClient::with_responses(["北へ歩き出した。", "東に道が続いている。"]);
        assert_eq!(narrate_intro(Some(&llm), &w), narrate_intro(None, &w));
        assert_eq!(llm.requests().len(), 2);
    }

    /// Calls the real `fm` CLI. Run with `cargo test -- --ignored live_fm`.
    #[test]
    #[ignore = "requires macOS 27 fm with the license agreed"]
    fn live_fm_intro_does_not_narrate_player_actions() {
        use crate::game::generator::generate;
        use crate::llm::fm::FmClient;
        let llm = FmClient::system();
        for seed in 0..8 {
            let w = generate(seed);
            let intro = narrate_intro(Some(&llm), &w);
            println!("[seed {seed} / {}] {intro}", w.tone.label());
            let hit = INTRO_FORBIDDEN_PHRASES.iter().find(|p| intro.contains(*p));
            assert!(hit.is_none(), "seed {seed}: {hit:?} in {intro}");
        }
    }

    /// Plays the optimal route with the real `fm` and prints every narration.
    #[test]
    #[ignore = "requires macOS 27 fm with the license agreed"]
    fn live_fm_turn_narration_samples() {
        use crate::game::engine::apply;
        use crate::game::generator::generate;
        use crate::game::solver::shortest_plan;
        use crate::llm::fm::FmClient;
        let llm = FmClient::system();
        let (mut total, mut fallbacks) = (0, 0);
        for seed in 0..4 {
            let mut w = generate(seed);
            println!("=== seed {seed} / {}", w.tone.label());
            for step in shortest_plan(&w).unwrap() {
                let events = apply(&mut w, &step.command()).events;
                let text = narrate_turn(Some(&llm), &w, &format!("{step:?}"), &events);
                let facts = fact_lines(&w, &events).join("\n");
                let fell_back = text == facts;
                total += 1;
                fallbacks += usize::from(fell_back);
                println!("--- {step:?}{}\nGM: {text:?}", if fell_back { " [FALLBACK]" } else { "" });
                assert!(fell_back || is_acceptable_turn(&text, &turn_rules(&w, &events)));
            }
        }
        println!("fallbacks: {fallbacks}/{total}");
    }

    #[test]
    fn ending_mentions_outcome() {
        let mut w = test_world();
        w.status = GameStatus::Dead { cause: "床が抜けた。".into() };
        w.player.turns_taken = 4;
        let llm = MockLlmClient::with_responses(["見事な散り際だった。"]);
        assert_eq!(narrate_ending(Some(&llm), &w), "見事な散り際だった。");
        let prompt = &llm.requests()[0].prompt;
        assert!(prompt.contains("死亡") && prompt.contains("床が抜けた") && prompt.contains('4'));
        let fallback = narrate_ending(None, &w);
        assert!(!fallback.is_empty());
        w.status = GameStatus::Escaped;
        assert!(!narrate_ending(None, &w).is_empty());
        w.status = GameStatus::OutOfTurns;
        assert!(!narrate_ending(None, &w).is_empty());
    }

    #[test]
    fn closing_and_being_spotted_require_their_names() {
        let w = test_world();
        let required = |event: GameEvent| turn_rules(&w, &[event]).required;
        assert_eq!(required(GameEvent::Closed { feature: "desk".into() }), vec!["机"]);
        let spotted = GameEvent::Spotted { feature: "desk".into(), watcher: "敵性忍者".into() };
        assert_eq!(required(spotted.clone()), vec!["机", "敵性忍者"]);
        assert!(!is_mechanical(&[GameEvent::Closed { feature: "desk".into() }]));
        assert!(!is_mechanical(&[spotted]));
        assert!(is_mechanical(&[GameEvent::NothingToClose]));
        assert!(is_mechanical(&[GameEvent::AlreadyClosed { feature: "desk".into() }]));
        assert!(is_mechanical(&[GameEvent::CannotClose { feature: "desk".into() }]));
    }

    #[test]
    fn new_puzzle_events_require_their_names() {
        let mut w = test_world();
        w.rooms[0].features.push(guard("dog", "番犬", Direction::East, "sausage"));
        w.items.insert("sausage".into(), item("sausage", "ソーセージ"));
        w.items.insert("flashlight".into(), item("flashlight", "懐中電灯"));
        let required = |event: GameEvent| turn_rules(&w, &[event]).required;
        assert_eq!(required(GameEvent::Blocked { feature: "dog".into(), direction: Direction::East }), vec!["番犬"]);
        assert_eq!(required(GameEvent::Cleared { feature: "dog".into(), item: "sausage".into() }), vec!["番犬", "ソーセージ"]);
        assert_eq!(
            required(GameEvent::Combined { item: "a".into(), with: "b".into(), product: "flashlight".into() }),
            vec!["懐中電灯"]
        );
        assert_eq!(required(GameEvent::WrongCode { feature: "desk".into(), code: "1234".into() }), vec!["机"]);
    }

}
