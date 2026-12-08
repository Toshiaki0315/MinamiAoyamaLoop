//! World data structures: rooms, items, features, player state.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type RoomId = usize;
pub type ItemId = String;
pub type FeatureId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    pub const ALL: [Direction; 4] =
        [Direction::North, Direction::East, Direction::South, Direction::West];

    pub fn opposite(self) -> Direction {
        match self {
            Direction::North => Direction::South,
            Direction::East => Direction::West,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
        }
    }

    /// Grid offset `(dx, dy)`; north is negative y.
    pub fn delta(self) -> (i32, i32) {
        match self {
            Direction::North => (0, -1),
            Direction::East => (1, 0),
            Direction::South => (0, 1),
            Direction::West => (-1, 0),
        }
    }

    /// Stable English key used in commands ("north").
    pub fn key(self) -> &'static str {
        match self {
            Direction::North => "north",
            Direction::East => "east",
            Direction::South => "south",
            Direction::West => "west",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Direction::North => "北",
            Direction::East => "東",
            Direction::South => "南",
            Direction::West => "西",
        }
    }

    /// Parses English or Japanese direction words ("north", "n", "北", "きた").
    pub fn parse(text: &str) -> Option<Direction> {
        match normalize(text).as_str() {
            "north" | "n" | "北" | "きた" => Some(Direction::North),
            "east" | "e" | "東" | "ひがし" => Some(Direction::East),
            "south" | "s" | "南" | "みなみ" => Some(Direction::South),
            "west" | "w" | "西" | "にし" => Some(Direction::West),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
}

/// What it takes to open a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Lock {
    /// Opens when inspected.
    None,
    /// Opens when `item` is used on it.
    Item { item: ItemId },
    /// Opens when `code` is entered. `clues` are the items that give it away;
    /// the solver insists on reading them, the engine only checks the code.
    Code { code: String, clues: Vec<ItemId> },
}

impl Lock {
    pub fn item(id: impl Into<ItemId>) -> Lock {
        Lock::Item { item: id.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FeatureKind {
    /// Holds items until opened. `opened` stays true once the contents are
    /// out; `ajar` is whether it stands open right now (closing clears it).
    Container { contents: Vec<ItemId>, lock: Lock, opened: bool, ajar: bool },
    /// Someone (a watchdog, a receptionist...) blocking the way `direction`
    /// until given `wants`, which they keep.
    Guard { direction: Direction, wants: ItemId, cleared: bool, cleared_text: String },
    /// The way out. Using `required_item` on it wins the game.
    Exit { required_item: ItemId },
    /// Touching it ends the game.
    Trap { cause: String },
    /// Pure flavour.
    Scenery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Feature {
    pub id: FeatureId,
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub kind: FeatureKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Room {
    pub id: RoomId,
    pub name: String,
    pub description: String,
    pub position: (i32, i32),
    pub exits: BTreeMap<Direction, RoomId>,
    pub items: Vec<ItemId>,
    pub features: Vec<Feature>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlayerState {
    pub location: RoomId,
    pub inventory: Vec<ItemId>,
    pub turns_left: u32,
    pub turns_taken: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GameStatus {
    Playing,
    Escaped,
    Dead { cause: String },
    OutOfTurns,
}

impl GameStatus {
    pub fn is_over(&self) -> bool {
        !matches!(self, GameStatus::Playing)
    }
}

/// Narrative flavour, chosen per run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Hardboiled,
    SciFi,
    Comedy,
    Horror,
    /// 1980s PC-magazine parody: urbane, surreal, B-movie sci-fi.
    Parody,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Hardboiled, Tone::SciFi, Tone::Comedy, Tone::Horror, Tone::Parody];

    pub fn label(self) -> &'static str {
        match self {
            Tone::Hardboiled => "ハードボイルド",
            Tone::SciFi => "SF",
            Tone::Comedy => "コメディ",
            Tone::Horror => "ホラー",
            Tone::Parody => "80年代パロディ",
        }
    }

    pub fn style_instructions(self) -> &'static str {
        match self {
            Tone::Hardboiled => "乾いた一人称のハードボイルド探偵小説の文体で、短く切れのある文を使う。",
            Tone::SciFi => "近未来SFの文体で、ネオンや電子機器の比喩を交える。",
            Tone::Comedy => "軽妙なコメディ調で、少しとぼけたツッコミを入れる。",
            Tone::Horror => "静かに不安を煽るホラー調で、音や気配を強調する。",
            Tone::Parody => "1980年代のパソコン雑誌に載ったパロディ記事のような文体で、都会的に気取りつつ、\
シュールでウィットの効いた一言を添える。ときどき大げさな宣伝文句やB級SF映画のような言い回しで茶化す。",
        }
    }
}

/// Extra turns an ambush costs.
pub const AMBUSH_TURN_COST: u32 = 1;

/// A one-off B-movie interruption (an enemy ninja, a security robot...): the
/// first time the player enters `room`, it costs [`AMBUSH_TURN_COST`] turns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ambush {
    pub room: RoomId,
    /// Who shows up, e.g. 敵性忍者. Narration must name it.
    pub threat: String,
    pub text: String,
    pub triggered: bool,
}

/// A seed rule in the style of 1980s stealth adventures: someone patrols
/// the building, and walking out of a room while something in it still
/// stands open gives the player away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stealth {
    /// Who notices, e.g. 巡回中の警備員. Announced at the start of the run.
    pub watcher: String,
    /// How the run ends when they do.
    pub cause: String,
}

/// Two held items that combine into a third ("battery + dead flashlight").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recipe {
    pub parts: [ItemId; 2],
    pub product: ItemId,
}

impl Recipe {
    pub fn new(a: impl Into<ItemId>, b: impl Into<ItemId>, product: impl Into<ItemId>) -> Recipe {
        Recipe { parts: [a.into(), b.into()], product: product.into() }
    }

    /// True when `a` and `b` are this recipe's parts, in either order.
    pub fn joins(&self, a: &str, b: &str) -> bool {
        let [x, y] = &self.parts;
        (x == a && y == b) || (x == b && y == a)
    }

    /// The other part, when `part` is one of them.
    pub fn partner(&self, part: &str) -> Option<&ItemId> {
        let [x, y] = &self.parts;
        if x == part {
            return Some(y);
        }
        (y == part).then_some(x)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameWorld {
    pub seed: u64,
    pub tone: Tone,
    pub rooms: Vec<Room>,
    pub items: BTreeMap<ItemId, Item>,
    pub player: PlayerState,
    pub max_turns: u32,
    pub status: GameStatus,
    pub ambush: Option<Ambush>,
    pub recipes: Vec<Recipe>,
    /// When set, leaving a room with a container standing open is fatal.
    pub stealth: Option<Stealth>,
}

impl GameWorld {
    pub fn current_room(&self) -> &Room {
        &self.rooms[self.player.location]
    }

    pub fn current_room_mut(&mut self) -> &mut Room {
        let location = self.player.location;
        &mut self.rooms[location]
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.get(id)
    }

    pub fn item_name(&self, id: &str) -> String {
        self.item(id).map(|i| i.name.clone()).unwrap_or_else(|| id.to_string())
    }

    pub fn has_item(&self, id: &str) -> bool {
        self.player.inventory.iter().any(|i| i == id)
    }

    pub fn recipe(&self, a: &str, b: &str) -> Option<&Recipe> {
        self.recipes.iter().find(|r| r.joins(a, b))
    }
}

/// Normalises user text for matching: trims, lowercases, converts katakana to
/// hiragana and drops whitespace.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .map(katakana_to_hiragana)
        .collect()
}

fn katakana_to_hiragana(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// True when `query` names the thing called `name` / `aliases` / `id`.
pub fn names_match(query: &str, id: &str, name: &str, aliases: &[String]) -> bool {
    let query = normalize(query);
    if query.is_empty() {
        return false;
    }
    std::iter::once(id)
        .chain(std::iter::once(name))
        .chain(aliases.iter().map(String::as_str))
        .any(|candidate| normalize(candidate) == query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_directions() {
        for d in Direction::ALL {
            assert_eq!(d.opposite().opposite(), d);
            let (dx, dy) = d.delta();
            let (ox, oy) = d.opposite().delta();
            assert_eq!((dx + ox, dy + oy), (0, 0));
        }
        assert_eq!(Direction::North.opposite(), Direction::South);
        assert_eq!(Direction::East.opposite(), Direction::West);
    }

    #[test]
    fn north_is_up() {
        assert_eq!(Direction::North.delta(), (0, -1));
        assert_eq!(Direction::East.delta(), (1, 0));
    }

    #[test]
    fn direction_labels() {
        assert_eq!(Direction::North.key(), "north");
        for d in Direction::ALL {
            assert_eq!(Direction::parse(d.key()), Some(d));
            assert_eq!(Direction::parse(d.label()), Some(d));
        }
        assert_eq!(Direction::North.label(), "北");
        assert_eq!(Direction::West.label(), "西");
    }

    #[test]
    fn parse_directions_in_many_forms() {
        assert_eq!(Direction::parse("north"), Some(Direction::North));
        assert_eq!(Direction::parse(" N "), Some(Direction::North));
        assert_eq!(Direction::parse("北"), Some(Direction::North));
        assert_eq!(Direction::parse("きた"), Some(Direction::North));
        assert_eq!(Direction::parse("キタ"), Some(Direction::North));
        assert_eq!(Direction::parse("南"), Some(Direction::South));
        assert_eq!(Direction::parse("ひがし"), Some(Direction::East));
        assert_eq!(Direction::parse("west"), Some(Direction::West));
        assert_eq!(Direction::parse("上"), None);
    }

    #[test]
    fn normalize_converts_katakana_and_case() {
        assert_eq!(normalize("  カギ "), "かぎ");
        assert_eq!(normalize("Desk"), "desk");
        assert_eq!(normalize("赤い ボタン"), "赤いぼたん");
    }

    #[test]
    fn names_match_by_id_name_or_alias() {
        let aliases = vec!["つくえ".to_string(), "デスク".to_string()];
        assert!(names_match("desk", "desk", "机", &aliases));
        assert!(names_match("机", "desk", "机", &aliases));
        assert!(names_match("ツクエ", "desk", "机", &aliases));
        assert!(names_match("ですく", "desk", "机", &aliases));
        assert!(!names_match("いす", "desk", "机", &aliases));
        assert!(!names_match("", "desk", "机", &aliases));
    }

    #[test]
    fn game_status_is_over() {
        assert!(!GameStatus::Playing.is_over());
        assert!(GameStatus::Escaped.is_over());
        assert!(GameStatus::OutOfTurns.is_over());
        assert!(GameStatus::Dead { cause: "x".into() }.is_over());
    }

    #[test]
    fn parody_tone_evokes_80s_pc_magazines() {
        assert!(Tone::ALL.contains(&Tone::Parody));
        assert_eq!(Tone::Parody.label(), "80年代パロディ");
        let style = Tone::Parody.style_instructions();
        assert!(style.contains("1980年代"));
        assert!(style.contains("パソコン雑誌"));
        assert!(style.contains("B級SF"));
    }

    #[test]
    fn recipes_join_their_parts_in_either_order() {
        let recipe = Recipe::new("battery", "deadlight", "flashlight");
        assert!(recipe.joins("battery", "deadlight"));
        assert!(recipe.joins("deadlight", "battery"));
        assert!(!recipe.joins("battery", "battery"));
        assert_eq!(recipe.partner("battery").map(String::as_str), Some("deadlight"));
        assert_eq!(recipe.partner("deadlight").map(String::as_str), Some("battery"));
        assert_eq!(recipe.partner("coin"), None);
    }

    #[test]
    fn tones_have_text() {
        for tone in Tone::ALL {
            assert!(!tone.label().is_empty());
            assert!(!tone.style_instructions().is_empty());
        }
    }
}
