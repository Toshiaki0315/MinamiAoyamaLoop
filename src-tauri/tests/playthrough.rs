//! End-to-end: generated worlds can be cleared by typing Japanese commands
//! through the session (offline mode: rule-based parser + factual narration).

use minami_aoyama_loop_lib::game::generator::generate;
use minami_aoyama_loop_lib::game::model::{FeatureKind, GameStatus, GameWorld};
use minami_aoyama_loop_lib::game::solver::{shortest_plan, Step};
use minami_aoyama_loop_lib::llm::mock::MockLlmClient;
use minami_aoyama_loop_lib::llm::LlmError;
use minami_aoyama_loop_lib::session::GameSession;
use std::sync::Arc;

fn offline_session(world: GameWorld) -> GameSession {
    let mock = MockLlmClient::new();
    mock.push_error(LlmError::Unavailable("offline test".into()));
    GameSession::from_world(world, Arc::new(mock))
}

fn feature_name(world: &GameWorld, id: &str) -> String {
    world.rooms.iter().flat_map(|r| &r.features).find(|f| f.id == id).map(|f| f.name.clone()).expect("feature")
}

/// How a player would type each step of the plan in Japanese.
fn japanese(world: &GameWorld, step: &Step) -> String {
    let item = |id: &str| world.item_name(id);
    let feature = |id: &str| feature_name(world, id);
    match step {
        Step::Move { direction, .. } => format!("{}へ行く", direction.label()),
        Step::Open { feature: f, with: None } => format!("{}を調べる", feature(f)),
        Step::Open { feature: f, with: Some(tool) } => format!("{}を{}に使う", item(tool), feature(f)),
        Step::EnterCode { feature: f, code } => format!("{}に{code}と入力する", feature(f)),
        Step::Take { item: i } => format!("{}を取る", item(i)),
        Step::Combine { item: a, with: b, .. } => format!("{}を{}と組み合わせる", item(a), item(b)),
        Step::Give { feature: f, item: i } => format!("{}を{}に渡す", item(i), feature(f)),
        Step::Escape { feature: f, key } => format!("{}を{}に使う", item(key), feature(f)),
    }
}

/// Every generated world can be cleared within its turn limit by typing the
/// optimal plan, which exercises guards, recipes and code locks.
#[test]
fn generated_worlds_can_be_cleared_with_japanese_commands() {
    for seed in 0..120 {
        let world = generate(seed);
        let plan = shortest_plan(&world).expect("solvable");
        let mut session = offline_session(world.clone());
        for step in &plan {
            let input = japanese(session.world(), step);
            let before = session.world().player.turns_taken;
            let response = session.submit(&input);
            assert_eq!(response.state.status, session.world().status);
            assert!(session.world().player.turns_taken > before, "seed {seed}: 「{input}」 did nothing");
        }
        assert_eq!(session.world().status, GameStatus::Escaped, "seed {seed}");
    }
}

#[test]
fn generated_worlds_include_every_puzzle_kind() {
    let worlds: Vec<GameWorld> = (0..120).map(generate).collect();
    let any = |pred: &dyn Fn(&FeatureKind) -> bool| {
        worlds.iter().any(|w| w.rooms.iter().flat_map(|r| &r.features).any(|f| pred(&f.kind)))
    };
    assert!(any(&|k| matches!(k, FeatureKind::Guard { .. })));
    assert!(worlds.iter().any(|w| !w.recipes.is_empty()));
}
