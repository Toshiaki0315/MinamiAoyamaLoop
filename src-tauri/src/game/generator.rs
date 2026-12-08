//! Seeded world generator. Every run gets a different map, item placement and
//! puzzle chain, but the same seed always yields the same world.

use super::content::{self, FeatureTemplate, ItemTemplate};
use super::model::*;
use super::rng::SeededRng;
use super::solver::shortest_solution;
use std::collections::{BTreeMap, HashMap};

pub const MIN_ROOMS: usize = 5;
pub const MAX_ROOMS: usize = 6;
/// Spare turns the player always gets beyond the optimal solution...
pub const MIN_SLACK: u32 = 4;
/// ...plus up to this many more, chosen per run.
pub const EXTRA_SLACK: u32 = 3;

/// Generates a solvable world for `seed`. The turn limit is the optimal
/// solution plus some slack, so harder puzzle chains get more turns.
pub fn generate(seed: u64) -> GameWorld {
    let mut attempt: u64 = 0;
    loop {
        let (mut world, extra) = build(seed, attempt);
        if let Some(par) = shortest_solution(&world) {
            let ambush = if world.ambush.is_some() { AMBUSH_TURN_COST } else { 0 };
            world.max_turns = par + ambush + MIN_SLACK + extra;
            world.player.turns_left = world.max_turns;
            return world;
        }
        attempt += 1;
    }
}

/// A world without its turn limit, and the extra slack to grant.
fn build(seed: u64, attempt: u64) -> (GameWorld, u32) {
    let mut rng = SeededRng::new(seed ^ attempt.wrapping_mul(0xA24B_AED4_963E_E407));
    let room_count = rng.range(MIN_ROOMS, MAX_ROOMS + 1);
    let extra = rng.range(0, EXTRA_SLACK as usize + 1) as u32;
    let tone = *rng.choose(&Tone::ALL).expect("tones");
    let mut builder = WorldBuilder { rooms: layout_rooms(&mut rng, room_count), items: BTreeMap::new(), recipes: vec![] };
    builder.place_puzzle(&mut rng);
    builder.place_distractors(&mut rng);
    builder.place_trap(&mut rng);
    let ambush = place_ambush(&mut rng, builder.rooms.len());
    let stealth = place_stealth(&mut rng);
    let world = GameWorld {
        seed,
        tone,
        rooms: builder.rooms,
        items: builder.items,
        player: PlayerState { location: 0, inventory: vec![], turns_left: 0, turns_taken: 0 },
        max_turns: 0,
        status: GameStatus::Playing,
        ambush,
        recipes: builder.recipes,
        stealth,
    };
    (world, extra)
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

/// A quarter of the runs follow the stealth rule. Rolled last, so the rest
/// of each seed's world stays as it was before the rule existed.
fn place_stealth(rng: &mut SeededRng) -> Option<Stealth> {
    if !rng.chance(1, 4) {
        return None;
    }
    let template = rng.choose(content::STEALTH_WATCHERS).expect("stealth watchers");
    Some(Stealth { watcher: template.watcher.into(), cause: template.cause.into() })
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

fn item_described(template: &ItemTemplate, description: String) -> Item {
    Item { description, ..item(template) }
}

fn item(template: &ItemTemplate) -> Item {
    Item {
        id: template.id.into(),
        name: template.name.into(),
        aliases: template.aliases.iter().map(|a| a.to_string()).collect(),
        description: template.description.into(),
    }
}

fn container(template: &FeatureTemplate, contents: Vec<ItemId>, lock: Lock) -> Feature {
    feature(template, FeatureKind::Container { contents, lock, opened: false, ajar: false })
}

/// A dead end (a room with one way in, never the start) and the way into it
/// from its only neighbour.
struct DeadEnd {
    room: RoomId,
    neighbour: RoomId,
    direction: Direction,
}

fn dead_ends(rooms: &[Room]) -> Vec<DeadEnd> {
    rooms
        .iter()
        .skip(1)
        .filter(|r| r.exits.len() == 1)
        .filter_map(|r| r.exits.iter().next().map(|(&d, &n)| DeadEnd { room: r.id, neighbour: n, direction: d.opposite() }))
        .collect()
}

/// A random 4-digit code without zeros, so it can be spelled A=1 ... I=9.
fn random_code(rng: &mut SeededRng) -> String {
    (0..4).map(|_| char::from(b'0' + rng.range(1, 10) as u8)).collect()
}

struct WorldBuilder {
    rooms: Vec<Room>,
    items: BTreeMap<ItemId, Item>,
    recipes: Vec<Recipe>,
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

    /// The exit door (never in the start room) opens with a key that is
    /// always locked away, by a tool (maybe built from two parts) or by a
    /// code (spelled out in clues). Often a guard also blocks the dead end
    /// holding the exit or the key. Every run chains at least two puzzles.
    fn place_puzzle(&mut self, rng: &mut SeededRng) {
        let key = self.add_item(rng.choose(content::KEYS).expect("keys"));
        let dead_end = self.pick_dead_end(rng);
        let guarded = dead_end.as_ref().map(|d| d.room);
        let goal_is_exit = rng.chance(1, 2);
        let exit_room = match guarded {
            Some(room) if goal_is_exit => room,
            _ => rng.range(1, self.rooms.len()),
        };
        let exit = rng.choose(content::EXITS).expect("exits");
        self.rooms[exit_room].features.push(feature(exit, FeatureKind::Exit { required_item: key.clone() }));

        let key_room = match guarded {
            Some(room) if !goal_is_exit => room,
            _ => self.random_room(rng),
        };
        let alone = guarded.is_none();
        let lock = if rng.chance(1, 2) { self.code_lock(rng, alone) } else { self.tool_lock(rng, alone) };
        let (template, lock) = lock;
        self.rooms[key_room].features.push(container(template, vec![key], lock));

        if let Some(dead_end) = dead_end {
            self.place_guard(rng, &dead_end);
        }
    }

    fn pick_dead_end(&self, rng: &mut SeededRng) -> Option<DeadEnd> {
        let mut candidates = dead_ends(&self.rooms);
        if candidates.is_empty() || !rng.chance(2, 3) {
            return None;
        }
        let i = rng.range(0, candidates.len());
        Some(candidates.swap_remove(i))
    }

    /// A container opened by a tool, which is either lying around or (always
    /// when `needs_recipe`) built from two parts.
    fn tool_lock(&mut self, rng: &mut SeededRng, needs_recipe: bool) -> (&'static FeatureTemplate, Lock) {
        let craftable: Vec<_> =
            content::LOCK_PAIRS.iter().filter(|p| content::RECIPES.iter().any(|r| r.product == p.tool.id)).collect();
        let pair = if needs_recipe || rng.chance(1, 2) {
            *rng.choose(&craftable).expect("craftable pairs")
        } else {
            rng.choose(content::LOCK_PAIRS).expect("lock pairs")
        };
        let tool = self.add_item(&pair.tool);
        match content::RECIPES.iter().find(|r| r.product == tool) {
            Some(recipe) => {
                let parts = recipe.parts.each_ref().map(|part| self.add_item(part));
                self.recipes.push(Recipe::new(parts[0].clone(), parts[1].clone(), tool.clone()));
                for part in parts {
                    self.place_loose_or_hidden(rng, part, None);
                }
            }
            None => self.place_loose_or_hidden(rng, tool.clone(), None),
        }
        (&pair.container, Lock::item(tool))
    }

    /// A container opened by a random code, given away by two torn halves of
    /// a note or by a letter cipher. When `layered`, the first clue is itself
    /// locked away behind a tool.
    fn code_lock(&mut self, rng: &mut SeededRng, layered: bool) -> (&'static FeatureTemplate, Lock) {
        let code = random_code(rng);
        let clues: Vec<Item> = if rng.chance(1, 2) {
            let [left, right] = &content::FRAGMENTS;
            vec![
                item_described(left, format!("{}「{}‥」と書かれている。", left.description, &code[..2])),
                item_described(right, format!("{}「‥{}」と書かれている。", right.description, &code[2..])),
            ]
        } else {
            let spelled: Vec<String> = code.chars().map(|d| content::cipher_letter(d).to_string()).collect();
            let cipher = &content::CIPHER;
            vec![item_described(cipher, format!("「{}」と書かれ、隅に小さく「A=1」とある。", spelled.join("・")))]
        };
        let ids: Vec<ItemId> = clues.iter().map(|c| c.id.clone()).collect();
        for clue in clues {
            self.items.insert(clue.id.clone(), clue);
        }
        let mut loose = ids.clone();
        if layered {
            let first = loose.remove(0);
            let (template, lock) = self.tool_lock(rng, false);
            let room = self.random_room(rng);
            self.rooms[room].features.push(container(template, vec![first], lock));
        }
        for id in loose {
            self.place_loose_or_hidden(rng, id, None);
        }
        let template = rng.choose(content::CODE_LOCKS).expect("code locks");
        (template, Lock::Code { code, clues: ids })
    }

    /// A guard in front of the dead end, and its bait somewhere outside it.
    fn place_guard(&mut self, rng: &mut SeededRng, dead_end: &DeadEnd) {
        let template = rng.choose(content::GUARDS).expect("guards");
        let bait = self.add_item(&template.bait);
        let kind = FeatureKind::Guard {
            direction: dead_end.direction,
            wants: bait.clone(),
            cleared: false,
            cleared_text: template.cleared_text.into(),
        };
        self.rooms[dead_end.neighbour].features.push(feature(&template.feature, kind));
        self.place_loose_or_hidden(rng, bait, Some(dead_end.room));
    }

    /// Drops `item` on the floor or into a free plain container, in any room
    /// but `avoid`.
    fn place_loose_or_hidden(&mut self, rng: &mut SeededRng, item: ItemId, avoid: Option<RoomId>) {
        let rooms: Vec<RoomId> = (0..self.rooms.len()).filter(|&r| Some(r) != avoid).collect();
        let room = *rng.choose(&rooms).expect("more than one room");
        if self.has_free_plain_container() && rng.chance(1, 2) {
            let template = self.take_plain_container(rng);
            self.rooms[room].features.push(container(template, vec![item], Lock::None));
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
            self.place_loose_or_hidden(rng, id, None);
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
            // Recipe products only appear once their parts are combined.
            sorted.extend(w.recipes.iter().map(|r| r.product.as_str()));
            sorted.sort();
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
                    FeatureKind::Container { lock: Lock::Item { item }, .. } => Some(item),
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
            let spare = w.max_turns - par - ambush;
            assert!((MIN_SLACK..=MIN_SLACK + EXTRA_SLACK).contains(&spare), "seed {seed}: par {par} max {}", w.max_turns);
        }
    }

    /// The container holding the exit key.
    fn key_container(w: &GameWorld) -> &Feature {
        let FeatureKind::Exit { required_item: key } = &features(w).find(|f| matches!(f.kind, FeatureKind::Exit { .. })).unwrap().kind else {
            unreachable!()
        };
        features(w)
            .find(|f| matches!(&f.kind, FeatureKind::Container { contents, .. } if contents.contains(key)))
            .expect("the key is always hidden in a container")
    }

    fn guards(w: &GameWorld) -> Vec<(RoomId, &Feature)> {
        w.rooms
            .iter()
            .flat_map(|r| r.features.iter().map(move |f| (r.id, f)))
            .filter(|(_, f)| matches!(f.kind, FeatureKind::Guard { .. }))
            .collect()
    }

    fn has_code_lock(w: &GameWorld) -> bool {
        features(w).any(|f| matches!(f.kind, FeatureKind::Container { lock: Lock::Code { .. }, .. }))
    }

    #[test]
    fn the_key_is_always_behind_a_lock() {
        for seed in SEEDS {
            let w = generate(seed);
            let FeatureKind::Container { lock, .. } = &key_container(&w).kind else { unreachable!() };
            assert_ne!(*lock, Lock::None, "seed {seed}");
        }
    }

    #[test]
    fn every_world_chains_at_least_two_puzzles() {
        for seed in SEEDS {
            let w = generate(seed);
            let item_locks = features(&w)
                .filter(|f| matches!(f.kind, FeatureKind::Container { lock: Lock::Item { .. }, .. }))
                .count();
            let count = item_locks + guards(&w).len() + w.recipes.len() + usize::from(has_code_lock(&w));
            assert!(count >= 2, "seed {seed}: only {count} puzzle(s)");
        }
    }

    #[test]
    fn puzzle_kinds_vary_across_seeds() {
        let worlds: Vec<GameWorld> = SEEDS.map(generate).collect();
        let share = |pred: &dyn Fn(&GameWorld) -> bool| worlds.iter().filter(|w| pred(w)).count();
        let total = worlds.len();
        for (name, count) in [
            ("guard", share(&|w| !guards(w).is_empty())),
            ("recipe", share(&|w| !w.recipes.is_empty())),
            ("code lock", share(&|w| has_code_lock(w))),
        ] {
            assert!(count * 5 > total && count < total, "{name}: {count}/{total}");
        }
    }

    #[test]
    fn guards_block_a_dead_end_with_the_exit_or_the_key() {
        for seed in SEEDS {
            let w = generate(seed);
            for (room, guard) in guards(&w) {
                let FeatureKind::Guard { direction, wants, cleared, .. } = &guard.kind else { unreachable!() };
                assert!(!cleared);
                let behind = &w.rooms[w.rooms[room].exits[direction]];
                assert_eq!(behind.exits.len(), 1, "seed {seed}: the guarded room must be a dead end");
                let holds_goal = behind.features.iter().any(|f| {
                    matches!(f.kind, FeatureKind::Exit { .. }) || f.id == key_container(&w).id
                });
                assert!(holds_goal, "seed {seed}");
                let bait_behind = behind.items.contains(wants)
                    || behind.features.iter().any(|f| matches!(&f.kind, FeatureKind::Container { contents, .. } if contents.contains(wants)));
                assert!(!bait_behind, "seed {seed}: the bait is behind the guard");
            }
        }
    }

    #[test]
    fn code_clues_give_the_code_away() {
        for seed in SEEDS {
            let w = generate(seed);
            for f in features(&w) {
                let FeatureKind::Container { lock: Lock::Code { code, clues }, .. } = &f.kind else { continue };
                assert_eq!(code.len(), 4, "seed {seed}");
                assert!(!clues.is_empty(), "seed {seed}");
                let text: String = clues.iter().map(|c| w.items[c].description.clone()).collect();
                let spelled: String = code.chars().map(|d| content::cipher_letter(d).to_string()).collect::<Vec<_>>().join("・");
                let halves = text.contains(&code[..2]) && text.contains(&code[2..]);
                assert!(halves || text.contains(&spelled), "seed {seed}: {code} in {text}");
            }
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
    fn some_worlds_have_the_stealth_rule() {
        let stealthy: Vec<GameWorld> = SEEDS.map(generate).filter(|w| w.stealth.is_some()).collect();
        let total = SEEDS.count();
        assert!(stealthy.len() * 8 > total && stealthy.len() * 2 < total, "{}/{total}", stealthy.len());
        for w in &stealthy {
            let stealth = w.stealth.as_ref().unwrap();
            assert!(stealth.cause.contains(&stealth.watcher), "seed {}", w.seed);
        }
    }

    #[test]
    fn stealth_worlds_count_closing_in_their_par() {
        use crate::game::solver::{shortest_plan, Step};
        let closes = SEEDS
            .map(generate)
            .filter(|w| w.stealth.is_some())
            .filter(|w| shortest_plan(w).unwrap().iter().any(|s| matches!(s, Step::Close { .. })))
            .count();
        assert!(closes > 0, "no stealth seed ever needs to close anything");
    }

    #[test]
    fn puzzles_sometimes_need_a_tool() {
        let with_lock = SEEDS
            .filter(|&s| {
                features(&generate(s)).any(|f| {
                    matches!(f.kind, FeatureKind::Container { lock: Lock::Item { .. }, .. })
                })
            })
            .count();
        assert!(with_lock * 4 > SEEDS.count() && with_lock < SEEDS.count(), "{with_lock}");
    }

    #[test]
    fn tones_vary_across_seeds() {
        let tones: HashSet<_> = (0..50).map(|s| format!("{:?}", generate(s).tone)).collect();
        assert_eq!(tones.len(), Tone::ALL.len());
    }
}
