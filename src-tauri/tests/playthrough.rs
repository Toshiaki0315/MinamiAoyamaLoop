//! End-to-end: generated worlds can be cleared by typing Japanese commands
//! through the session (offline mode: rule-based parser + factual narration).

use minami_aoyama_loop_lib::game::generator::generate;
use minami_aoyama_loop_lib::game::model::{FeatureKind, GameStatus, GameWorld, RoomId};
use minami_aoyama_loop_lib::llm::mock::MockLlmClient;
use minami_aoyama_loop_lib::llm::LlmError;
use minami_aoyama_loop_lib::session::GameSession;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

fn offline_session(mut world: GameWorld) -> GameSession {
    // Generous budget: this test checks the parser/engine path, not pacing.
    world.player.turns_left = 99;
    world.max_turns = 99;
    let mock = MockLlmClient::new();
    mock.push_error(LlmError::Unavailable("offline test".into()));
    GameSession::from_world(world, Arc::new(mock))
}

/// Directions (as Japanese input) for the shortest path between rooms.
fn path(world: &GameWorld, from: RoomId, to: RoomId) -> Vec<String> {
    let mut prev: HashMap<RoomId, (RoomId, String)> = HashMap::new();
    let mut queue = VecDeque::from([from]);
    while let Some(r) = queue.pop_front() {
        for (dir, &next) in &world.rooms[r].exits {
            if next != from && !prev.contains_key(&next) {
                prev.insert(next, (r, format!("{}へ行く", dir.label())));
                queue.push_back(next);
            }
        }
    }
    let mut steps = Vec::new();
    let mut cur = to;
    while cur != from {
        let (p, step) = prev[&cur].clone();
        steps.push(step);
        cur = p;
    }
    steps.reverse();
    steps
}

/// Where an item can be picked up: (room, Some(container name) if hidden).
fn locate_item(world: &GameWorld, id: &str) -> (RoomId, Option<String>) {
    for room in &world.rooms {
        if room.items.iter().any(|i| i == id) {
            return (room.id, None);
        }
        for f in &room.features {
            if let FeatureKind::Container { contents, .. } = &f.kind {
                if contents.iter().any(|c| c == id) {
                    return (room.id, Some(f.name.clone()));
                }
            }
        }
    }
    panic!("item {id} not placed");
}

struct Player {
    session: GameSession,
    location: RoomId,
}

impl Player {
    fn say(&mut self, input: &str) {
        let r = self.session.submit(input);
        assert_eq!(r.state.status, self.session.world().status);
        self.location = self.session.world().player.location;
    }

    fn walk_to(&mut self, room: RoomId) {
        for step in path(self.session.world(), self.location, room) {
            self.say(&step);
        }
        assert_eq!(self.location, room, "navigation failed");
    }

    fn fetch(&mut self, id: &str) {
        let world = self.session.world().clone();
        let (room, container) = locate_item(&world, id);
        self.walk_to(room);
        if let Some(container) = container {
            self.say(&format!("{container}を調べる"));
        }
        let name = world.item_name(id);
        self.say(&format!("{name}を取る"));
        assert!(self.session.world().has_item(id), "could not take {name}");
    }
}

#[test]
fn generated_worlds_can_be_cleared_with_japanese_commands() {
    for seed in 0..80 {
        let world = generate(seed);
        let mut player = Player { session: offline_session(world.clone()), location: 0 };

        let (exit_room, exit_name, key) = world
            .rooms
            .iter()
            .flat_map(|r| r.features.iter().map(move |f| (r.id, f)))
            .find_map(|(room, f)| match &f.kind {
                FeatureKind::Exit { required_item } => Some((room, f.name.clone(), required_item.clone())),
                _ => None,
            })
            .expect("exit");

        let (key_room, key_container) = locate_item(&world, &key);
        let container_name = key_container.expect("key is always hidden");
        let lock = world.rooms[key_room]
            .features
            .iter()
            .find(|f| f.name == container_name)
            .and_then(|f| match &f.kind {
                FeatureKind::Container { required_item, .. } => required_item.clone(),
                _ => None,
            });

        if let Some(tool) = &lock {
            player.fetch(tool);
            player.walk_to(key_room);
            player.say(&format!("{}を{}に使う", world.item_name(tool), container_name));
        }
        player.fetch(&key);
        player.walk_to(exit_room);
        player.say(&format!("{}を{}に使う", world.item_name(&key), exit_name));

        assert_eq!(player.session.world().status, GameStatus::Escaped, "seed {seed}");
    }
}
