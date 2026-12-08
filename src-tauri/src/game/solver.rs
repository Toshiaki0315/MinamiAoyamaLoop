//! Breadth-first solver that proves a generated world can be cleared and
//! measures the minimum number of turns needed ("par").

use super::command::{Action, Command};
use super::model::{Direction, FeatureId, FeatureKind, GameWorld, ItemId, Lock, RoomId};
use std::collections::{HashMap, HashSet, VecDeque};

/// One turn-consuming action of an optimal solution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Move { direction: Direction, to: RoomId },
    /// Inspect an unlocked container, or use `with` on a locked one.
    Open { feature: FeatureId, with: Option<ItemId> },
    /// Type `code` into a keypad lock.
    EnterCode { feature: FeatureId, code: String },
    Take { item: ItemId },
    /// Use `item` on `with` to make `product`.
    Combine { item: ItemId, with: ItemId, product: ItemId },
    /// Shut the container `feature` again (stealth seeds).
    Close { feature: FeatureId },
    /// Hand `item` to the guard `feature`.
    Give { feature: FeatureId, item: ItemId },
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
            Step::EnterCode { feature, code } => Command::new(Action::Enter).with_code(code).with_target(feature),
            Step::Take { item } => Command::new(Action::Take).with_target(item),
            Step::Combine { item, with, .. } => Command::new(Action::Use).with_item(item).with_target(with),
            Step::Close { feature } => Command::new(Action::Close).with_target(feature),
            Step::Give { feature, item } => Command::new(Action::Use).with_item(item).with_target(feature),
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

/// Bit sets over the [`Index`]: items held, containers opened / guards
/// cleared (`done`), items given away or combined (`used`), and containers
/// standing open right now (`ajar`, tracked only under the stealth rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    location: RoomId,
    inventory: u64,
    done: u64,
    used: u64,
    ajar: u64,
}

impl State {
    fn holds(&self, bit: usize) -> bool {
        self.inventory & (1 << bit) != 0
    }

    fn holds_all(&self, mask: u64) -> bool {
        self.inventory & mask == mask
    }

    fn is_done(&self, bit: usize) -> bool {
        self.done & (1 << bit) != 0
    }

    fn is_ajar(&self, container: usize) -> bool {
        self.ajar & (1 << container) != 0
    }

    /// Gives up the items in `mask` (handed over or combined).
    fn spend(self, mask: u64) -> State {
        State { inventory: self.inventory & !mask, used: self.used | mask, ..self }
    }
}

enum LockInfo {
    None,
    Item(usize),
    Code { code: String, clues: u64 },
}

struct ContainerInfo {
    room: RoomId,
    feature: FeatureId,
    contents: Vec<usize>,
    lock: LockInfo,
    initially_opened: bool,
}

struct GuardInfo {
    room: RoomId,
    feature: FeatureId,
    direction: Direction,
    wants: usize,
    initially_cleared: bool,
}

/// Bit indices for items, containers and guards so a state fits in a few
/// integers. Guards' `done` bits follow the containers'.
struct Index {
    items: Vec<ItemId>,
    containers: Vec<ContainerInfo>,
    guards: Vec<GuardInfo>,
    /// `(part, part, product)` bits for every recipe.
    recipes: Vec<(usize, usize, usize)>,
    /// `(room, required item bit, feature id)` for every exit.
    exits: Vec<(RoomId, usize, FeatureId)>,
    /// Leaving a room with a container standing open is fatal.
    stealth: bool,
}

impl Index {
    fn build(world: &GameWorld) -> Self {
        let items: Vec<ItemId> = world.items.keys().cloned().collect();
        let bit = |id: &ItemId| items.iter().position(|i| i == id);
        let mask = |ids: &[ItemId]| ids.iter().filter_map(bit).fold(0u64, |acc, b| acc | (1 << b));
        let mut index = Self { items: items.clone(), containers: vec![], guards: vec![], recipes: vec![], exits: vec![], stealth: world.stealth.is_some() };
        for room in &world.rooms {
            for feature in &room.features {
                match &feature.kind {
                    FeatureKind::Container { contents, lock, opened, .. } => {
                        let lock = match lock {
                            Lock::None => Some(LockInfo::None),
                            Lock::Item { item } => bit(item).map(LockInfo::Item),
                            Lock::Code { code, clues } => Some(LockInfo::Code { code: code.clone(), clues: mask(clues) }),
                        };
                        let Some(lock) = lock else { continue };
                        index.containers.push(ContainerInfo {
                            room: room.id,
                            feature: feature.id.clone(),
                            contents: contents.iter().filter_map(bit).collect(),
                            lock,
                            initially_opened: *opened,
                        });
                    }
                    FeatureKind::Guard { direction, wants, cleared, .. } => {
                        let Some(wants) = bit(wants) else { continue };
                        index.guards.push(GuardInfo {
                            room: room.id,
                            feature: feature.id.clone(),
                            direction: *direction,
                            wants,
                            initially_cleared: *cleared,
                        });
                    }
                    FeatureKind::Exit { required_item } => {
                        if let Some(b) = bit(required_item) {
                            index.exits.push((room.id, b, feature.id.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
        for recipe in &world.recipes {
            let [a, b] = &recipe.parts;
            if let (Some(a), Some(b), Some(p)) = (bit(a), bit(b), bit(&recipe.product)) {
                index.recipes.push((a, b, p));
            }
        }
        index
    }

    fn guard_bit(&self, guard: usize) -> usize {
        self.containers.len() + guard
    }

    fn initial_state(&self, world: &GameWorld) -> State {
        let inventory = world
            .player
            .inventory
            .iter()
            .filter_map(|id| self.items.iter().position(|i| i == id))
            .fold(0, |acc, b| acc | (1 << b));
        let opened = self.containers.iter().enumerate().filter(|(_, c)| c.initially_opened).map(|(i, _)| i);
        let cleared = self.guards.iter().enumerate().filter(|(_, g)| g.initially_cleared).map(|(i, _)| self.guard_bit(i));
        let done = opened.chain(cleared).fold(0, |acc, b| acc | (1 << b));
        State { location: world.player.location, inventory, done, used: 0, ajar: 0 }
    }

    fn escape_step(&self, state: State) -> Option<Step> {
        self.exits
            .iter()
            .find(|(room, key, _)| *room == state.location && state.holds(*key))
            .map(|(_, key, feature)| Step::Escape { feature: feature.clone(), key: self.items[*key].clone() })
    }

    fn successors(&self, world: &GameWorld, state: State) -> Vec<(State, Step)> {
        let mut next = self.moves(world, state);
        next.extend(self.openings(state));
        next.extend(self.closings(state));
        next.extend(self.gifts(state));
        next.extend(self.combinations(state));
        for b in self.takeable(world, state) {
            let step = Step::Take { item: self.items[b].clone() };
            next.push((State { inventory: state.inventory | (1 << b), ..state }, step));
        }
        next
    }

    fn moves(&self, world: &GameWorld, state: State) -> Vec<(State, Step)> {
        if self.leaving_is_fatal(state) {
            return Vec::new();
        }
        world.rooms[state.location]
            .exits
            .iter()
            .filter(|(direction, _)| !self.blocked(state, **direction))
            .map(|(&direction, &to)| (State { location: to, ..state }, Step::Move { direction, to }))
            .collect()
    }

    /// Under the stealth rule, walking out with something open here is fatal.
    fn leaving_is_fatal(&self, state: State) -> bool {
        self.stealth && self.containers.iter().enumerate().any(|(i, c)| c.room == state.location && state.is_ajar(i))
    }

    fn blocked(&self, state: State, direction: Direction) -> bool {
        self.guards.iter().enumerate().any(|(i, g)| {
            g.room == state.location && g.direction == direction && !state.is_done(self.guard_bit(i))
        })
    }

    fn openings(&self, state: State) -> Vec<(State, Step)> {
        let mut next = Vec::new();
        for (i, c) in self.containers.iter().enumerate() {
            if c.room != state.location || state.is_done(i) {
                continue;
            }
            let feature = c.feature.clone();
            let step = match &c.lock {
                LockInfo::None => Step::Open { feature, with: None },
                LockInfo::Item(b) if state.holds(*b) => Step::Open { feature, with: Some(self.items[*b].clone()) },
                LockInfo::Code { code, clues } if state.holds_all(*clues) => Step::EnterCode { feature, code: code.clone() },
                _ => continue,
            };
            let ajar = if self.stealth { state.ajar | (1 << i) } else { state.ajar };
            next.push((State { done: state.done | (1 << i), ajar, ..state }, step));
        }
        next
    }

    fn closings(&self, state: State) -> Vec<(State, Step)> {
        self.containers
            .iter()
            .enumerate()
            .filter(|(i, c)| c.room == state.location && state.is_ajar(*i))
            .map(|(i, c)| (State { ajar: state.ajar & !(1 << i), ..state }, Step::Close { feature: c.feature.clone() }))
            .collect()
    }

    fn gifts(&self, state: State) -> Vec<(State, Step)> {
        let mut next = Vec::new();
        for (i, g) in self.guards.iter().enumerate() {
            let bit = self.guard_bit(i);
            if g.room != state.location || state.is_done(bit) || !state.holds(g.wants) {
                continue;
            }
            let after = State { done: state.done | (1 << bit), ..state }.spend(1 << g.wants);
            next.push((after, Step::Give { feature: g.feature.clone(), item: self.items[g.wants].clone() }));
        }
        next
    }

    fn combinations(&self, state: State) -> Vec<(State, Step)> {
        let mut next = Vec::new();
        for &(a, b, product) in &self.recipes {
            if !state.holds(a) || !state.holds(b) {
                continue;
            }
            let mut after = state.spend((1 << a) | (1 << b));
            after.inventory |= 1 << product;
            let step = Step::Combine {
                item: self.items[a].clone(),
                with: self.items[b].clone(),
                product: self.items[product].clone(),
            };
            next.push((after, step));
        }
        next
    }

    fn takeable(&self, world: &GameWorld, state: State) -> Vec<usize> {
        let room = &world.rooms[state.location];
        let loose = room.items.iter().filter_map(|id| self.items.iter().position(|i| i == id));
        let revealed = self
            .containers
            .iter()
            .enumerate()
            .filter(|(i, c)| c.room == state.location && state.is_done(*i))
            .flat_map(|(_, c)| c.contents.iter().copied());
        let gone = state.inventory | state.used;
        loose.chain(revealed).filter(|b| gone & (1 << b) == 0).collect()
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
            recipes: vec![],
            stealth: None,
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
                lock: required.map_or(Lock::None, Lock::item),
                opened: false,
                ajar: false,
            },
        )
    }

    /// A container opened by entering `code`; `clues` give the code away.
    pub fn code_lock(id: &str, name: &str, contents: &[&str], code: &str, clues: &[&str]) -> Feature {
        feature(
            id,
            name,
            FeatureKind::Container {
                contents: contents.iter().map(|c| c.to_string()).collect(),
                lock: Lock::Code { code: code.into(), clues: clues.iter().map(|c| c.to_string()).collect() },
                opened: false,
                ajar: false,
            },
        )
    }

    /// Someone blocking the way `direction` until given `wants`.
    pub fn guard(id: &str, name: &str, direction: Direction, wants: &str) -> Feature {
        let kind = FeatureKind::Guard {
            direction,
            wants: wants.into(),
            cleared: false,
            cleared_text: format!("{name}は道を空けた。"),
        };
        feature(id, name, kind)
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::game::model::Recipe;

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
    fn a_guard_must_be_given_its_item_before_passing() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(guard("dog", "番犬", Direction::East, "sausage"));
        rooms[0].items.push("sausage".into());
        rooms[0].items.push("key".into());
        rooms[1].features.push(exit("key"));
        let w = world(rooms, vec![item("key", "鍵"), item("sausage", "ソーセージ")], 20);
        let plan = shortest_plan(&w).expect("solvable");
        assert_eq!(plan.len(), 5);
        let give = plan.iter().position(|s| *s == Step::Give { feature: "dog".into(), item: "sausage".into() });
        let walk = plan.iter().position(|s| matches!(s, Step::Move { .. }));
        assert!(give.unwrap() < walk.unwrap());
    }

    #[test]
    fn a_guard_without_its_item_blocks_the_escape() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(guard("dog", "番犬", Direction::East, "sausage"));
        rooms[0].items.push("key".into());
        rooms[1].features.push(exit("key"));
        rooms[1].items.push("sausage".into());
        let w = world(rooms, vec![item("key", "鍵"), item("sausage", "ソーセージ")], 20);
        assert_eq!(shortest_plan(&w), None);
    }

    #[test]
    fn parts_must_be_combined_into_the_tool() {
        let mut rooms = corridor(&["A"]);
        rooms[0].items.extend(["battery".into(), "deadlight".into()]);
        rooms[0].features.push(container("underfloor", "床下", &["key"], Some("flashlight")));
        rooms[0].features.push(exit("key"));
        let items = ["key", "battery", "deadlight", "flashlight"].map(|i| item(i, i)).to_vec();
        let mut w = world(rooms, items, 20);
        w.recipes.push(Recipe::new("battery", "deadlight", "flashlight"));
        let plan = shortest_plan(&w).expect("solvable");
        // take, take, combine, open, take key, escape
        assert_eq!(plan.len(), 6);
        assert!(plan.iter().any(|s| matches!(s, Step::Combine { product, .. } if product == "flashlight")));
    }

    #[test]
    fn a_code_lock_needs_its_clues_read_first() {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(code_lock("safe", "金庫", &["key"], "2985", &["cipher"]));
        rooms[0].features.push(exit("key"));
        rooms[1].items.push("cipher".into());
        let w = world(rooms, vec![item("key", "鍵"), item("cipher", "暗号メモ")], 20);
        assert_eq!(
            shortest_plan(&w),
            Some(vec![
                Step::Move { direction: Direction::East, to: 1 },
                Step::Take { item: "cipher".into() },
                Step::Move { direction: Direction::West, to: 0 },
                Step::EnterCode { feature: "safe".into(), code: "2985".into() },
                Step::Take { item: "key".into() },
                Step::Escape { feature: "door".into(), key: "key".into() },
            ])
        );
    }

    #[test]
    fn new_steps_map_to_engine_commands() {
        let give = Step::Give { feature: "dog".into(), item: "sausage".into() };
        assert_eq!(give.command(), Command::new(Action::Use).with_item("sausage").with_target("dog"));
        let combine = Step::Combine { item: "battery".into(), with: "deadlight".into(), product: "flashlight".into() };
        assert_eq!(combine.command(), Command::new(Action::Use).with_item("battery").with_target("deadlight"));
        let enter = Step::EnterCode { feature: "safe".into(), code: "2985".into() };
        assert_eq!(enter.command(), Command::new(Action::Enter).with_code("2985").with_target("safe"));
    }

    fn stealthy(mut w: GameWorld) -> GameWorld {
        w.stealth = Some(crate::game::model::Stealth { watcher: "警備員".into(), cause: "捕まった。".into() });
        w
    }

    /// A: desk holding the key. B: the exit.
    fn desk_then_exit() -> GameWorld {
        let mut rooms = corridor(&["A", "B"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[1].features.push(exit("key"));
        world(rooms, vec![item("key", "鍵")], 20)
    }

    #[test]
    fn stealth_plans_close_what_they_open_before_leaving() {
        assert_eq!(shortest_solution(&desk_then_exit()), Some(4));
        let plan = shortest_plan(&stealthy(desk_then_exit())).expect("solvable");
        assert_eq!(plan.len(), 5);
        let close = plan.iter().position(|s| *s == Step::Close { feature: "desk".into() }).expect("closes the desk");
        let walk = plan.iter().position(|s| matches!(s, Step::Move { .. })).unwrap();
        assert!(close < walk, "{plan:?}");
    }

    #[test]
    fn stealth_needs_no_close_in_the_exit_room() {
        let mut rooms = corridor(&["A"]);
        rooms[0].features.push(container("desk", "机", &["key"], None));
        rooms[0].features.push(exit("key"));
        let w = stealthy(world(rooms, vec![item("key", "鍵")], 20));
        assert_eq!(shortest_solution(&w), Some(3));
    }

    #[test]
    fn close_steps_map_to_engine_commands() {
        let close = Step::Close { feature: "desk".into() };
        assert_eq!(close.command(), Command::new(Action::Close).with_target("desk"));
    }

    #[test]
    fn stealth_plans_replay_through_the_engine() {
        use crate::game::engine::apply;
        let mut w = stealthy(desk_then_exit());
        for step in shortest_plan(&w).unwrap() {
            apply(&mut w, &step.command());
        }
        assert_eq!(w.status, crate::game::model::GameStatus::Escaped);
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
