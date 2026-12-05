//! Static content pools the generator draws from. Every id and name here must
//! be unique across all pools so player input resolves unambiguously.

pub struct ItemTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
}

pub struct FeatureTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
}

pub struct RoomTemplate {
    pub name: &'static str,
    pub description: &'static str,
    pub scenery: FeatureTemplate,
}

/// A locked container and the tool that opens it.
pub struct LockPair {
    pub tool: ItemTemplate,
    pub container: FeatureTemplate,
}

/// A B-movie interruption that costs a turn the first time a room is entered.
pub struct AmbushTemplate {
    pub threat: &'static str,
    pub text: &'static str,
}

pub struct TrapTemplate {
    pub feature: FeatureTemplate,
    pub cause: &'static str,
}

pub const ROOMS: &[RoomTemplate] = &[
    RoomTemplate {
        name: "骨董通りの路地",
        description: "石畳の細い路地。閉店した骨董屋のシャッターが並ぶ。",
        scenery: FeatureTemplate { id: "lamp", name: "ガス灯", aliases: &["がすとう", "街灯"], description: "古びたガス灯が頼りなく瞬いている。" },
    },
    RoomTemplate {
        name: "純喫茶「ループ」",
        description: "コーヒーの香りが染みついた、客のいない喫茶店。",
        scenery: FeatureTemplate { id: "counter", name: "カウンター", aliases: &["かうんたー"], description: "飲みかけのコーヒーが冷めきっている。" },
    },
    RoomTemplate {
        name: "雑居ビルのロビー",
        description: "蛍光灯が一本切れかけた、薄暗いロビー。",
        scenery: FeatureTemplate { id: "mailbox", name: "郵便受け", aliases: &["ゆうびんうけ", "ポスト"], description: "どの郵便受けにも名前が書かれていない。" },
    },
    RoomTemplate {
        name: "ビルの屋上",
        description: "風の強い屋上。遠くに表参道の灯りが滲む。",
        scenery: FeatureTemplate { id: "watertank", name: "給水塔", aliases: &["きゅうすいとう"], description: "錆びた給水塔がきしんでいる。" },
    },
    RoomTemplate {
        name: "地下のバー",
        description: "紫煙の残り香が漂う、カウンターだけの小さなバー。",
        scenery: FeatureTemplate { id: "jukebox", name: "ジュークボックス", aliases: &["じゅーくぼっくす"], description: "同じ曲の同じ小節を繰り返している。" },
    },
    RoomTemplate {
        name: "古書店",
        description: "天井まで本が積み上がった、埃っぽい古書店。",
        scenery: FeatureTemplate { id: "bookshelf", name: "本棚", aliases: &["ほんだな"], description: "背表紙はすべて同じ題名『南青山ループ』だ。" },
    },
    RoomTemplate {
        name: "画廊",
        description: "白い壁に額縁だけが掛けられた、がらんとした画廊。",
        scenery: FeatureTemplate { id: "frame", name: "額縁", aliases: &["がくぶち"], description: "額縁の中には、この画廊そのものが描かれている。" },
    },
    RoomTemplate {
        name: "ブティックの試着室",
        description: "カーテンで仕切られた狭い試着室。",
        scenery: FeatureTemplate { id: "mirror", name: "鏡", aliases: &["かがみ", "姿見"], description: "鏡の中の自分が、一拍遅れて瞬きをした。" },
    },
    RoomTemplate {
        name: "公衆電話ボックス",
        description: "ガラス張りの電話ボックス。外は霧に閉ざされている。",
        scenery: FeatureTemplate { id: "phone", name: "公衆電話", aliases: &["でんわ", "電話"], description: "受話器から、遠く自分の声が聞こえる。" },
    },
    RoomTemplate {
        name: "青山霊園の裏門",
        description: "桜並木の下、ひっそりとした霊園の裏門。",
        scenery: FeatureTemplate { id: "gravestone", name: "墓石", aliases: &["ぼせき", "はか", "墓"], description: "刻まれた日付は、なぜか今日だ。" },
    },
];

pub const EXITS: &[FeatureTemplate] = &[
    FeatureTemplate { id: "exitdoor", name: "非常口の扉", aliases: &["とびら", "ドア", "扉", "非常口"], description: "緑のランプが灯る重い扉。鍵穴がある。" },
    FeatureTemplate { id: "shutter", name: "鉄のシャッター", aliases: &["しゃったー"], description: "外へ続くシャッター。脇に鍵穴がある。" },
    FeatureTemplate { id: "gate", name: "錆びた鉄門", aliases: &["てつもん", "門", "もん"], description: "向こう側には朝の光が見える。南京錠がかかっている。" },
];

pub const KEYS: &[ItemTemplate] = &[
    ItemTemplate { id: "brasskey", name: "真鍮の鍵", aliases: &["かぎ", "鍵", "キー"], description: "持ち手に「出口」と刻まれた鍵。" },
    ItemTemplate { id: "cardkey", name: "カードキー", aliases: &["かーど", "カード"], description: "磁気ストライプがすり減ったカードキー。" },
    ItemTemplate { id: "oldkey", name: "錆びた鍵", aliases: &["さびたかぎ"], description: "ずしりと重い、古い鍵。" },
];

pub const LOCK_PAIRS: &[LockPair] = &[
    LockPair {
        tool: ItemTemplate { id: "screwdriver", name: "ドライバー", aliases: &["ねじまわし"], description: "先の欠けたマイナスドライバー。" },
        container: FeatureTemplate { id: "vent", name: "通風口のカバー", aliases: &["つうふうこう", "カバー", "通風口"], description: "ネジで固く留められている。" },
    },
    LockPair {
        tool: ItemTemplate { id: "memo", name: "番号のメモ", aliases: &["めも"], description: "4桁の数字が走り書きされている。" },
        container: FeatureTemplate { id: "safe", name: "金庫", aliases: &["きんこ"], description: "ダイヤル式の小さな金庫。" },
    },
    LockPair {
        tool: ItemTemplate { id: "flashlight", name: "懐中電灯", aliases: &["かいちゅうでんとう", "ライト"], description: "電池はまだ生きている。" },
        container: FeatureTemplate { id: "underfloor", name: "床下の暗がり", aliases: &["ゆかした", "床下", "暗がり"], description: "真っ暗で、手探りでは何も見つからない。" },
    },
    LockPair {
        tool: ItemTemplate { id: "coin", name: "百円玉", aliases: &["ひゃくえんだま", "コイン", "硬貨"], description: "昭和六十年の百円玉。" },
        container: FeatureTemplate { id: "coinlocker", name: "コインロッカー", aliases: &["ろっかー"], description: "百円を入れないと開かない。" },
    },
];

pub const PLAIN_CONTAINERS: &[FeatureTemplate] = &[
    FeatureTemplate { id: "desk", name: "机", aliases: &["つくえ", "デスク"], description: "引き出しの付いた古い事務机。" },
    FeatureTemplate { id: "cardboard", name: "段ボール箱", aliases: &["だんぼーる", "箱", "はこ"], description: "ガムテープで雑に封をされた箱。" },
    FeatureTemplate { id: "flowerpot", name: "植木鉢", aliases: &["うえきばち"], description: "枯れたゴムの木が植わっている。" },
    FeatureTemplate { id: "umbrellastand", name: "傘立て", aliases: &["かさたて"], description: "ビニール傘が一本だけ刺さっている。" },
];

pub const DISTRACTORS: &[ItemTemplate] = &[
    ItemTemplate { id: "matches", name: "マッチ", aliases: &["まっち"], description: "喫茶店の名前が印刷されたマッチ箱。" },
    ItemTemplate { id: "photo", name: "古い写真", aliases: &["しゃしん", "写真"], description: "見知らぬ誰かと自分が並んで笑っている。" },
    ItemTemplate { id: "cassette", name: "カセットテープ", aliases: &["かせっと", "テープ"], description: "ラベルには「1985」とだけ書かれている。" },
    ItemTemplate { id: "umbrella", name: "ビニール傘", aliases: &["かさ", "傘"], description: "骨が一本折れている。" },
];

pub const TRAPS: &[TrapTemplate] = &[
    TrapTemplate {
        feature: FeatureTemplate { id: "redbutton", name: "赤いボタン", aliases: &["ぼたん", "ボタン"], description: "「押すな」と書かれた赤いボタン。" },
        cause: "赤いボタンを押した瞬間、床が抜けた。",
    },
    TrapTemplate {
        feature: FeatureTemplate { id: "wire", name: "むき出しの電線", aliases: &["でんせん", "電線"], description: "火花を散らす電線が垂れ下がっている。" },
        cause: "電線に触れた途端、視界が真っ白に弾けた。",
    },
    TrapTemplate {
        feature: FeatureTemplate { id: "manhole", name: "開いたマンホール", aliases: &["まんほーる"], description: "底の見えない穴から、冷たい風が吹き上げている。" },
        cause: "マンホールを覗き込みすぎて、闇に吸い込まれた。",
    },
    TrapTemplate {
        feature: FeatureTemplate { id: "ajardoor", name: "半開きのドア", aliases: &["はんびらき"], description: "隙間の向こうで、誰かが息を殺している気配がする。" },
        cause: "不用意にドアを押し開けた途端、待ち構えていた敵性忍者の手裏剣が飛んできた。",
    },
    TrapTemplate {
        feature: FeatureTemplate { id: "device", name: "怪しい装置", aliases: &["そうち", "装置"], description: "ランプが点滅する箱。「触ルナ 危険」と手書きの札。" },
        cause: "怪しい装置に触れた瞬間、警報が鳴り響き、謎のセキュリティ・ロボに取り押さえられた。",
    },
    TrapTemplate {
        feature: FeatureTemplate { id: "hangingscroll", name: "掛け軸", aliases: &["かけじく"], description: "なぜか洋室に掛かった掛け軸。裏側がわずかに膨らんでいる。" },
        cause: "掛け軸をめくると、裏に貼りついていた敵性忍者と目が合った。次の瞬間、意識が途切れた。",
    },
];

pub const AMBUSHES: &[AmbushTemplate] = &[
    AmbushTemplate { threat: "敵性忍者", text: "天井から敵性忍者が降ってきた！ 煙玉をかわして物陰に身を潜めるうちに、時間が過ぎていく。" },
    AmbushTemplate { threat: "謎のセキュリティ・ロボ", text: "謎のセキュリティ・ロボが「シンニュウシャ、ハッケン」と巡回してきた。息を殺してやり過ごす。" },
    AmbushTemplate { threat: "黒服の男たち", text: "黒服の男たちに「例のフロッピーはどこだ」と詰め寄られた。人違いだと説明するのに手間取った。" },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::model::normalize;
    use std::collections::HashSet;

    fn all_names() -> Vec<(&'static str, Vec<&'static str>)> {
        let mut out = Vec::new();
        let mut push_feature = |f: &FeatureTemplate| {
            let mut names = vec![f.name];
            names.extend_from_slice(f.aliases);
            out.push((f.id, names));
        };
        ROOMS.iter().for_each(|r| push_feature(&r.scenery));
        EXITS.iter().for_each(&mut push_feature);
        LOCK_PAIRS.iter().for_each(|p| push_feature(&p.container));
        PLAIN_CONTAINERS.iter().for_each(&mut push_feature);
        TRAPS.iter().for_each(|t| push_feature(&t.feature));
        let items = KEYS.iter().chain(LOCK_PAIRS.iter().map(|p| &p.tool)).chain(DISTRACTORS);
        for item in items {
            let mut names = vec![item.name];
            names.extend_from_slice(item.aliases);
            out.push((item.id, names));
        }
        out
    }

    #[test]
    fn ids_are_unique() {
        let entries = all_names();
        let ids: HashSet<_> = entries.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids.len(), entries.len());
    }

    #[test]
    fn names_and_aliases_are_unique_after_normalisation() {
        let mut seen = HashSet::new();
        for (id, names) in all_names() {
            let own: HashSet<String> = names.iter().map(|n| normalize(n)).collect();
            for name in own {
                assert!(seen.insert(name.clone()), "duplicate name {name} ({id})");
            }
        }
    }

    #[test]
    fn traps_include_80s_b_grade_threats() {
        let causes: String = TRAPS.iter().map(|t| t.cause).collect();
        assert!(causes.contains("敵性忍者"));
        assert!(causes.contains("セキュリティ・ロボ"));
        assert!(TRAPS.iter().any(|t| t.feature.name.contains("ドア")), "opening a door carelessly");
    }

    #[test]
    fn enough_rooms_for_largest_map() {
        assert!(ROOMS.len() >= 6);
    }
}
