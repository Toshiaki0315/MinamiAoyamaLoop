//! Breadth-first solver that proves a generated world can be cleared and
//! measures the minimum number of turns needed ("par").

use super::model::{FeatureKind, GameWorld, ItemId, RoomId};
use std::collections::{HashSet, VecDeque};

/// Minimum number of turn-consuming actions needed to escape, or `None` if
/// the world cannot be cleared.
pub fn shortest_solution(world: &GameWorld) -> Option<u32> {
    let index = Index::build(world);
    let start = index.initial_state(world);
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([(start, 0u32)]);
    while let Some((state, cost)) = queue.pop_front() {
        if index.can_escape(state) {
            return Some(cost + 1);
        }
        for next in index.successors(world, state) {
            if seen.insert(next) {
                queue.push_back((next, cost + 1));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    location: RoomId,
    inventory: u64,
    opened: u64,
}

struct ContainerInfo {
    room: RoomId,
    contents: Vec<usize>,
    required: Option<usize>,
    initially_opened: bool,
}

/// Bit indices for items and containers so a state fits in a few integers.
struct Index {
    items: Vec<ItemId>,
    containers: Vec<ContainerInfo>,
    /// `(room, required item bit)` for every exit.
    exits: Vec<(RoomId, usize)>,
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
                            contents: contents.iter().filter_map(bit).collect(),
                            required: required_item.as_ref().and_then(bit),
                            initially_opened: *opened,
                        });
                    }
                    FeatureKind::Exit { required_item } => {
                        if let Some(b) = bit(required_item) {
                            exits.push((room.id, b));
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

    fn can_escape(&self, state: State) -> bool {
        self.exits
            .iter()
            .any(|(room, key)| *room == state.location && state.inventory & (1 << key) != 0)
    }

    fn successors(&self, world: &GameWorld, state: State) -> Vec<State> {
        let mut next = Vec::new();
        let room = &world.rooms[state.location];
        next.extend(room.exits.values().map(|&to| State { location: to, ..state }));
        next.extend(self.openable(state).map(|i| State { opened: state.opened | (1 << i), ..state }));
        next.extend(
            self.takeable(world, state).into_iter().map(|b| State { inventory: state.inventory | (1 << b), ..state }),
        );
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
    fn missing_key_is_unsolvable() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[1].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵")], 20);
        assert_eq!(shortest_solution(&w), None);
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
