//! Seeded world generator. Every run gets a different map, item placement and
//! puzzle chain, but the same seed always yields the same world.

use super::content::{self, FeatureTemplate, ItemTemplate};
use super::model::*;
use super::rng::SeededRng;
use super::solver::shortest_solution;
use std::collections::{BTreeMap, HashMap};

pub const MIN_ROOMS: usize = 5;
pub const MAX_ROOMS: usize = 6;
pub const MIN_TURNS: u32 = 15;
pub const MAX_TURNS: u32 = 20;
/// Spare turns the player gets beyond the optimal solution.
pub const MIN_SLACK: u32 = 4;

/// Generates a solvable world for `seed`.
pub fn generate(seed: u64) -> GameWorld {
    let mut attempt: u64 = 0;
    loop {
        let world = build(seed, attempt);
        if is_fair(&world) {
            return world;
        }
        attempt += 1;
    }
}

fn is_fair(world: &GameWorld) -> bool {
    let ambush = if world.ambush.is_some() { AMBUSH_TURN_COST } else { 0 };
    shortest_solution(world).is_some_and(|par| par + ambush + MIN_SLACK <= world.max_turns)
}

fn build(seed: u64, attempt: u64) -> GameWorld {
    let mut rng = SeededRng::new(seed ^ attempt.wrapping_mul(0xA24B_AED4_963E_E407));
    let room_count = rng.range(MIN_ROOMS, MAX_ROOMS + 1);
    let max_turns = rng.range(MIN_TURNS as usize, MAX_TURNS as usize + 1) as u32;
    let tone = *rng.choose(&Tone::ALL).expect("tones");
    let mut builder = WorldBuilder { rooms: layout_rooms(&mut rng, room_count), items: BTreeMap::new() };
    builder.place_puzzle(&mut rng);
    builder.place_distractors(&mut rng);
    builder.place_trap(&mut rng);
    let ambush = place_ambush(&mut rng, builder.rooms.len());
    GameWorld {
        seed,
        tone,
        rooms: builder.rooms,
        items: builder.items,
        player: PlayerState { location: 0, inventory: vec![], turns_left: max_turns, turns_taken: 0 },
        max_turns,
        status: GameStatus::Playing,
        ambush,
    }
}

/// Half of the runs get one ambush, never in the starting room.
fn place_ambush(rng: &mut SeededRng, room_count: usize) -> Option<Ambush> {
    if rng.range(0, 2) == 0 {
        return None;
    }
    let template = rng.choose(content::AMBUSHES).expect("ambushes");
    Some(Ambush {
        room: rng.range(1, room_count),
        threat: template.threat.into(),
        text: template.text.into(),
        triggered: false,
    })
}

/// Places rooms on a grid by growing a random tree, then adds a few extra
/// links between neighbours so the map can loop.
fn layout_rooms(rng: &mut SeededRng, count: usize) -> Vec<Room> {
    let mut templates: Vec<_> = content::ROOMS.iter().collect();
    rng.shuffle(&mut templates);
    let mut rooms: Vec<Room> = Vec::with_capacity(count);
    let mut occupied: HashMap<(i32, i32), RoomId> = HashMap::new();
    for (id, template) in templates.into_iter().take(count).enumerate() {
        let (position, parent) = choose_position(rng, &rooms, &occupied);
        rooms.push(new_room(id, template, position));
        occupied.insert(position, id);
        if let Some((parent, dir)) = parent {
            link(&mut rooms, parent, id, dir);
        }
    }
    add_loops(rng, &mut rooms, &occupied);
    rooms
}

fn choose_position(
    rng: &mut SeededRng,
    rooms: &[Room],
    occupied: &HashMap<(i32, i32), RoomId>,
) -> ((i32, i32), Option<(RoomId, Direction)>) {
    if rooms.is_empty() {
        return ((0, 0), None);
    }
    let mut candidates = Vec::new();
    for room in rooms {
        for dir in Direction::ALL {
            let pos = offset(room.position, dir);
            if !occupied.contains_key(&pos) {
                candidates.push((pos, (room.id, dir)));
            }
        }
    }
    let &(pos, parent) = rng.choose(&candidates).expect("grid always has free cells");
    (pos, Some(parent))
}

fn add_loops(rng: &mut SeededRng, rooms: &mut [Room], occupied: &HashMap<(i32, i32), RoomId>) {
    for id in 0..rooms.len() {
        for dir in [Direction::East, Direction::South] {
            let Some(&other) = occupied.get(&offset(rooms[id].position, dir)) else { continue };
            if !rooms[id].exits.contains_key(&dir) && rng.chance(1, 3) {
                link(rooms, id, other, dir);
            }
        }
    }
}

fn offset((x, y): (i32, i32), dir: Direction) -> (i32, i32) {
    let (dx, dy) = dir.delta();
    (x + dx, y + dy)
}

fn link(rooms: &mut [Room], from: RoomId, to: RoomId, dir: Direction) {
    rooms[from].exits.insert(dir, to);
    rooms[to].exits.insert(dir.opposite(), from);
}

fn new_room(id: RoomId, template: &content::RoomTemplate, position: (i32, i32)) -> Room {
    Room {
        id,
        name: template.name.into(),
        description: template.description.into(),
        position,
        exits: BTreeMap::new(),
        items: vec![],
        features: vec![feature(&template.scenery, FeatureKind::Scenery)],
    }
}

fn feature(template: &FeatureTemplate, kind: FeatureKind) -> Feature {
    Feature {
        id: template.id.into(),
        name: template.name.into(),
        aliases: template.aliases.iter().map(|a| a.to_string()).collect(),
        description: template.description.into(),
        kind,
    }
}

fn item(template: &ItemTemplate) -> Item {
    Item {
        id: template.id.into(),
        name: template.name.into(),
        aliases: template.aliases.iter().map(|a| a.to_string()).collect(),
        description: template.description.into(),
    }
}

fn container(template: &FeatureTemplate, contents: Vec<ItemId>, required: Option<ItemId>) -> Feature {
    feature(template, FeatureKind::Container { contents, required_item: required, opened: false })
}

struct WorldBuilder {
    rooms: Vec<Room>,
    items: BTreeMap<ItemId, Item>,
}

impl WorldBuilder {
    fn random_room(&self, rng: &mut SeededRng) -> RoomId {
        rng.range(0, self.rooms.len())
    }

    fn add_item(&mut self, template: &ItemTemplate) -> ItemId {
        let item = item(template);
        let id = item.id.clone();
        self.items.insert(id.clone(), item);
        id
    }

    /// Exit door (never in the start room) opened by a key, which hides in a
    /// container that may itself be locked by a tool.
    fn place_puzzle(&mut self, rng: &mut SeededRng) {
        let exit_room = rng.range(1, self.rooms.len());
        let key = self.add_item(rng.choose(content::KEYS).expect("keys"));
        let exit = rng.choose(content::EXITS).expect("exits");
        self.rooms[exit_room]
            .features
            .push(feature(exit, FeatureKind::Exit { required_item: key.clone() }));

        let key_room = self.random_room(rng);
        if !rng.chance(2, 3) {
            let template = self.take_plain_container(rng);
            self.rooms[key_room].features.push(container(template, vec![key], None));
            return;
        }
        let pair = rng.choose(content::LOCK_PAIRS).expect("lock pairs");
        let tool = self.add_item(&pair.tool);
        self.rooms[key_room].features.push(container(&pair.container, vec![key], Some(tool.clone())));
        self.place_loose_or_hidden(rng, tool);
    }

    fn place_loose_or_hidden(&mut self, rng: &mut SeededRng, item: ItemId) {
        let room = self.random_room(rng);
        let free_container = self.has_free_plain_container();
        if free_container && rng.chance(1, 2) {
            let template = self.take_plain_container(rng);
            self.rooms[room].features.push(container(template, vec![item], None));
            return;
        }
        self.rooms[room].items.push(item);
    }

    fn place_distractors(&mut self, rng: &mut SeededRng) {
        let count = rng.range(1, 3);
        let mut pool: Vec<_> = content::DISTRACTORS.iter().collect();
        rng.shuffle(&mut pool);
        for template in pool.into_iter().take(count) {
            let id = self.add_item(template);
            self.place_loose_or_hidden(rng, id);
        }
    }

    fn place_trap(&mut self, rng: &mut SeededRng) {
        let trap = rng.choose(content::TRAPS).expect("traps");
        let room = self.random_room(rng);
        let kind = FeatureKind::Trap { cause: trap.cause.into() };
        self.rooms[room].features.push(feature(&trap.feature, kind));
    }

    fn used_feature(&self, id: &str) -> bool {
        self.rooms.iter().flat_map(|r| &r.features).any(|f| f.id == id)
    }

    fn has_free_plain_container(&self) -> bool {
        content::PLAIN_CONTAINERS.iter().any(|c| !self.used_feature(c.id))
    }

    fn take_plain_container(&self, rng: &mut SeededRng) -> &'static FeatureTemplate {
        let free: Vec<_> =
            content::PLAIN_CONTAINERS.iter().filter(|c| !self.used_feature(c.id)).collect();
        rng.choose(&free).expect("a free plain container")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    const SEEDS: std::ops::Range<u64> = 0..300;

    fn reachable_rooms(world: &GameWorld) -> usize {
        let mut seen = HashSet::from([0usize]);
        let mut queue = VecDeque::from([0usize]);
        while let Some(r) = queue.pop_front() {
            for &to in world.rooms[r].exits.values() {
                if seen.insert(to) {
                    queue.push_back(to);
                }
            }
        }
        seen.len()
    }

    fn features(world: &GameWorld) -> impl Iterator<Item = &Feature> {
        world.rooms.iter().flat_map(|r| r.features.iter())
    }

    #[test]
    fn same_seed_same_world() {
        assert_eq!(generate(1234), generate(1234));
    }

    #[test]
    fn different_seeds_vary() {
        let worlds: HashSet<String> =
            (0..20).map(|s| format!("{:?}", generate(s).rooms)).collect();
        assert!(worlds.len() > 15);
    }

    #[test]
    fn sizes_and_initial_state_are_within_spec() {
        for seed in SEEDS {
            let w = generate(seed);
            assert!((MIN_ROOMS..=MAX_ROOMS).contains(&w.rooms.len()), "seed {seed}");
            assert!((MIN_TURNS..=MAX_TURNS).contains(&w.max_turns), "seed {seed}");
            assert_eq!(w.seed, seed);
            assert_eq!(w.player.location, 0);
            assert_eq!(w.player.turns_left, w.max_turns);
            assert_eq!(w.player.turns_taken, 0);
            assert!(w.player.inventory.is_empty());
            assert_eq!(w.status, GameStatus::Playing);
        }
    }

    #[test]
    fn map_is_connected_with_consistent_exits() {
        for seed in SEEDS {
            let w = generate(seed);
            assert_eq!(reachable_rooms(&w), w.rooms.len(), "seed {seed}");
            let positions: HashSet<_> = w.rooms.iter().map(|r| r.position).collect();
            assert_eq!(positions.len(), w.rooms.len(), "overlapping rooms, seed {seed}");
            for (i, room) in w.rooms.iter().enumerate() {
                assert_eq!(room.id, i);
                for (&dir, &to) in &room.exits {
                    assert_eq!(w.rooms[to].exits.get(&dir.opposite()), Some(&i), "seed {seed}");
                    let (dx, dy) = dir.delta();
                    let expected = (room.position.0 + dx, room.position.1 + dy);
                    assert_eq!(w.rooms[to].position, expected, "seed {seed}");
                }
            }
        }
    }

    #[test]
    fn has_exactly_one_exit_and_one_trap() {
        for seed in SEEDS {
            let w = generate(seed);
            let exits = features(&w).filter(|f| matches!(f.kind, FeatureKind::Exit { .. })).count();
            let traps = features(&w).filter(|f| matches!(f.kind, FeatureKind::Trap { .. })).count();
            assert_eq!((exits, traps), (1, 1), "seed {seed}");
        }
    }

    #[test]
    fn exit_is_not_in_start_room() {
        for seed in SEEDS {
            let w = generate(seed);
            let has_exit = w.rooms[0].features.iter().any(|f| matches!(f.kind, FeatureKind::Exit { .. }));
            assert!(!has_exit, "seed {seed}");
        }
    }

    #[test]
    fn every_item_is_placed_exactly_once() {
        for seed in SEEDS {
            let w = generate(seed);
            let mut placed: Vec<&str> = w.rooms.iter().flat_map(|r| r.items.iter().map(String::as_str)).collect();
            for f in features(&w) {
                if let FeatureKind::Container { contents, .. } = &f.kind {
                    placed.extend(contents.iter().map(String::as_str));
                }
            }
            let mut sorted = placed.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), placed.len(), "duplicate placement, seed {seed}");
            let known: Vec<&str> = w.items.keys().map(String::as_str).collect();
            assert_eq!(sorted, known, "seed {seed}");
        }
    }

    #[test]
    fn required_items_exist() {
        for seed in SEEDS {
            let w = generate(seed);
            for f in features(&w) {
                let required = match &f.kind {
                    FeatureKind::Exit { required_item } => Some(required_item),
                    FeatureKind::Container { required_item, .. } => required_item.as_ref(),
                    _ => None,
                };
                if let Some(id) = required {
                    assert!(w.items.contains_key(id), "seed {seed}: {id}");
                }
            }
        }
    }

    #[test]
    fn feature_ids_are_unique() {
        for seed in SEEDS {
            let w = generate(seed);
            let ids: Vec<_> = features(&w).map(|f| f.id.as_str()).collect();
            let unique: HashSet<_> = ids.iter().collect();
            assert_eq!(ids.len(), unique.len(), "seed {seed}");
        }
    }

    #[test]
    fn every_world_is_solvable_within_turn_limit() {
        for seed in SEEDS {
            let w = generate(seed);
            let par = shortest_solution(&w).unwrap_or_else(|| panic!("unsolvable seed {seed}"));
            let ambush = if w.ambush.is_some() { AMBUSH_TURN_COST } else { 0 };
            assert!(par + ambush + MIN_SLACK <= w.max_turns, "seed {seed}: par {par} max {}", w.max_turns);
        }
    }

    #[test]
    fn some_worlds_have_an_ambush_away_from_the_start() {
        let ambushes: Vec<Ambush> = SEEDS.filter_map(|s| generate(s).ambush).collect();
        assert!(!ambushes.is_empty(), "no ambush in any seed");
        assert!(ambushes.len() < SEEDS.count(), "every seed has an ambush");
        for ambush in &ambushes {
            assert_ne!(ambush.room, 0, "ambush in the starting room");
            assert!(!ambush.triggered);
            assert!(ambush.text.contains(&ambush.threat));
        }
    }

    #[test]
    fn puzzles_sometimes_need_a_tool() {
        let with_lock = SEEDS
            .filter(|&s| {
                features(&generate(s)).any(|f| {
                    matches!(f.kind, FeatureKind::Container { required_item: Some(_), .. })
                })
            })
            .count();
        assert!(with_lock > 100 && with_lock < 300, "{with_lock}");
    }

    #[test]
    fn tones_vary_across_seeds() {
        let tones: HashSet<_> = (0..50).map(|s| format!("{:?}", generate(s).tone)).collect();
        assert_eq!(tones.len(), Tone::ALL.len());
    }
}
