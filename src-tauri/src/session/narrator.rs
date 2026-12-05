//! Generates GM narration with the LLM, grounded in deterministic facts.

use super::text::{fact_lines, room_facts};
use crate::game::engine::GameEvent;
use crate::game::model::{GameStatus, GameWorld};
use crate::llm::{LlmClient, LlmRequest};

/// Builds the GM instructions for the run's tone.
pub fn instructions(world: &GameWorld) -> String {
    format!(
        "あなたは1980年代風テキストアドベンチャー『南青山ループ』のゲームマスターです。\
舞台は同じ夜が繰り返される南青山。{style}\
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
                | GameEvent::GameAlreadyOver
        )
    })
}

/// Narration for a turn. Falls back to the factual text on any LLM error.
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
    let prompt = format!(
        "プレイヤーの入力: {input}\n現在地: {room}\n事実:\n{facts}",
        room = world.current_room().name
    );
    let request = LlmRequest::new(prompt).with_instructions(instructions(world));
    ask(llm, request).unwrap_or(facts)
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

/// Attempts at an acceptable intro before using the fixed text.
const INTRO_ATTEMPTS: usize = 2;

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
    for _ in 0..INTRO_ATTEMPTS {
        match ask(llm, request.clone()) {
            Some(text) if is_acceptable_intro(&text) => return text,
            Some(_) => continue,
            None => break,
        }
    }
    fallback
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
    ask(llm, request).unwrap_or_else(|| fallback_ending(&world.status).to_string())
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

fn ask(llm: Option<&dyn LlmClient>, request: LlmRequest) -> Option<String> {
    llm?.respond(&request).ok().filter(|t| !t.trim().is_empty())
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
        let llm = MockLlmClient::with_responses(["机の引き出しが、きしんだ音を立てて開いた。"]);
        let w = test_world();
        let events = [GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["key".into()] }];
        let text = narrate_turn(Some(&llm), &w, "机を調べる", &events);
        assert_eq!(text, "机の引き出しが、きしんだ音を立てて開いた。");
        let req = &llm.requests()[0];
        assert!(req.prompt.contains("机を調べる"));
        assert!(req.prompt.contains("鍵"));
        assert!(req.prompt.contains("喫茶店"));
        assert!(req.schema.is_none());
        assert_eq!(req.instructions.as_deref(), Some(instructions(&w).as_str()));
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
}
