//! Applies a [`Command`] to the world. All rules live here; the LLM only
//! narrates the resulting [`GameEvent`]s.

use super::command::{Action, Command};
use super::model::*;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GameEvent {
    Looked,
    Moved { direction: Direction, to: RoomId },
    NoExit { direction: Option<Direction> },
    InspectedFeature { feature: FeatureId },
    InspectedItem { item: ItemId },
    Opened { feature: FeatureId, with: Option<ItemId>, revealed: Vec<ItemId> },
    AlreadyOpened { feature: FeatureId },
    Locked { feature: FeatureId },
    Taken { item: ItemId },
    AlreadyHeld { item: ItemId },
    CannotTake { feature: FeatureId },
    NotFound { target: Option<String> },
    NotHeld { item: String },
    NothingHappened { item: Option<ItemId>, target: Option<FeatureId> },
    Escaped { feature: FeatureId },
    Died { cause: String },
    /// A one-off interruption that cost extra turns.
    Ambushed { threat: String, text: String },
    OutOfTurns,
    ShowInventory,
    ShowHelp,
    NotUnderstood,
    GameAlreadyOver,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TurnResult {
    pub events: Vec<GameEvent>,
    pub consumed_turn: bool,
}

/// Applies one command, mutating the world, and reports what happened.
pub fn apply(world: &mut GameWorld, command: &Command) -> TurnResult {
    if world.status.is_over() {
        return free(GameEvent::GameAlreadyOver);
    }
    let mut result = match command.action {
        Action::Look => free(GameEvent::Looked),
        Action::Inventory => free(GameEvent::ShowInventory),
        Action::Help => free(GameEvent::ShowHelp),
        Action::Unknown => free(GameEvent::NotUnderstood),
        Action::Move => do_move(world, command.target.as_deref()),
        Action::Inspect => do_inspect(world, command.target.as_deref()),
        Action::Take => do_take(world, command.target.as_deref()),
        Action::Use => do_use(world, command.item.as_deref(), command.target.as_deref()),
    };
    if result.consumed_turn {
        spend_turn(world, &mut result.events);
    }
    result
}

fn free(event: GameEvent) -> TurnResult {
    TurnResult { events: vec![event], consumed_turn: false }
}

fn spent(event: GameEvent) -> TurnResult {
    TurnResult { events: vec![event], consumed_turn: true }
}

fn not_found(target: Option<&str>) -> TurnResult {
    free(GameEvent::NotFound { target: target.map(Into::into) })
}

fn spend_turn(world: &mut GameWorld, events: &mut Vec<GameEvent>) {
    world.player.turns_left = world.player.turns_left.saturating_sub(1);
    world.player.turns_taken += 1;
    for event in events.iter() {
        match event {
            GameEvent::Escaped { .. } => world.status = GameStatus::Escaped,
            GameEvent::Died { cause } => world.status = GameStatus::Dead { cause: cause.clone() },
            _ => {}
        }
    }
    if world.status == GameStatus::Playing && world.player.turns_left == 0 {
        world.status = GameStatus::OutOfTurns;
        events.push(GameEvent::OutOfTurns);
    }
}

// ---- target resolution -------------------------------------------------

fn feature_here(world: &GameWorld, query: &str) -> Option<usize> {
    world
        .current_room()
        .features
        .iter()
        .position(|f| names_match(query, &f.id, &f.name, &f.aliases))
}

fn item_matching<'a>(world: &GameWorld, ids: &'a [ItemId], query: &str) -> Option<&'a ItemId> {
    ids.iter().find(|id| {
        world.item(id).is_some_and(|i| names_match(query, &i.id, &i.name, &i.aliases))
    })
}

fn held_item(world: &GameWorld, query: &str) -> Option<ItemId> {
    item_matching(world, &world.player.inventory, query).cloned()
}

fn visible_item(world: &GameWorld, query: &str) -> Option<ItemId> {
    item_matching(world, &world.current_room().items, query).cloned()
}

// ---- actions -----------------------------------------------------------

fn do_move(world: &mut GameWorld, target: Option<&str>) -> TurnResult {
    let Some(direction) = target.and_then(Direction::parse) else {
        return free(GameEvent::NoExit { direction: None });
    };
    let Some(&to) = world.current_room().exits.get(&direction) else {
        return free(GameEvent::NoExit { direction: Some(direction) });
    };
    world.player.location = to;
    let mut result = spent(GameEvent::Moved { direction, to });
    result.events.extend(spring_ambush(world, to));
    result
}

/// Triggers the ambush the first time the player walks into its room.
fn spring_ambush(world: &mut GameWorld, room: RoomId) -> Option<GameEvent> {
    let ambush = world.ambush.as_mut().filter(|a| a.room == room && !a.triggered)?;
    ambush.triggered = true;
    let event = GameEvent::Ambushed { threat: ambush.threat.clone(), text: ambush.text.clone() };
    world.player.turns_left = world.player.turns_left.saturating_sub(AMBUSH_TURN_COST);
    world.player.turns_taken += AMBUSH_TURN_COST;
    Some(event)
}

fn do_inspect(world: &mut GameWorld, target: Option<&str>) -> TurnResult {
    let Some(query) = target else {
        return free(GameEvent::Looked);
    };
    if let Some(index) = feature_here(world, query) {
        return inspect_feature(world, index);
    }
    let item = held_item(world, query).or_else(|| visible_item(world, query));
    match item {
        Some(item) => spent(GameEvent::InspectedItem { item }),
        None => not_found(target),
    }
}

fn inspect_feature(world: &mut GameWorld, index: usize) -> TurnResult {
    let feature = &world.current_room().features[index];
    let id = feature.id.clone();
    let FeatureKind::Container { required_item, opened, .. } = &feature.kind else {
        return spent(GameEvent::InspectedFeature { feature: id });
    };
    if *opened {
        return spent(GameEvent::AlreadyOpened { feature: id });
    }
    match required_item.clone() {
        None => spent(open_container(world, index, None)),
        Some(tool) if world.has_item(&tool) => spent(open_container(world, index, Some(tool))),
        Some(_) => spent(GameEvent::Locked { feature: id }),
    }
}

/// Opens the container and moves its contents onto the room floor.
fn open_container(world: &mut GameWorld, index: usize, with: Option<ItemId>) -> GameEvent {
    let room = world.current_room_mut();
    let feature = &mut room.features[index];
    let id = feature.id.clone();
    let mut revealed = Vec::new();
    if let FeatureKind::Container { contents, opened, .. } = &mut feature.kind {
        *opened = true;
        revealed = std::mem::take(contents);
    }
    room.items.extend(revealed.iter().cloned());
    GameEvent::Opened { feature: id, with, revealed }
}

fn do_take(world: &mut GameWorld, target: Option<&str>) -> TurnResult {
    let Some(query) = target else {
        return not_found(None);
    };
    if let Some(item) = visible_item(world, query) {
        world.current_room_mut().items.retain(|i| i != &item);
        world.player.inventory.push(item.clone());
        return spent(GameEvent::Taken { item });
    }
    if let Some(item) = held_item(world, query) {
        return free(GameEvent::AlreadyHeld { item });
    }
    let Some(index) = feature_here(world, query) else {
        return not_found(target);
    };
    let feature = &world.current_room().features[index];
    match &feature.kind {
        FeatureKind::Trap { cause } => spent(GameEvent::Died { cause: cause.clone() }),
        _ => spent(GameEvent::CannotTake { feature: feature.id.clone() }),
    }
}

fn do_use(world: &mut GameWorld, item: Option<&str>, target: Option<&str>) -> TurnResult {
    // The LLM sometimes puts a feature ("button") into `item`.
    let (item, target) = match (item, target) {
        (Some(i), None) if feature_here(world, i).is_some() && held_item(world, i).is_none() => {
            (None, Some(i))
        }
        other => other,
    };
    let held = match item {
        Some(query) => match held_item(world, query) {
            Some(id) => Some(id),
            None => return free(GameEvent::NotHeld { item: query.into() }),
        },
        None => None,
    };
    match (held, target) {
        (held, Some(query)) => match feature_here(world, query) {
            Some(index) => use_on_feature(world, held, index),
            None => not_found(Some(query)),
        },
        (Some(held), None) => use_without_target(world, held),
        (None, None) => not_found(None),
    }
}

fn use_without_target(world: &mut GameWorld, item: ItemId) -> TurnResult {
    let lock = world.current_room().features.iter().position(|f| requires(f, &item));
    match lock {
        Some(index) => use_on_feature(world, Some(item), index),
        None => spent(GameEvent::NothingHappened { item: Some(item), target: None }),
    }
}

fn requires(feature: &Feature, item: &str) -> bool {
    match &feature.kind {
        FeatureKind::Exit { required_item } => required_item == item,
        FeatureKind::Container { required_item: Some(r), opened: false, .. } => r == item,
        _ => false,
    }
}

fn use_on_feature(world: &mut GameWorld, item: Option<ItemId>, index: usize) -> TurnResult {
    let feature = &world.current_room().features[index];
    let id = feature.id.clone();
    let nothing = GameEvent::NothingHappened { item: item.clone(), target: Some(id.clone()) };
    match &feature.kind {
        FeatureKind::Trap { cause } => spent(GameEvent::Died { cause: cause.clone() }),
        FeatureKind::Exit { required_item } if item.as_ref() == Some(required_item) => {
            spent(GameEvent::Escaped { feature: id })
        }
        FeatureKind::Exit { .. } if item.is_none() => spent(GameEvent::Locked { feature: id }),
        FeatureKind::Container { .. } if item.is_none() => inspect_feature(world, index),
        FeatureKind::Container { required_item: Some(r), opened: false, .. }
            if item.as_ref() == Some(r) =>
        {
            spent(open_container(world, index, item))
        }
        _ => spent(nothing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::generator::generate;
    use crate::game::rng::SeededRng;
    use crate::game::solver::fixtures::*;

    /// A(0) -- B(1).
    /// A: desk [memo], safe [key] locked by memo, red button trap, lamp.
    /// B: door (exit, needs key), photo on the floor.
    fn test_world() -> GameWorld {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(container("desk", "机", &["memo"], None));
        rooms[0].features.push(container("safe", "金庫", &["key"], Some("memo")));
        rooms[0].features.push(feature("button", "赤いボタン", FeatureKind::Trap { cause: "床が抜けた".into() }));
        rooms[0].features.push(feature("lamp", "ガス灯", FeatureKind::Scenery));
        rooms[1].features.push(exit("key"));
        rooms[1].items.push("photo".into());
        world(rooms, vec![item("key", "鍵"), item("memo", "メモ"), item("photo", "写真")], 10)
    }

    fn cmd(action: Action) -> Command {
        Command::new(action)
    }

    fn run(world: &mut GameWorld, command: Command) -> TurnResult {
        apply(world, &command)
    }

    #[test]
    fn look_inventory_help_unknown_are_free() {
        let mut w = test_world();
        assert_eq!(run(&mut w, cmd(Action::Look)), TurnResult { events: vec![GameEvent::Looked], consumed_turn: false });
        assert_eq!(run(&mut w, cmd(Action::Inventory)).events, vec![GameEvent::ShowInventory]);
        assert_eq!(run(&mut w, cmd(Action::Help)).events, vec![GameEvent::ShowHelp]);
        assert_eq!(run(&mut w, cmd(Action::Unknown)).events, vec![GameEvent::NotUnderstood]);
        assert_eq!(w.player.turns_left, 10);
    }

    fn ambushed_world() -> GameWorld {
        let mut w = test_world();
        w.ambush = Some(Ambush { room: 1, threat: "敵性忍者".into(), text: "敵性忍者が降ってきた！".into(), triggered: false });
        w
    }

    #[test]
    fn first_entry_into_the_ambush_room_costs_an_extra_turn() {
        let mut w = ambushed_world();
        let r = run(&mut w, cmd(Action::Move).with_target("east"));
        assert_eq!(
            r.events,
            vec![
                GameEvent::Moved { direction: Direction::East, to: 1 },
                GameEvent::Ambushed { threat: "敵性忍者".into(), text: "敵性忍者が降ってきた！".into() },
            ]
        );
        assert_eq!((w.player.turns_left, w.player.turns_taken), (10 - 1 - AMBUSH_TURN_COST, 1 + AMBUSH_TURN_COST));
        assert!(w.ambush.as_ref().unwrap().triggered);
    }

    #[test]
    fn ambush_happens_only_once() {
        let mut w = ambushed_world();
        run(&mut w, cmd(Action::Move).with_target("east"));
        run(&mut w, cmd(Action::Move).with_target("west"));
        let r = run(&mut w, cmd(Action::Move).with_target("east"));
        assert_eq!(r.events, vec![GameEvent::Moved { direction: Direction::East, to: 1 }]);
    }

    #[test]
    fn ambush_can_use_up_the_last_turns() {
        let mut w = ambushed_world();
        w.player.turns_left = 2;
        let r = run(&mut w, cmd(Action::Move).with_target("east"));
        assert_eq!(r.events.last(), Some(&GameEvent::OutOfTurns));
        assert_eq!((w.player.turns_left, w.status.clone()), (0, GameStatus::OutOfTurns));
    }

    #[test]
    fn move_through_exit_consumes_turn() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Move).with_target("east"));
        assert_eq!(r.events, vec![GameEvent::Moved { direction: Direction::East, to: 1 }]);
        assert!(r.consumed_turn);
        assert_eq!(w.player.location, 1);
        assert_eq!((w.player.turns_left, w.player.turns_taken), (9, 1));
    }

    #[test]
    fn move_accepts_japanese_direction() {
        let mut w = test_world();
        run(&mut w, cmd(Action::Move).with_target("東"));
        assert_eq!(w.player.location, 1);
    }

    #[test]
    fn bumping_a_wall_is_free() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Move).with_target("north"));
        assert_eq!(r.events, vec![GameEvent::NoExit { direction: Some(Direction::North) }]);
        assert!(!r.consumed_turn);
        let r = run(&mut w, cmd(Action::Move).with_target("up"));
        assert_eq!(r.events, vec![GameEvent::NoExit { direction: None }]);
    }

    #[test]
    fn inspecting_unlocked_container_reveals_contents() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Inspect).with_target("机"));
        assert_eq!(
            r.events,
            vec![GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec!["memo".into()] }]
        );
        assert!(r.consumed_turn);
        assert!(w.rooms[0].items.contains(&"memo".to_string()));
        let r = run(&mut w, cmd(Action::Inspect).with_target("desk"));
        assert_eq!(r.events, vec![GameEvent::AlreadyOpened { feature: "desk".into() }]);
    }

    #[test]
    fn locked_container_needs_its_tool() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Inspect).with_target("safe"));
        assert_eq!(r.events, vec![GameEvent::Locked { feature: "safe".into() }]);
        assert!(r.consumed_turn);
    }

    #[test]
    fn inspecting_locked_container_while_holding_tool_opens_it() {
        let mut w = test_world();
        w.player.inventory.push("memo".into());
        let r = run(&mut w, cmd(Action::Inspect).with_target("金庫"));
        assert_eq!(
            r.events,
            vec![GameEvent::Opened { feature: "safe".into(), with: Some("memo".into()), revealed: vec!["key".into()] }]
        );
    }

    #[test]
    fn inspecting_scenery_trap_and_items() {
        let mut w = test_world();
        assert_eq!(
            run(&mut w, cmd(Action::Inspect).with_target("lamp")).events,
            vec![GameEvent::InspectedFeature { feature: "lamp".into() }]
        );
        // Looking at a trap is safe.
        assert_eq!(
            run(&mut w, cmd(Action::Inspect).with_target("button")).events,
            vec![GameEvent::InspectedFeature { feature: "button".into() }]
        );
        assert_eq!(w.status, GameStatus::Playing);
        w.player.inventory.push("key".into());
        assert_eq!(
            run(&mut w, cmd(Action::Inspect).with_target("鍵")).events,
            vec![GameEvent::InspectedItem { item: "key".into() }]
        );
    }

    #[test]
    fn inspect_without_target_is_look() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Inspect));
        assert_eq!(r.events, vec![GameEvent::Looked]);
        assert!(!r.consumed_turn);
    }

    #[test]
    fn unknown_or_remote_targets_are_not_found_and_free() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Inspect).with_target("photo"));
        assert_eq!(r.events, vec![GameEvent::NotFound { target: Some("photo".into()) }]);
        assert!(!r.consumed_turn);
        let r = run(&mut w, cmd(Action::Take).with_target("ユニコーン"));
        assert_eq!(r.events, vec![GameEvent::NotFound { target: Some("ユニコーン".into()) }]);
        let r = run(&mut w, cmd(Action::Take));
        assert_eq!(r.events, vec![GameEvent::NotFound { target: None }]);
    }

    #[test]
    fn take_visible_item() {
        let mut w = test_world();
        run(&mut w, cmd(Action::Move).with_target("east"));
        let r = run(&mut w, cmd(Action::Take).with_target("写真"));
        assert_eq!(r.events, vec![GameEvent::Taken { item: "photo".into() }]);
        assert!(r.consumed_turn);
        assert!(w.has_item("photo"));
        assert!(w.rooms[1].items.is_empty());
        let r = run(&mut w, cmd(Action::Take).with_target("photo"));
        assert_eq!(r.events, vec![GameEvent::AlreadyHeld { item: "photo".into() }]);
        assert!(!r.consumed_turn);
    }

    #[test]
    fn hidden_items_cannot_be_taken_before_reveal() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Take).with_target("memo"));
        assert_eq!(r.events, vec![GameEvent::NotFound { target: Some("memo".into()) }]);
    }

    #[test]
    fn taking_features() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Take).with_target("lamp"));
        assert_eq!(r.events, vec![GameEvent::CannotTake { feature: "lamp".into() }]);
        let r = run(&mut w, cmd(Action::Take).with_target("赤いボタン"));
        assert_eq!(r.events, vec![GameEvent::Died { cause: "床が抜けた".into() }]);
        assert_eq!(w.status, GameStatus::Dead { cause: "床が抜けた".into() });
    }

    #[test]
    fn touching_trap_kills() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Use).with_target("button"));
        assert_eq!(r.events, vec![GameEvent::Died { cause: "床が抜けた".into() }]);
        assert!(w.status.is_over());
    }

    #[test]
    fn trap_named_as_item_still_triggers() {
        let mut w = test_world();
        run(&mut w, cmd(Action::Use).with_item("button"));
        assert!(matches!(w.status, GameStatus::Dead { .. }));
    }

    #[test]
    fn using_unheld_item_is_free() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Use).with_item("key").with_target("safe"));
        assert_eq!(r.events, vec![GameEvent::NotHeld { item: "key".into() }]);
        assert!(!r.consumed_turn);
    }

    #[test]
    fn using_tool_on_container_opens_it() {
        let mut w = test_world();
        w.player.inventory.push("memo".into());
        let r = run(&mut w, cmd(Action::Use).with_item("memo").with_target("safe"));
        assert_eq!(
            r.events,
            vec![GameEvent::Opened { feature: "safe".into(), with: Some("memo".into()), revealed: vec!["key".into()] }]
        );
    }

    #[test]
    fn using_item_without_target_finds_matching_lock() {
        let mut w = test_world();
        w.player.inventory.push("memo".into());
        let r = run(&mut w, cmd(Action::Use).with_item("memo"));
        assert!(matches!(&r.events[0], GameEvent::Opened { feature, .. } if feature == "safe"));
    }

    #[test]
    fn using_wrong_item_does_nothing_but_costs_turn() {
        let mut w = test_world();
        w.player.inventory.push("photo".into());
        let r = run(&mut w, cmd(Action::Use).with_item("photo").with_target("safe"));
        assert_eq!(
            r.events,
            vec![GameEvent::NothingHappened { item: Some("photo".into()), target: Some("safe".into()) }]
        );
        assert!(r.consumed_turn);
        let r = run(&mut w, cmd(Action::Use).with_item("photo"));
        assert_eq!(r.events, vec![GameEvent::NothingHappened { item: Some("photo".into()), target: None }]);
    }

    #[test]
    fn using_nothing_is_not_found() {
        let mut w = test_world();
        let r = run(&mut w, cmd(Action::Use));
        assert_eq!(r.events, vec![GameEvent::NotFound { target: None }]);
        assert!(!r.consumed_turn);
    }

    #[test]
    fn exit_without_key_is_locked() {
        let mut w = test_world();
        run(&mut w, cmd(Action::Move).with_target("east"));
        let r = run(&mut w, cmd(Action::Use).with_target("door"));
        assert_eq!(r.events, vec![GameEvent::Locked { feature: "door".into() }]);
    }

    #[test]
    fn full_playthrough_escapes() {
        let mut w = test_world();
        let script = [
            cmd(Action::Inspect).with_target("desk"),
            cmd(Action::Take).with_target("memo"),
            cmd(Action::Use).with_item("memo").with_target("safe"),
            cmd(Action::Take).with_target("key"),
            cmd(Action::Move).with_target("east"),
        ];
        for c in &script {
            apply(&mut w, c);
        }
        let r = run(&mut w, cmd(Action::Use).with_item("key").with_target("door"));
        assert_eq!(r.events, vec![GameEvent::Escaped { feature: "door".into() }]);
        assert_eq!(w.status, GameStatus::Escaped);
        assert_eq!(w.player.turns_taken, 6);
    }

    #[test]
    fn running_out_of_turns_ends_game() {
        let mut w = test_world();
        w.player.turns_left = 2;
        run(&mut w, cmd(Action::Move).with_target("east"));
        let r = run(&mut w, cmd(Action::Move).with_target("west"));
        assert_eq!(r.events, vec![GameEvent::Moved { direction: Direction::West, to: 0 }, GameEvent::OutOfTurns]);
        assert_eq!(w.status, GameStatus::OutOfTurns);
    }

    #[test]
    fn escaping_on_last_turn_wins() {
        let mut w = test_world();
        w.player.location = 1;
        w.player.inventory.push("key".into());
        w.player.turns_left = 1;
        let r = run(&mut w, cmd(Action::Use).with_item("key"));
        assert_eq!(r.events, vec![GameEvent::Escaped { feature: "door".into() }]);
        assert_eq!(w.status, GameStatus::Escaped);
    }

    #[test]
    fn commands_after_game_over_are_ignored() {
        let mut w = test_world();
        w.status = GameStatus::Escaped;
        let r = run(&mut w, cmd(Action::Move).with_target("east"));
        assert_eq!(r, TurnResult { events: vec![GameEvent::GameAlreadyOver], consumed_turn: false });
        assert_eq!(w.player.location, 0);
    }

    /// Random commands on generated worlds never panic and keep invariants.
    #[test]
    fn fuzz_generated_worlds_keep_invariants() {
        let actions = Action::ALL;
        for seed in 0..100 {
            let mut w = generate(seed);
            let mut rng = SeededRng::new(seed + 1000);
            let mut names: Vec<String> = w.items.keys().cloned().collect();
            names.extend(w.rooms.iter().flat_map(|r| r.features.iter().map(|f| f.id.clone())));
            names.extend(Direction::ALL.map(|d| d.key().to_string()));
            for _ in 0..40 {
                let mut c = Command::new(*rng.choose(&actions).unwrap());
                if rng.chance(3, 4) {
                    c.target = rng.choose(&names).cloned();
                }
                if rng.chance(1, 3) {
                    c.item = rng.choose(&names).cloned();
                }
                apply(&mut w, &c);
                assert_eq!(w.player.turns_left + w.player.turns_taken, w.max_turns, "seed {seed}");
                if w.player.turns_left == 0 {
                    assert!(w.status.is_over(), "seed {seed}");
                }
            }
        }
    }
}
