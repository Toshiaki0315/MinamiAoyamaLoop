//! The "nearby map" shown in the side panel: a small grid centred on the
//! player, revealing only rooms the player has visited or can see an exit to.

use crate::game::model::{Direction, GameWorld, RoomId};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

/// Cells on each side of the player (1 → a 3×3 grid).
pub const MAP_RADIUS: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CellKind {
    /// Nothing known here.
    Empty,
    /// A room seen through an exit but not visited yet.
    Unknown,
    Visited,
    Current,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MapCell {
    pub kind: CellKind,
    /// Room name, for visited and current rooms only.
    pub name: Option<String>,
    /// Exits drawn from this cell (visited and current rooms only).
    pub exits: Vec<Direction>,
}

/// The grid around the player, row by row from the north-west corner.
pub fn nearby_map(world: &GameWorld, visited: &BTreeSet<RoomId>) -> Vec<MapCell> {
    let by_position: HashMap<(i32, i32), RoomId> = world.rooms.iter().map(|r| (r.position, r.id)).collect();
    let (cx, cy) = world.current_room().position;
    let mut cells = Vec::new();
    for dy in -MAP_RADIUS..=MAP_RADIUS {
        for dx in -MAP_RADIUS..=MAP_RADIUS {
            let room = by_position.get(&(cx + dx, cy + dy)).copied();
            cells.push(cell(world, visited, room));
        }
    }
    cells
}

fn cell(world: &GameWorld, visited: &BTreeSet<RoomId>, room: Option<RoomId>) -> MapCell {
    let empty = MapCell { kind: CellKind::Empty, name: None, exits: Vec::new() };
    let Some(id) = room else { return empty };
    let kind = if id == world.player.location {
        CellKind::Current
    } else if visited.contains(&id) {
        CellKind::Visited
    } else if is_seen(world, visited, id) {
        return MapCell { kind: CellKind::Unknown, ..empty };
    } else {
        return empty;
    };
    let room = &world.rooms[id];
    MapCell { kind, name: Some(room.name.clone()), exits: room.exits.keys().copied().collect() }
}

/// True when a visited room has an exit leading to `id`.
fn is_seen(world: &GameWorld, visited: &BTreeSet<RoomId>, id: RoomId) -> bool {
    visited.iter().any(|v| world.rooms[*v].exits.values().any(|&to| to == id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::solver::fixtures::*;

    /// A(0,0) ─ B(1,0)        D(-1,0) sits next to A with no door.
    ///          │
    ///          C(1,1)
    fn l_shaped() -> GameWorld {
        let mut rooms = vec![room(0, "A", 0), room(1, "B", 1), room(2, "C", 1), room(3, "D", -1)];
        rooms[2].position = (1, 1);
        rooms[0].exits.insert(Direction::East, 1);
        rooms[1].exits.insert(Direction::West, 0);
        rooms[1].exits.insert(Direction::South, 2);
        rooms[2].exits.insert(Direction::North, 1);
        world(rooms, vec![], 10)
    }

    fn kinds(map: &[MapCell]) -> Vec<CellKind> {
        map.iter().map(|c| c.kind).collect()
    }

    use CellKind::{Current as C, Empty as E, Unknown as U, Visited as V};

    #[test]
    fn start_shows_current_room_and_rooms_behind_its_exits() {
        let w = l_shaped();
        let map = nearby_map(&w, &BTreeSet::from([0]));
        assert_eq!(map.len(), 9);
        // D is next door but there is no exit to it, so it stays hidden.
        assert_eq!(kinds(&map), [E, E, E, E, C, U, E, E, E]);
        assert_eq!(map[4].name.as_deref(), Some("A"));
        assert_eq!(map[4].exits, [Direction::East]);
        assert_eq!(map[5].name, None);
        assert!(map[5].exits.is_empty());
    }

    #[test]
    fn map_follows_the_player_and_remembers_visited_rooms() {
        let mut w = l_shaped();
        w.player.location = 1;
        let map = nearby_map(&w, &BTreeSet::from([0, 1]));
        assert_eq!(kinds(&map), [E, E, E, V, C, E, E, U, E]);
        assert_eq!(map[3].name.as_deref(), Some("A"));
        assert_eq!(map[3].exits, [Direction::East]);
        assert_eq!(map[4].exits, [Direction::South, Direction::West]);
    }

    #[test]
    fn rooms_outside_the_radius_are_not_shown() {
        let mut w = l_shaped();
        w.player.location = 2;
        let map = nearby_map(&w, &BTreeSet::from([0, 1, 2]));
        // A is at (-1, -1) relative to C: the north-west corner.
        assert_eq!(kinds(&map), [V, V, E, E, C, E, E, E, E]);
    }

    #[test]
    fn cells_serialize_for_the_gui() {
        let w = l_shaped();
        let map = nearby_map(&w, &BTreeSet::from([0]));
        let json = serde_json::to_value(&map[4]).unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "current", "name": "A", "exits": ["east"] }));
        assert_eq!(serde_json::to_value(&map[5]).unwrap()["kind"], "unknown");
    }
}
