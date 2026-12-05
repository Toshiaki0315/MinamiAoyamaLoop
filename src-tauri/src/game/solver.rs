//! Breadth-first solver that proves a generated world can be cleared and
//! measures the minimum number of turns needed ("par").

use super::command::{Action, Command};
use super::model::{Direction, FeatureId, FeatureKind, GameWorld, ItemId, RoomId};
use std::collections::{HashMap, HashSet, VecDeque};

/// One turn-consuming action of an optimal solution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Move { direction: Direction, to: RoomId },
    /// Inspect an unlocked container, or use `with` on a locked one.
    Open { feature: FeatureId, with: Option<ItemId> },
    Take { item: ItemId },
    /// Use `key` on the exit.
    Escape { feature: FeatureId, key: ItemId },
}

impl Step {
    /// The engine command that performs this step.
    pub fn command(&self) -> Command {
        match self {
            Step::Move { direction, .. } => Command::new(Action::Move).with_target(direction.key()),
            Step::Open { feature, with: None } => Command::new(Action::Inspect).with_target(feature),
            Step::Open { feature, with: Some(tool) } => Command::new(Action::Use).with_item(tool).with_target(feature),
            Step::Take { item } => Command::new(Action::Take).with_target(item),
            Step::Escape { feature, key } => Command::new(Action::Use).with_item(key).with_target(feature),
        }
    }
}

/// An optimal sequence of actions from the world's current state to the
/// escape, or `None` if the world cannot be cleared.
pub fn shortest_plan(world: &GameWorld) -> Option<Vec<Step>> {
    let index = Index::build(world);
    let start = index.initial_state(world);
    let mut parents: HashMap<State, (State, Step)> = HashMap::new();
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(state) = queue.pop_front() {
        if let Some(escape) = index.escape_step(state) {
            let mut plan = reconstruct(&parents, start, state);
            plan.push(escape);
            return Some(plan);
        }
        for (next, step) in index.successors(world, state) {
            if seen.insert(next) {
                parents.insert(next, (state, step));
                queue.push_back(next);
            }
        }
    }
    None
}

fn reconstruct(parents: &HashMap<State, (State, Step)>, start: State, end: State) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut current = end;
    while current != start {
        let (previous, step) = &parents[&current];
        steps.push(step.clone());
        current = *previous;
    }
    steps.reverse();
    steps
}

/// Minimum number of turn-consuming actions needed to escape, or `None` if
/// the world cannot be cleared.
pub fn shortest_solution(world: &GameWorld) -> Option<u32> {
    shortest_plan(world).map(|plan| plan.len() as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    location: RoomId,
    inventory: u64,
    opened: u64,
}

struct ContainerInfo {
    room: RoomId,
    feature: FeatureId,
    contents: Vec<usize>,
    required: Option<usize>,
    initially_opened: bool,
}

/// Bit indices for items and containers so a state fits in a few integers.
struct Index {
    items: Vec<ItemId>,
    containers: Vec<ContainerInfo>,
    /// `(room, required item bit, feature id)` for every exit.
    exits: Vec<(RoomId, usize, FeatureId)>,
}

impl Index {
    fn build(world: &GameWorld) -> Self {
        let items: Vec<ItemId> = world.items.keys().cloned().collect();
        let bit = |id: &ItemId| items.iter().position(|i| i == id);
        let mut containers = Vec::new();
        let mut exits = Vec::new();
        for room in &world.rooms {
            for feature in &room.features {
                match &feature.kind {
                    FeatureKind::Container { contents, required_item, opened } => {
                        containers.push(ContainerInfo {
                            room: room.id,
                            feature: feature.id.clone(),
                            contents: contents.iter().filter_map(bit).collect(),
                            required: required_item.as_ref().and_then(bit),
                            initially_opened: *opened,
                        });
                    }
                    FeatureKind::Exit { required_item } => {
                        if let Some(b) = bit(required_item) {
                            exits.push((room.id, b, feature.id.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
        Self { items, containers, exits }
    }

    fn initial_state(&self, world: &GameWorld) -> State {
        let inventory = world
            .player
            .inventory
            .iter()
            .filter_map(|id| self.items.iter().position(|i| i == id))
            .fold(0, |acc, b| acc | (1 << b));
        let opened = self
            .containers
            .iter()
            .enumerate()
            .filter(|(_, c)| c.initially_opened)
            .fold(0, |acc, (i, _)| acc | (1 << i));
        State { location: world.player.location, inventory, opened }
    }

    fn escape_step(&self, state: State) -> Option<Step> {
        self.exits
            .iter()
            .find(|(room, key, _)| *room == state.location && state.inventory & (1 << key) != 0)
            .map(|(_, key, feature)| Step::Escape { feature: feature.clone(), key: self.items[*key].clone() })
    }

    fn successors(&self, world: &GameWorld, state: State) -> Vec<(State, Step)> {
        let mut next = Vec::new();
        for (&direction, &to) in &world.rooms[state.location].exits {
            next.push((State { location: to, ..state }, Step::Move { direction, to }));
        }
        for i in self.openable(state).collect::<Vec<_>>() {
            let container = &self.containers[i];
            let step = Step::Open {
                feature: container.feature.clone(),
                with: container.required.map(|b| self.items[b].clone()),
            };
            next.push((State { opened: state.opened | (1 << i), ..state }, step));
        }
        for b in self.takeable(world, state) {
            let step = Step::Take { item: self.items[b].clone() };
            next.push((State { inventory: state.inventory | (1 << b), ..state }, step));
        }
        next
    }

    fn openable(&self, state: State) -> impl Iterator<Item = usize> + '_ {
        self.containers.iter().enumerate().filter_map(move |(i, c)| {
            let closed = state.opened & (1 << i) == 0;
            let unlocked = c.required.is_none_or(|r| state.inventory & (1 << r) != 0);
            (c.room == state.location && closed && unlocked).then_some(i)
        })
    }

    fn takeable(&self, world: &GameWorld, state: State) -> Vec<usize> {
        let room = &world.rooms[state.location];
        let loose = room.items.iter().filter_map(|id| self.items.iter().position(|i| i == id));
        let revealed = self
            .containers
            .iter()
            .enumerate()
            .filter(|(i, c)| c.room == state.location && state.opened & (1 << i) != 0)
            .flat_map(|(_, c)| c.contents.iter().copied());
        loose.chain(revealed).filter(|b| state.inventory & (1 << b) == 0).collect()
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::super::model::*;
    use std::collections::BTreeMap;

    pub fn item(id: &str, name: &str) -> Item {
        Item { id: id.into(), name: name.into(), aliases: vec![], description: format!("{name}だ。") }
    }

    pub fn feature(id: &str, name: &str, kind: FeatureKind) -> Feature {
        Feature { id: id.into(), name: name.into(), aliases: vec![], description: format!("{name}がある。"), kind }
    }

    pub fn room(id: RoomId, name: &str, x: i32) -> Room {
        Room {
            id,
            name: name.into(),
            description: format!("{name}。"),
            position: (x, 0),
            exits: BTreeMap::new(),
            items: vec![],
            features: vec![],
        }
    }

    /// Rooms laid out west-to-east, each linked to its neighbour.
    pub fn corridor(names: &[&str]) -> Vec<Room> {
        let mut rooms: Vec<Room> =
            names.iter().enumerate().map(|(i, n)| room(i, n, i as i32)).collect();
        for i in 1..rooms.len() {
            rooms[i - 1].exits.insert(Direction::East, i);
            rooms[i].exits.insert(Direction::West, i - 1);
        }
        rooms
    }

    pub fn world(rooms: Vec<Room>, items: Vec<Item>, max_turns: u32) -> GameWorld {
        GameWorld {
            seed: 0,
            tone: Tone::Hardboiled,
            rooms,
            items: items.into_iter().map(|i| (i.id.clone(), i)).collect(),
            player: PlayerState { location: 0, inventory: vec![], turns_left: max_turns, turns_taken: 0 },
            max_turns,
            status: GameStatus::Playing,
            ambush: None,
        }
    }

    pub fn exit(required: &str) -> Feature {
        feature("door", "扉", FeatureKind::Exit { required_item: required.into() })
    }

    pub fn container(id: &str, name: &str, contents: &[&str], required: Option<&str>) -> Feature {
        feature(
            id,
            name,
            FeatureKind::Container {
                contents: contents.iter().map(|c| c.to_string()).collect(),
                required_item: required.map(Into::into),
                opened: false,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn loose_key_then_walk_to_exit() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].items.push("key".into());
        rooms[1].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        // take, move east, use
        assert_eq!(shortest_solution(&w), Some(3));
    }

    #[test]
    fn locked_container_needs_tool_from_other_room() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(container("safe", "金庫", &["key"], Some("memo")));
        rooms[0].features.push(exit("key"));
        rooms[1].items.push("memo".into());
        let w = world(rooms, vec![item("key", "鍵"), item("memo", "メモ")], 20);
        // east, take memo, west, use memo on safe, take key, use key
        assert_eq!(shortest_solution(&w), Some(6));
    }

    #[test]
    fn unlocked_container_costs_an_inspect() {
        let mut rooms = corridor(&["A"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[0].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(shortest_solution(&w), Some(3));
    }

    #[test]
    fn key_already_held() {
        let mut rooms = corridor(&["A"]);
        rooms[0].features.push(exit("key"));
        let mut w = world(rooms, vec![item("key", "鍵")], 20);
        w.player.inventory.push("key".into());
        assert_eq!(shortest_solution(&w), Some(1));
    }

    #[test]
    fn plan_for_loose_key() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].items.push("key".into());
        rooms[1].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(
            shortest_plan(&w),
            Some(vec![
                Step::Take { item: "key".into() },
                Step::Move { direction: Direction::East, to: 1 },
                Step::Escape { feature: "door".into(), key: "key".into() },
            ])
        );
    }

    #[test]
    fn plan_for_locked_container() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(container("safe", "金庫", &["key"], Some("memo")));
        rooms[0].features.push(exit("key"));
        rooms[1].items.push("memo".into());
        let w = world(rooms, vec![item("key", "鍵"), item("memo", "メモ")], 20);
        assert_eq!(
            shortest_plan(&w),
            Some(vec![
                Step::Move { direction: Direction::East, to: 1 },
                Step::Take { item: "memo".into() },
                Step::Move { direction: Direction::West, to: 0 },
                Step::Open { feature: "safe".into(), with: Some("memo".into()) },
                Step::Take { item: "key".into() },
                Step::Escape { feature: "door".into(), key: "key".into() },
            ])
        );
    }

    #[test]
    fn plan_for_unlocked_container() {
        let mut rooms = corridor(&["A"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[0].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(
            shortest_plan(&w).unwrap()[0],
            Step::Open { feature: "desk".into(), with: None }
        );
    }

    #[test]
    fn plan_length_matches_par_on_generated_worlds() {
        for seed in 0..100 {
            let w = crate::game::generator::generate(seed);
            let plan = shortest_plan(&w).expect("solvable");
            assert_eq!(Some(plan.len() as u32), shortest_solution(&w), "seed {seed}");
            assert!(matches!(plan.last(), Some(Step::Escape { .. })), "seed {seed}");
        }
    }

    /// Following the plan with the real engine escapes.
    #[test]
    fn plan_replays_through_engine() {
        use crate::game::engine::apply;
        for seed in 0..100 {
            let mut w = crate::game::generator::generate(seed);
            for step in shortest_plan(&w).unwrap() {
                apply(&mut w, &step.command());
            }
            assert_eq!(w.status, crate::game::model::GameStatus::Escaped, "seed {seed}");
        }
    }

    #[test]
    fn missing_key_is_unsolvable() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[1].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(shortest_solution(&w), None);
        assert_eq!(shortest_plan(&w), None);
    }

    #[test]
    fn key_locked_behind_itself_is_unsolvable() {
        let mut rooms = corridor(&["A"]);
        rooms[0].features.push(container("safe", "金庫", &["key"], Some("key")));
        rooms[0].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(shortest_solution(&w), None);
    }

    #[test]
    fn already_opened_container_contents_are_available() {
        let mut rooms = corridor(&["A"]);
        let mut safe = container("safe", "金庫", &["key"], Some("memo"));
        if let FeatureKind::Container { opened, .. } = &mut safe.kind {
            *opened = true;
        }
        rooms[0].features.push(safe);
        rooms[0].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵"), item("memo", "メモ")], 20);
        assert_eq!(shortest_solution(&w), Some(2));
    }
}
