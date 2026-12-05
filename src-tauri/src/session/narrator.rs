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

/// Opening narration for a new run.
pub fn narrate_intro(llm: Option<&dyn LlmClient>, world: &GameWorld) -> String {
    let facts = room_facts(world).join("\n");
    let fallback = format!(
        "気がつくと、深夜の南青山に立っていた。この夜はもう何度も繰り返されている——終わらないループだ。\n{facts}"
    );
    let prompt = format!(
        "ゲーム開始。主人公は同じ夜を繰り返す南青山で目を覚ました。出口を見つけてループを抜け出すのが目的。\n事実:\n{facts}"
    );
    ask(llm, LlmRequest::new(prompt).with_instructions(instructions(world))).unwrap_or(fallback)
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
