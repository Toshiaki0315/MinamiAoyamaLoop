//! Deterministic Japanese text for events. Used as facts fed to the LLM, as
//! the fallback narration, and for system notices.

use crate::game::command::{Action, Command};
use crate::game::engine::GameEvent;
use crate::game::model::*;
use crate::game::solver::Step;

pub const HELP_TEXT: &str = "自由な日本語で行動を入力できます。例:「北へ行く」「机を調べる」「鍵を取る」「鍵を扉に使う」「持ち物」「まわりを見る」。\
道具は組み合わせられることがあり（「乾電池を懐中電灯と組み合わせる」）、番人には物を渡せます（「ソーセージを番犬に渡す」）。\
番号の錠には「金庫に1985と入力」のように入力します。開けた物は「金庫を閉める」で閉められます。\
英語の LOOK / GO NORTH / TAKE KEY / USE KEY ON DOOR / CLOSE SAFE / INVENTORY も通じます。\
移動・調べる・取る・使う・閉めるは1ターン消費します。ターンが尽きる前に出口から脱出しましょう。";

/// Factual description of the current room.
pub fn room_facts(world: &GameWorld) -> Vec<String> {
    let room = world.current_room();
    let mut facts = vec![format!("現在地は「{}」。{}", room.name, room.description)];
    let features: Vec<String> = room.features.iter().map(|f| f.name.clone()).collect();
    if !features.is_empty() {
        facts.push(format!("ここには{}がある。", join_names(&features)));
    }
    let items: Vec<String> = room.items.iter().map(|i| world.item_name(i)).collect();
    if !items.is_empty() {
        facts.push(format!("床には{}が落ちている。", join_names(&items)));
    }
    let exits: Vec<String> = room.exits.keys().map(|d| d.label().to_string()).collect();
    facts.push(format!("進める方角: {}。", join_names(&exits)));
    facts
}

/// Factual sentences describing what the events mean.
pub fn fact_lines(world: &GameWorld, events: &[GameEvent]) -> Vec<String> {
    events.iter().flat_map(|e| event_lines(world, e)).collect()
}

pub(crate) fn feature_name(world: &GameWorld, id: &str) -> String {
    world
        .rooms
        .iter()
        .flat_map(|r| &r.features)
        .find(|f| f.id == id)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| id.to_string())
}

fn feature_description(world: &GameWorld, id: &str) -> String {
    let Some(feature) = find_feature(world, id) else {
        return String::new();
    };
    match &feature.kind {
        FeatureKind::Guard { direction, cleared: false, .. } => {
            format!("{}{}への道を塞いでいる。", feature.description, direction.label())
        }
        FeatureKind::Guard { cleared: true, .. } => format!("{}もう道を塞いではいない。", feature.description),
        _ => feature.description.clone(),
    }
}

fn find_feature<'a>(world: &'a GameWorld, id: &str) -> Option<&'a Feature> {
    world.rooms.iter().flat_map(|r| &r.features).find(|f| f.id == id)
}

fn is_code_lock(world: &GameWorld, id: &str) -> bool {
    find_feature(world, id).is_some_and(|f| matches!(f.kind, FeatureKind::Container { lock: Lock::Code { .. }, .. }))
}

fn is_ajar(world: &GameWorld, id: &str) -> bool {
    find_feature(world, id).is_some_and(|f| matches!(f.kind, FeatureKind::Container { ajar: true, .. }))
}

/// The stealth rule, announced at the start of a stealth seed and repeated
/// in its help, so that the instant death is fair.
pub fn stealth_notice(world: &GameWorld) -> Option<String> {
    let stealth = world.stealth.as_ref()?;
    Some(format!(
        "⚠ 隠密ルール: この夜は{}が見回っている。開けた物を閉めずに部屋を出ると気づかれ、即 GAME OVER。\
出る前に「〇〇を閉める」（1ターン）で元に戻しておこう。",
        stealth.watcher
    ))
}

fn cleared_text(world: &GameWorld, id: &str) -> String {
    match find_feature(world, id).map(|f| &f.kind) {
        Some(FeatureKind::Guard { cleared_text, .. }) => cleared_text.clone(),
        _ => String::new(),
    }
}

fn item_names(world: &GameWorld, ids: &[ItemId]) -> String {
    join_names(&ids.iter().map(|i| world.item_name(i)).collect::<Vec<_>>())
}

fn event_lines(world: &GameWorld, event: &GameEvent) -> Vec<String> {
    let line = match event {
        GameEvent::Looked => return room_facts(world),
        GameEvent::Moved { direction, .. } => {
            let mut lines = vec![format!("{}へ移動した。", direction.label())];
            lines.extend(room_facts(world));
            return lines;
        }
        GameEvent::NoExit { direction: Some(d) } => format!("{}には進めない。", d.label()),
        GameEvent::NoExit { direction: None } => "どちらへ進むのか分からない。".to_string(),
        GameEvent::InspectedFeature { feature } => {
            format!("{}を調べた。{}", feature_name(world, feature), feature_description(world, feature))
        }
        GameEvent::InspectedItem { item } => {
            let description = world.item(item).map(|i| i.description.clone()).unwrap_or_default();
            format!("{}を調べた。{}", world.item_name(item), description)
        }
        GameEvent::Opened { feature, with, revealed } => opened_line(world, feature, with, revealed),
        GameEvent::AlreadyOpened { feature } if is_ajar(world, feature) => {
            format!("{}はもう開いている。これ以上は何もない。", feature_name(world, feature))
        }
        GameEvent::AlreadyOpened { feature } => {
            format!("{}はもう開けて閉めてある。中にはもう何もない。", feature_name(world, feature))
        }
        GameEvent::Closed { feature } => format!("{}を閉めた。", feature_name(world, feature)),
        GameEvent::AlreadyClosed { feature } => format!("{}は閉まっている。", feature_name(world, feature)),
        GameEvent::CannotClose { feature } => format!("{}は閉められる物ではない。", feature_name(world, feature)),
        GameEvent::NothingToClose => "ここに開いたままの物はない。".to_string(),
        GameEvent::Spotted { feature, watcher } => format!(
            "{}を開けっ放しにしたまま部屋を出ようとした瞬間、{watcher}に気づかれた。",
            feature_name(world, feature)
        ),
        GameEvent::Locked { feature } => format!(
            "{}は開かない。{}{}",
            feature_name(world, feature),
            feature_description(world, feature),
            if is_code_lock(world, feature) { "番号が分かれば開きそうだ。" } else { "何かが必要なようだ。" }
        ),
        GameEvent::Blocked { feature, direction } => format!(
            "{}が{}への道を塞いでいて、通れない。{}",
            feature_name(world, feature),
            direction.label(),
            find_feature(world, feature).map(|f| f.description.clone()).unwrap_or_default()
        ),
        GameEvent::Cleared { feature, item } => format!(
            "{}を{}に渡した。{}",
            world.item_name(item),
            feature_name(world, feature),
            cleared_text(world, feature)
        ),
        GameEvent::Combined { item, with, product } => format!(
            "{}と{}を組み合わせて、{}を作った。",
            world.item_name(item),
            world.item_name(with),
            world.item_name(product)
        ),
        GameEvent::WrongCode { feature, code } => {
            format!("{}に「{code}」と入力したが、開かない。番号が違うようだ。", feature_name(world, feature))
        }
        GameEvent::NoCodeLock => "ここには番号を入力できる物がない。".to_string(),
        GameEvent::Taken { item } => {
            let description = world.item(item).map(|i| i.description.clone()).unwrap_or_default();
            format!("{}を手に取った。{description}", world.item_name(item))
        }
        GameEvent::AlreadyHeld { item } => format!("{}はもう持っている。", world.item_name(item)),
        GameEvent::CannotTake { feature } => format!("{}は持ち運べない。", feature_name(world, feature)),
        GameEvent::NotFound { target: Some(t) } => format!("ここに「{}」は見当たらない。", typed_name(world, t)),
        GameEvent::NotFound { target: None } => "何を対象にするのか分からない。".to_string(),
        GameEvent::NotHeld { item } => format!("「{}」は持っていない。", typed_name(world, item)),
        GameEvent::NothingHappened { item, target } => nothing_line(world, item, target),
        GameEvent::Escaped { feature } => format!(
            "{}が開き、朝の光が差し込んだ。ついにループから抜け出した。",
            feature_name(world, feature)
        ),
        GameEvent::Died { cause } => cause.clone(),
        GameEvent::Ambushed { text, .. } => text.clone(),
        GameEvent::OutOfTurns => {
            "時計の針が一周し、景色がぐにゃりと歪む。気がつけば、また同じ夜の始まりに立っていた。".to_string()
        }
        GameEvent::ShowInventory => inventory_line(world),
        GameEvent::ShowHelp => match stealth_notice(world) {
            Some(rule) => format!("{HELP_TEXT}\n{rule}"),
            None => HELP_TEXT.to_string(),
        },
        GameEvent::NotUnderstood => {
            "その言葉はうまく理解できなかった。「調べる」「取る」「使う」「北へ行く」などと入力してみよう。".to_string()
        }
        GameEvent::GameAlreadyOver => "このループは終わった。「新しいゲーム」と入力するか、右上のボタンで次のループへ。".to_string(),
    };
    vec![line]
}

fn opened_line(world: &GameWorld, feature: &str, with: &Option<ItemId>, revealed: &[ItemId]) -> String {
    let name = feature_name(world, feature);
    let action = match with {
        Some(tool) => format!("{}を使って{}を開けた。", world.item_name(tool), name),
        None => format!("{name}を開けた。"),
    };
    if revealed.is_empty() {
        return format!("{action}中は空だった。");
    }
    format!("{action}中から{}が出てきた。", item_names(world, revealed))
}

fn nothing_line(world: &GameWorld, item: &Option<ItemId>, target: &Option<FeatureId>) -> String {
    match (item, target) {
        (Some(i), Some(t)) => format!(
            "{}を{}に使ってみたが、何も起こらなかった。",
            world.item_name(i),
            feature_name(world, t)
        ),
        (Some(i), None) => format!("{}を使ってみたが、ここでは何も起こらない。", world.item_name(i)),
        (None, Some(t)) => format!("{}に触れてみたが、何も起こらなかった。", feature_name(world, t)),
        (None, None) => "何も起こらなかった。".to_string(),
    }
}

fn inventory_line(world: &GameWorld) -> String {
    if world.player.inventory.is_empty() {
        return "何も持っていない。".to_string();
    }
    format!("持ち物: {}", item_names(world, &world.player.inventory))
}

/// Short system notices (item get, turn count, game end).
pub fn system_notices(world: &GameWorld, events: &[GameEvent], consumed_turn: bool) -> Vec<String> {
    let mut notices: Vec<String> = events.iter().filter_map(|e| event_notice(world, e)).collect();
    if consumed_turn && !world.status.is_over() {
        notices.push(format!("残り {} ターン", world.player.turns_left));
    }
    if let Some(ending) = ending_notice(world, events) {
        notices.push(ending);
    }
    notices
}

fn event_notice(world: &GameWorld, event: &GameEvent) -> Option<String> {
    match event {
        GameEvent::Taken { item } => Some(format!("【{}】を手に入れた。", world.item_name(item))),
        GameEvent::Ambushed { threat, .. } => {
            Some(format!("⚠ {threat}に足止めされ、{AMBUSH_TURN_COST} ターン余計に失った。"))
        }
        GameEvent::Opened { feature, revealed, .. } if !revealed.is_empty() => Some(format!(
            "{}の中から{}が見つかった。",
            feature_name(world, feature),
            revealed.iter().map(|i| format!("【{}】", world.item_name(i))).collect::<String>()
        )),
        _ => None,
    }
}

fn ending_notice(world: &GameWorld, events: &[GameEvent]) -> Option<String> {
    let ended_now = events
        .iter()
        .any(|e| matches!(e, GameEvent::Escaped { .. } | GameEvent::Died { .. } | GameEvent::OutOfTurns));
    if !ended_now {
        return None;
    }
    let turns = world.player.turns_taken;
    match &world.status {
        GameStatus::Escaped => Some(format!("★ 脱出成功！ {turns} ターンでループを抜け出した。")),
        GameStatus::Dead { .. } => Some(format!("✖ GAME OVER — {turns} ターン目に力尽きた。")),
        GameStatus::OutOfTurns => Some("✖ GAME OVER — ターン切れ。夜がまた繰り返される。".to_string()),
        GameStatus::Playing => None,
    }
}

/// The command as a terse English parser line ("GO NORTH", "USE メモ ON 金庫"),
/// shown next to the player's input as a nod to 1980s adventures.
pub fn command_echo(world: &GameWorld, command: &Command) -> String {
    let name = |value: &Option<String>| value.as_deref().map(|v| display_name(world, v));
    match command.action {
        Action::Look => "LOOK".to_string(),
        Action::Inventory => "INVENTORY".to_string(),
        Action::Help => "HELP".to_string(),
        Action::Unknown => "???".to_string(),
        Action::Close => format!("CLOSE {}", name(&command.target).unwrap_or_default()).trim_end().to_string(),
        Action::Move => {
            let direction = command.target.as_deref().and_then(Direction::parse);
            format!("GO {}", direction.map_or("?".to_string(), |d| d.key().to_ascii_uppercase()))
        }
        Action::Inspect => format!("EXAMINE {}", name(&command.target).unwrap_or_default()).trim_end().to_string(),
        Action::Take => format!("TAKE {}", name(&command.target).unwrap_or_default()).trim_end().to_string(),
        Action::Use => match (name(&command.item), name(&command.target)) {
            (Some(item), Some(target)) => format!("USE {item} ON {target}"),
            (Some(one), None) | (None, Some(one)) => format!("USE {one}"),
            (None, None) => "USE".to_string(),
        },
        Action::Enter => {
            let code = command.code.as_deref().map_or("?".to_string(), crate::game::engine::ascii_digits);
            match name(&command.target) {
                Some(target) => format!("ENTER {code} ON {target}"),
                None => format!("ENTER {code}"),
            }
        }
    }
}

/// The world's name for an id or name; unknown values as typed, upper-cased.
fn display_name(world: &GameWorld, value: &str) -> String {
    known_name(world, value).unwrap_or_else(|| value.to_uppercase())
}

/// The world's name for an id or name; unknown values as typed.
fn typed_name(world: &GameWorld, value: &str) -> String {
    known_name(world, value).unwrap_or_else(|| value.to_string())
}

/// The Japanese name of the feature or item `value` stands for.
fn known_name(world: &GameWorld, value: &str) -> Option<String> {
    let feature = world
        .rooms
        .iter()
        .flat_map(|r| &r.features)
        .find(|f| names_match(value, &f.id, &f.name, &f.aliases))
        .map(|f| f.name.clone());
    let item = || world.items.values().find(|i| names_match(value, &i.id, &i.name, &i.aliases)).map(|i| i.name.clone());
    feature.or_else(item)
}

/// Model answer: the optimal plan as numbered Japanese commands, with names
/// looked up in `world` (the world as it was at the start of the run).
pub fn model_answer(world: &GameWorld, plan: &[Step]) -> String {
    let mut lines = vec![format!("最短 {} ターン", plan.len())];
    for (i, step) in plan.iter().enumerate() {
        lines.push(format!("{}. {}", i + 1, step_command(world, step)));
    }
    lines.join("\n")
}

fn step_command(world: &GameWorld, step: &Step) -> String {
    match step {
        Step::Move { direction, to } => {
            format!("{}へ行く（→ {}）", direction.label(), world.rooms[*to].name)
        }
        Step::Open { feature, with: None } => format!("{}を調べる", feature_name(world, feature)),
        Step::Open { feature, with: Some(tool) } => {
            format!("{}を{}に使う", world.item_name(tool), feature_name(world, feature))
        }
        Step::EnterCode { feature, code } => format!("{}に「{code}」と入力する", feature_name(world, feature)),
        Step::Take { item } => format!("{}を取る", world.item_name(item)),
        Step::Close { feature } => format!("{}を閉める", feature_name(world, feature)),
        Step::Combine { item, with, .. } => {
            format!("{}を{}と組み合わせる", world.item_name(item), world.item_name(with))
        }
        Step::Give { feature, item } => {
            format!("{}を{}に渡す", world.item_name(item), feature_name(world, feature))
        }
        Step::Escape { feature, key } => {
            format!("{}を{}に使う", world.item_name(key), feature_name(world, feature))
        }
    }
}

/// Joins names with the Japanese list separator.
pub fn join_names(names: &[String]) -> String {
    names.join("、")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::solver::fixtures::*;

    fn test_world() -> GameWorld {
        let mut rooms = corridor(&["喫茶店", "屋上"]);
        rooms[0].features.push(container("desk", "机", &["memo"], None));
        rooms[0].features.push(container("safe", "金庫", &["key"], Some("memo")));
        rooms[0].items.push("photo".into());
        rooms[1].features.push(exit("key"));
        world(rooms, vec![item("key", "鍵"), item("memo", "メモ"), item("photo", "写真")], 10)
    }

    #[test]
    fn missing_things_are_named_in_japanese_when_the_world_knows_them() {
        // Seen in the app: 「ソーセージを取る」 with the sausage still in a shut desk.
        let w = test_world();
        let line = |e: GameEvent| fact_lines(&w, &[e])[0].clone();
        assert_eq!(line(GameEvent::NotFound { target: Some("memo".into()) }), "ここに「メモ」は見当たらない。");
        assert_eq!(line(GameEvent::NotFound { target: Some("象".into()) }), "ここに「象」は見当たらない。");
        assert_eq!(line(GameEvent::NotHeld { item: "key".into() }), "「鍵」は持っていない。");
        assert_eq!(line(GameEvent::NotHeld { item: "umbrella".into() }), "「umbrella」は持っていない。");
    }

    #[test]
    fn help_mentions_english_commands() {
        assert!(HELP_TEXT.contains("LOOK"));
        assert!(HELP_TEXT.contains("GO NORTH"));
    }

    #[test]
    fn ambush_is_narrated_and_announced_as_lost_time() {
        let w = test_world();
        let events = [GameEvent::Ambushed { threat: "敵性忍者".into(), text: "敵性忍者が降ってきた！".into() }];
        assert_eq!(fact_lines(&w, &events), ["敵性忍者が降ってきた！"]);
        let notices = system_notices(&w, &events, true).join("\n");
        assert!(notices.contains("足止め"));
        assert!(notices.contains(&format!("{AMBUSH_TURN_COST} ターン")));
    }

    #[test]
    fn command_echo_reads_like_an_80s_parser() {
        use crate::game::command::{Action, Command};
        let w = test_world();
        let echo = |c: Command| command_echo(&w, &c);
        assert_eq!(echo(Command::new(Action::Look)), "LOOK");
        assert_eq!(echo(Command::new(Action::Inventory)), "INVENTORY");
        assert_eq!(echo(Command::new(Action::Help)), "HELP");
        assert_eq!(echo(Command::new(Action::Unknown)), "???");
        assert_eq!(echo(Command::new(Action::Move).with_target("north")), "GO NORTH");
        assert_eq!(echo(Command::new(Action::Move)), "GO ?");
        assert_eq!(echo(Command::new(Action::Inspect).with_target("desk")), "EXAMINE 机");
        assert_eq!(echo(Command::new(Action::Take).with_target("photo")), "TAKE 写真");
        assert_eq!(echo(Command::new(Action::Use).with_item("memo").with_target("safe")), "USE メモ ON 金庫");
        assert_eq!(echo(Command::new(Action::Use).with_target("safe")), "USE 金庫");
        // Names the world does not know are echoed as typed.
        assert_eq!(echo(Command::new(Action::Take).with_target("ufo")), "TAKE UFO");
    }

    #[test]
    fn room_facts_list_features_items_and_exits() {
        let w = test_world();
        let facts = room_facts(&w).join("\n");
        assert!(facts.contains("喫茶店"));
        assert!(facts.contains("机"));
        assert!(facts.contains("金庫"));
        assert!(facts.contains("写真"));
        assert!(facts.contains("東"));
        assert!(!facts.contains("西"));
    }

    #[test]
    fn moved_includes_destination_facts() {
        let mut w = test_world();
        w.player.location = 1;
        let lines = fact_lines(&w, &[GameEvent::Moved { direction: Direction::East, to: 1 }]).join("\n");
        assert!(lines.contains("東"));
        assert!(lines.contains("屋上"));
        assert!(lines.contains("扉"));
    }

    #[test]
    fn opened_names_revealed_items() {
        let w = test_world();
        let lines = fact_lines(
            &w,
            &[GameEvent::Opened { feature: "safe".into(), with: Some("memo".into()), revealed: vec!["key".into()] }],
        )
        .join("");
        assert!(lines.contains("メモ"));
        assert!(lines.contains("金庫"));
        assert!(lines.contains("鍵"));
        let empty = fact_lines(&w, &[GameEvent::Opened { feature: "desk".into(), with: None, revealed: vec![] }]).join("");
        assert!(empty.contains("空"));
    }

    #[test]
    fn every_event_has_text() {
        let w = test_world();
        let events = vec![
            GameEvent::Looked,
            GameEvent::NoExit { direction: Some(Direction::North) },
            GameEvent::NoExit { direction: None },
            GameEvent::InspectedFeature { feature: "desk".into() },
            GameEvent::InspectedItem { item: "photo".into() },
            GameEvent::AlreadyOpened { feature: "desk".into() },
            GameEvent::Locked { feature: "safe".into() },
            GameEvent::Taken { item: "photo".into() },
            GameEvent::AlreadyHeld { item: "photo".into() },
            GameEvent::CannotTake { feature: "desk".into() },
            GameEvent::NotFound { target: Some("象".into()) },
            GameEvent::NotFound { target: None },
            GameEvent::NotHeld { item: "鍵".into() },
            GameEvent::NothingHappened { item: Some("photo".into()), target: Some("desk".into()) },
            GameEvent::NothingHappened { item: Some("photo".into()), target: None },
            GameEvent::NothingHappened { item: None, target: Some("desk".into()) },
            GameEvent::Escaped { feature: "door".into() },
            GameEvent::Died { cause: "床が抜けた。".into() },
            GameEvent::OutOfTurns,
            GameEvent::ShowInventory,
            GameEvent::ShowHelp,
            GameEvent::NotUnderstood,
            GameEvent::GameAlreadyOver,
            GameEvent::Closed { feature: "desk".into() },
            GameEvent::AlreadyClosed { feature: "desk".into() },
            GameEvent::CannotClose { feature: "door".into() },
            GameEvent::NothingToClose,
            GameEvent::Spotted { feature: "desk".into(), watcher: "警備員".into() },
        ];
        for e in &events {
            let lines = fact_lines(&w, std::slice::from_ref(e));
            assert!(!lines.is_empty() && lines.iter().all(|l| !l.is_empty()), "{e:?}");
        }
        assert!(fact_lines(&w, &[GameEvent::NotFound { target: Some("象".into()) }])[0].contains("象"));
        assert!(fact_lines(&w, &[GameEvent::Died { cause: "床が抜けた。".into() }])[0].contains("床が抜けた"));
    }

    #[test]
    fn inventory_text() {
        let mut w = test_world();
        assert!(fact_lines(&w, &[GameEvent::ShowInventory])[0].contains("何も持っていない"));
        w.player.inventory = vec!["memo".into(), "photo".into()];
        assert!(fact_lines(&w, &[GameEvent::ShowInventory])[0].contains("メモ、写真"));
    }

    #[test]
    fn notices_for_items_and_turns() {
        let mut w = test_world();
        w.player.turns_left = 3;
        let notices = system_notices(&w, &[GameEvent::Taken { item: "memo".into() }], true);
        assert_eq!(notices, vec!["【メモ】を手に入れた。".to_string(), "残り 3 ターン".to_string()]);
        assert!(system_notices(&w, &[GameEvent::Looked], false).is_empty());
    }

    #[test]
    fn notices_for_endings() {
        let mut w = test_world();
        w.status = GameStatus::Escaped;
        w.player.turns_left = 4;
        w.player.turns_taken = 6;
        let n = system_notices(&w, &[GameEvent::Escaped { feature: "door".into() }], true);
        assert!(n.iter().any(|s| s.contains("脱出成功") && s.contains("6")));
        w.status = GameStatus::OutOfTurns;
        let n = system_notices(&w, &[GameEvent::OutOfTurns], true);
        assert!(n.iter().any(|s| s.contains("GAME OVER")));
        w.status = GameStatus::Dead { cause: "x".into() };
        let n = system_notices(&w, &[GameEvent::Died { cause: "x".into() }], true);
        assert!(n.iter().any(|s| s.contains("GAME OVER")));
    }

    #[test]
    fn opened_notice_and_revealed_items() {
        let w = test_world();
        let n = system_notices(
            &w,
            &[GameEvent::Opened { feature: "safe".into(), with: Some("memo".into()), revealed: vec!["key".into()] }],
            true,
        );
        assert_eq!(n[0], "金庫の中から【鍵】が見つかった。");
    }

    #[test]
    fn model_answer_lists_numbered_commands() {
        let w = test_world();
        let plan = vec![
            Step::Open { feature: "desk".into(), with: None },
            Step::Take { item: "memo".into() },
            Step::Open { feature: "safe".into(), with: Some("memo".into()) },
            Step::Take { item: "key".into() },
            Step::Move { direction: Direction::East, to: 1 },
            Step::Escape { feature: "door".into(), key: "key".into() },
        ];
        assert_eq!(
            model_answer(&w, &plan),
            "最短 6 ターン\n\
1. 机を調べる\n\
2. メモを取る\n\
3. メモを金庫に使う\n\
4. 鍵を取る\n\
5. 東へ行く（→ 屋上）\n\
6. 鍵を扉に使う"
        );
    }

    /// Lobby(0) -- Office(1): a watchdog blocks the way east; a keypad safe.
    fn puzzle_world() -> GameWorld {
        let mut rooms = corridor(&["ロビー", "事務室"]);
        let mut dog = guard("dog", "番犬", Direction::East, "sausage");
        dog.description = "腹を空かせた番犬。".into();
        if let FeatureKind::Guard { cleared_text, .. } = &mut dog.kind {
            *cleared_text = "番犬は尻尾を振って道を空けた。".into();
        }
        rooms[0].features.push(dog);
        rooms[0].features.push(code_lock("safe", "金庫", &["key"], "2985", &["cipher"]));
        let mut cipher = item("cipher", "暗号メモ");
        cipher.description = "「B・I・H・E」と書かれている。".into();
        let items = vec![item("key", "鍵"), item("sausage", "ソーセージ"), cipher, item("battery", "乾電池"), item("deadlight", "電池切れの懐中電灯"), item("flashlight", "懐中電灯")];
        world(rooms, items, 10)
    }

    fn line(w: &GameWorld, event: GameEvent) -> String {
        fact_lines(w, &[event]).join("")
    }

    #[test]
    fn picking_something_up_reads_it() {
        let w = puzzle_world();
        assert_eq!(line(&w, GameEvent::Taken { item: "cipher".into() }), "暗号メモを手に取った。「B・I・H・E」と書かれている。");
    }

    #[test]
    fn guards_say_which_way_they_block_and_how_they_step_aside() {
        let w = puzzle_world();
        assert_eq!(line(&w, GameEvent::InspectedFeature { feature: "dog".into() }), "番犬を調べた。腹を空かせた番犬。東への道を塞いでいる。");
        assert_eq!(
            line(&w, GameEvent::Blocked { feature: "dog".into(), direction: Direction::East }),
            "番犬が東への道を塞いでいて、通れない。腹を空かせた番犬。"
        );
        assert_eq!(
            line(&w, GameEvent::Cleared { feature: "dog".into(), item: "sausage".into() }),
            "ソーセージを番犬に渡した。番犬は尻尾を振って道を空けた。"
        );
    }

    #[test]
    fn combining_and_codes_have_their_own_lines() {
        let w = puzzle_world();
        assert_eq!(
            line(&w, GameEvent::Combined { item: "battery".into(), with: "deadlight".into(), product: "flashlight".into() }),
            "乾電池と電池切れの懐中電灯を組み合わせて、懐中電灯を作った。"
        );
        assert!(line(&w, GameEvent::Locked { feature: "safe".into() }).contains("番号が分かれば"));
        assert!(line(&w, GameEvent::WrongCode { feature: "safe".into(), code: "1234".into() }).contains("「1234」"));
        assert!(line(&w, GameEvent::NoCodeLock).contains("番号を入力できる物がない"));
    }

    #[test]
    fn model_answer_and_echo_cover_the_new_puzzles() {
        let w = puzzle_world();
        let plan = [
            Step::Give { feature: "dog".into(), item: "sausage".into() },
            Step::Combine { item: "battery".into(), with: "deadlight".into(), product: "flashlight".into() },
            Step::EnterCode { feature: "safe".into(), code: "2985".into() },
        ];
        let answer = model_answer(&w, &plan);
        assert!(answer.contains("1. ソーセージを番犬に渡す"));
        assert!(answer.contains("2. 乾電池を電池切れの懐中電灯と組み合わせる"));
        assert!(answer.contains("3. 金庫に「2985」と入力する"));
        use crate::game::command::{Action, Command};
        assert_eq!(command_echo(&w, &Command::new(Action::Enter).with_code("２９８５").with_target("safe")), "ENTER 2985 ON 金庫");
        assert_eq!(command_echo(&w, &Command::new(Action::Enter)), "ENTER ?");
    }

    fn stealthy(mut w: GameWorld) -> GameWorld {
        w.stealth = Some(Stealth { watcher: "巡回中の警備員".into(), cause: "取り押さえられた。".into() });
        w
    }

    fn set_desk(w: &mut GameWorld, now_open: bool) {
        if let FeatureKind::Container { opened, ajar, .. } = &mut w.rooms[0].features[0].kind {
            *opened = true;
            *ajar = now_open;
        }
    }

    #[test]
    fn closing_events_have_their_own_lines() {
        let mut w = test_world();
        assert_eq!(line(&w, GameEvent::Closed { feature: "desk".into() }), "机を閉めた。");
        assert_eq!(line(&w, GameEvent::AlreadyClosed { feature: "safe".into() }), "金庫は閉まっている。");
        assert_eq!(line(&w, GameEvent::CannotClose { feature: "door".into() }), "扉は閉められる物ではない。");
        assert_eq!(line(&w, GameEvent::NothingToClose), "ここに開いたままの物はない。");
        set_desk(&mut w, true);
        assert!(line(&w, GameEvent::AlreadyOpened { feature: "desk".into() }).contains("もう開いている"));
        set_desk(&mut w, false);
        assert_eq!(line(&w, GameEvent::AlreadyOpened { feature: "desk".into() }), "机はもう開けて閉めてある。中にはもう何もない。");
    }

    #[test]
    fn being_spotted_names_what_was_left_open_and_who_noticed() {
        let w = stealthy(test_world());
        let text = line(&w, GameEvent::Spotted { feature: "desk".into(), watcher: "巡回中の警備員".into() });
        assert!(text.contains("机") && text.contains("巡回中の警備員") && text.contains("開けっ放し"), "{text}");
    }

    #[test]
    fn the_stealth_rule_is_announced_and_repeated_in_help() {
        assert_eq!(stealth_notice(&test_world()), None);
        let w = stealthy(test_world());
        let notice = stealth_notice(&w).expect("stealth seeds announce the rule");
        for word in ["巡回中の警備員", "閉めずに部屋を出る", "GAME OVER", "閉める"] {
            assert!(notice.contains(word), "{word}: {notice}");
        }
        assert!(line(&w, GameEvent::ShowHelp).contains(&notice));
        assert_eq!(line(&test_world(), GameEvent::ShowHelp), HELP_TEXT);
    }

    #[test]
    fn closing_is_echoed_and_listed_in_the_model_answer() {
        use crate::game::command::{Action, Command};
        let w = test_world();
        assert_eq!(command_echo(&w, &Command::new(Action::Close).with_target("safe")), "CLOSE 金庫");
        assert_eq!(command_echo(&w, &Command::new(Action::Close)), "CLOSE");
        let plan = [Step::Open { feature: "desk".into(), with: None }, Step::Close { feature: "desk".into() }];
        assert!(model_answer(&w, &plan).contains("2. 机を閉める"));
        assert!(HELP_TEXT.contains("閉める") && HELP_TEXT.contains("CLOSE"));
    }

    #[test]
    fn help_explains_the_new_puzzles() {
        assert!(HELP_TEXT.contains("組み合わせ"));
        assert!(HELP_TEXT.contains("渡す"));
        assert!(HELP_TEXT.contains("入力"));
    }

}
