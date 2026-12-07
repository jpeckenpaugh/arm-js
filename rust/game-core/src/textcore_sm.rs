//! Vendored `textcore` state machine (Lokarta: Crow's Curse).
//!
//! Source: `jpeckenpaugh.github.io/textcore` (`src/lib.rs`), which is a
//! `no_std` + `alloc` deterministic game core. This copy only drops the inner
//! `#![no_std]` / `extern crate alloc` lines and the std-only `play` host; the
//! crate root (`game-core`) owns the `no_std` attribute and the `alloc`
//! declaration. No rules were rewritten.
//!
//! The core allocates (`String`/`Vec`). On the freestanding ARM appliance that
//! is served by the fixed bump allocator in `rust/game-guest`.

/// Local `format!` replacement that builds through `core::fmt::Write` instead
/// of `alloc::fmt::format_inner`. The precompiled `alloc` rlib contains an
/// ARMv6 `UXTAB` in `format_inner`, which the arm-rs A32 core does not
/// implement; this macro keeps the freestanding appliance on plain ARMv7.
macro_rules! fmt {
    ($($arg:tt)*) => {{
        let mut s = alloc::string::String::new();
        let _ = core::fmt::write(&mut s, format_args!($($arg)*));
        s
    }};
}

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::vec;

#[derive(Clone, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        let s = if seed == 0 { 0x6D2B_79F5 } else { seed };
        Self { state: s }
    }

    pub fn next_u32(&mut self) -> u32 {
        // xorshift32
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    pub fn range(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = (max - min + 1) as u32;
        min + (self.next_u32() % span) as i32
    }

    pub fn chance(&mut self, percent: i32) -> bool {
        self.range(1, 100) <= percent
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Title,
    ChooseAdventurer,
    NameSelect,
    NameInput,
    FortuneSelect,
    Confirm,
    Dialog,
    Town,
    Forest,
    Shop,
    Battle,
    Victory,
    GameOver,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub name: String,
    pub archetype: &'static str, // Guy / Gal
    pub max_hp: i32,
    pub hp: i32,
    pub max_mp: i32,
    pub mp: i32,
    pub atk: i32,
    pub def: i32,
    pub level: i32,
    pub xp: i32,
    pub gold: i32,
    pub potions: i32,
    pub ethers: i32,
    pub defending: bool,
}

impl Player {
    pub fn new(archetype: &'static str, name: String) -> Self {
        let (max_hp, max_mp, atk, def) = match archetype {
            "Gal" => (18, 6, 5, 4),
            _ => (20, 4, 6, 4),
        };
        Self {
            name,
            archetype,
            max_hp,
            hp: max_hp,
            max_mp,
            mp: max_mp,
            atk,
            def,
            level: 1,
            xp: 0,
            gold: 20,
            potions: 1,
            ethers: 0,
            defending: false,
        }
    }

    pub fn alive(&self) -> bool {
        self.hp > 0
    }
}

#[derive(Clone, Debug)]
pub struct Companion {
    pub id: &'static str,
    pub name: &'static str,
    pub max_hp: i32,
    pub hp: i32,
    pub max_mp: i32,
    pub mp: i32,
    pub atk: i32,
    pub def: i32,
    pub defending: bool,
}

impl Companion {
    pub fn mushy() -> Self {
        // Reflects ui_v08/v2 Mushy (mushroom_baby) feel: support, magic
        Self { id: "mushroom_baby", name: "Mushy", max_hp: 20, hp: 20, max_mp: 6, mp: 6, atk: 4, def: 4, defending: false }
    }
    pub fn alive(&self) -> bool { self.hp > 0 }
}

#[derive(Clone, Debug)]
pub struct Enemy {
    pub id: &'static str,
    pub name: &'static str,
    pub max_hp: i32,
    pub hp: i32,
    pub atk: i32,
    pub def: i32,
    pub gold: i32,
    pub xp: i32,
    pub boss: bool,
}

impl Enemy {
    pub fn baby_crow() -> Self {
        // from docs/data/opponents.json base_opponents.baby_crow
        Self { id: "baby_crow", name: "Baby Crow", max_hp: 10, hp: 10, atk: 8, def: 8, gold: 6, xp: 5, boss: false }
    }
    pub fn baby_crow_strong() -> Self {
        Self { id: "baby_crow", name: "Baby Crow", max_hp: 14, hp: 14, atk: 9, def: 8, gold: 8, xp: 6, boss: false }
    }
    pub fn hawk() -> Self {
        // staged boss feel from v2; values tuned for small slice
        Self { id: "hawk", name: "Hawk", max_hp: 34, hp: 34, atk: 11, def: 9, gold: 25, xp: 20, boss: true }
    }
    pub fn alive(&self) -> bool { self.hp > 0 }
}

#[derive(Clone, Debug)]
pub struct BattleState {
    pub enemies: Vec<Enemy>,
    pub stage: u8, // 1=crow,2=crows,3=hawk
    pub log: Vec<String>,
    pub player_turn: bool,
    pub awaiting_target: bool, // for attack target selection
    pub target_cursor: usize,
    pub finished: bool,
    pub victory: bool,
}

#[derive(Clone, Debug)]
pub struct Flags {
    pub intro_done: bool,
    pub mushy_joined: bool,
    pub has_magic_staff: bool,
    pub stage1_cleared: bool,
    pub stage2_cleared: bool,
    pub stage3_cleared: bool,
}

impl Flags {
    pub fn new() -> Self {
        Self { intro_done: false, mushy_joined: false, has_magic_staff: false, stage1_cleared: false, stage2_cleared: false, stage3_cleared: false }
    }
}

#[derive(Clone, Debug)]
pub struct DialogNode {
    pub id: &'static str,
    pub speaker: &'static str,
    pub body: &'static str,
    pub action: &'static str,
    pub art: &'static str, // sidecar art key hint (host)
    pub effect: DialogEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogEffect {
    None,
    GrantMycostaff,
    IntroBattle,
}

pub const INTRO_DIALOG: &[DialogNode] = &[
    DialogNode {
        id: "story_1",
        speaker: "Story",
        body: "One day as you are walking home you hear a commotion. You stumble upon a small magic mushroom and a crow who appear to be fighting.",
        action: "Continue",
        art: "npc.mushy",
        effect: DialogEffect::None,
    },
    DialogNode {
        id: "story_4",
        speaker: "Mushy",
        body: "Hey you! You seem like a nice person. Would you come help me deal with this pesky crow?",
        action: "Continue",
        art: "npc.mushy",
        effect: DialogEffect::None,
    },
    DialogNode {
        id: "story_5",
        speaker: "Mushy",
        body: "I have a Magic Staff embued with the Magic Spark spell. If you can figure out how to use it, we can get rid of this crow together.",
        action: "Accept Mycostaff",
        art: "npc.mushy",
        effect: DialogEffect::GrantMycostaff,
    },
    DialogNode {
        id: "story_6",
        speaker: "Mushy",
        body: "Great! Now let's show this crow who is boss around here.",
        action: "Continue",
        art: "npc.mushy",
        effect: DialogEffect::IntroBattle,
    },
];

#[derive(Clone, Debug)]
pub struct Game {
    pub phase: Phase,
    pub rng: Rng,
    pub player: Player,
    pub party: Vec<Companion>,
    pub flags: Flags,
    pub menu_cursor: usize,
    pub name_cursor: usize,
    pub fortune_cursor: usize,
    pub name_input: String,
    pub fortune: &'static str,
    pub pending_battle_stage: u8,
    pub dialog_index: usize,
    pub battle: Option<BattleState>,
    pub last_message: String,
}

pub const PLAYER_NAMES: &[&str] = &[
    "Arin","Dain","Fenn","Garen","Ivo","Kael","Kori","Lior","Nico","Nox","Paz","Orin","Quin","Rook","Sage","Sol"
];
pub const GAL_NAMES: &[&str] = &[
    "Arin","Cora","Elow","Hira","Jora","Kori","Lior","Lyra","Mira","Nico","Pella","Paz","Sage","Sera","Sol","Taro"
];
pub const FORTUNES: &[(&str, i32)] = &[
    ("Penniless (0 GP)", 0),
    ("Well-Off (100 GP)", 100),
    ("Wealthy (200 GP)", 200),
];

#[derive(Clone, Debug)]
pub struct Action {
    pub id: String,
    pub keys: Vec<String>,
    pub desc: String,
}

impl Action {
    pub fn new(id: &str, keys: &[&str], desc: &str) -> Self {
        Self {
            id: id.to_string(),
            keys: keys.iter().map(|s| s.to_string()).collect(),
            desc: desc.to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Output {
    pub screen: String,
    pub title: String,
    pub text: String,
    pub actions: Vec<Action>,
    pub log: Vec<String>,
    pub state: ViewState,
}

#[derive(Clone, Debug)]
pub struct ViewState {
    pub phase: String,
    pub player_name: String,
    pub hp: i32,
    pub max_hp: i32,
    pub mp: i32,
    pub max_mp: i32,
    pub gold: i32,
    pub location: String,
}

#[derive(Clone, Debug)]
pub enum Input {
    Start { seed: u32 },
    Key(String),
    Text(String),
    /// Direct action selection by action id (e.g. from manifest).
    Action(String),
    Unknown(String),
}

pub fn parse_input(line: &str) -> Input {
    let s = line.trim();
    if s.is_empty() {
        return Input::Unknown(String::new());
    }
    // simple text form
    if !s.starts_with('{') {
        let lower = s.to_ascii_lowercase();
        if lower == "up" || lower == "down" || lower == "left" || lower == "right" || lower == "enter" || lower == "a" || lower == "s" || lower == "b" || lower == "back" || lower == "confirm" || lower == "esc" || lower == "escape" || lower == "backspace" {
            let key = match lower.as_str() { "confirm" => "enter", "back" | "b" => "s", "escape" => "esc", x => x };
            return Input::Key(key.to_string());
        }
        if lower.starts_with("start") {
            let seed = lower.split_whitespace().nth(1).and_then(parse_u32).unwrap_or(42);
            return Input::Start { seed };
        }
        // numeric direct selection (1,2,3,...)
        if is_number_token(&lower) {
            return Input::Key(lower);
        }
        // treat as text (name input convenience) / action id fallback
        // If it looks like a simple action id token, expose as Action too? Keep as Text for name safety.
        return Input::Text(s.to_string());
    }
    // minimal JSON parse
    let cmd = json_get_str(s, "cmd").unwrap_or_default();
    match cmd.as_str() {
        "start" => {
            let seed = json_get_u32(s, "seed").unwrap_or(42);
            Input::Start { seed }
        }
        "key" => {
            let key = json_get_str(s, "key").unwrap_or_default().to_ascii_lowercase();
            let key = match key.as_str() { "confirm" => "enter".to_string(), "back" => "s".to_string(), "escape" => "esc".to_string(), other => other.to_string() };
            Input::Key(key)
        }
        "text" => {
            let text = json_get_str(s, "text").unwrap_or_default();
            Input::Text(text)
        }
        "action" => {
            let id = json_get_str(s, "id").or_else(|| json_get_str(s, "action")).unwrap_or_default();
            Input::Action(id)
        }
        _ => {
            // maybe {"key":"down"} without cmd
            if let Some(k) = json_get_str(s, "key") {
                return Input::Key(k.to_ascii_lowercase());
            }
            if let Some(id) = json_get_str(s, "action").or_else(|| json_get_str(s, "id")) {
                return Input::Action(id);
            }
            Input::Unknown(s.to_string())
        }
    }
}

fn is_number_token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_u32(s: &str) -> Option<u32> {
    let mut n: u32 = 0;
    let mut any = false;
    for b in s.bytes() {
        if b >= b'0' && b <= b'9' {
            any = true;
            n = n.saturating_mul(10).saturating_add((b - b'0') as u32);
        } else {
            return None;
        }
    }
    if any { Some(n) } else { None }
}

fn parse_usize(s: &str) -> Option<usize> {
    let mut n: usize = 0;
    let mut any = false;
    for b in s.bytes() {
        if b >= b'0' && b <= b'9' {
            any = true;
            n = n.saturating_mul(10).saturating_add((b - b'0') as usize);
        } else {
            return None;
        }
    }
    if any { Some(n) } else { None }
}

fn json_get_str(src: &str, key: &str) -> Option<String> {
    // looks for "key":"value" or "key": "value"
    let needle = fmt!("\"{}\"", key);
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon+1..].trim_start();
    if after.starts_with('"') {
        let mut out = String::new();
        let mut esc = false;
        for ch in after[1..].chars() {
            if esc {
                out.push(ch);
                esc = false;
                continue;
            }
            if ch == '\\' { esc = true; continue; }
            if ch == '"' { break; }
            out.push(ch);
        }
        Some(out)
    } else {
        // bare token / number
        let mut out = String::new();
        for ch in after.chars() {
            if ch == ',' || ch == '}' || ch == ']' || ch.is_whitespace() { break; }
            out.push(ch);
        }
        if out.is_empty() { None } else { Some(out) }
    }
}

fn json_get_u32(src: &str, key: &str) -> Option<u32> {
    let v = json_get_str(src, key)?;
    parse_u32(&v)
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

impl Output {
    pub fn to_json_line(&self) -> String {
        let mut s = String::new();
        s.push_str("{\"type\":\"view\"");
        s.push_str(",\"screen\":\"");
        s.push_str(&json_escape(&self.screen));
        s.push_str("\",\"title\":\"");
        s.push_str(&json_escape(&self.title));
        s.push_str("\",\"text\":\"");
        s.push_str(&json_escape(&self.text));
        s.push_str("\",\"actions\":[");
        for (i, a) in self.actions.iter().enumerate() {
            if i > 0 { s.push(','); }
            s.push_str("{\"id\":\"");
            s.push_str(&json_escape(&a.id));
            s.push_str("\",\"keys\":[");
            for (j, k) in a.keys.iter().enumerate() {
                if j > 0 { s.push(','); }
                s.push('"');
                s.push_str(&json_escape(k));
                s.push('"');
            }
            s.push_str("],\"desc\":\"");
            s.push_str(&json_escape(&a.desc));
            s.push_str("\"}");
        }
        s.push_str("],\"log\":[");
        for (i, l) in self.log.iter().enumerate() {
            if i > 0 { s.push(','); }
            s.push('"'); s.push_str(&json_escape(l)); s.push('"');
        }
        s.push_str("],\"state\":{");
        s.push_str("\"phase\":\""); s.push_str(&json_escape(&self.state.phase)); s.push_str("\"");
        s.push_str(",\"player_name\":\""); s.push_str(&json_escape(&self.state.player_name)); s.push_str("\"");
        s.push_str(",\"hp\":"); s.push_str(&self.state.hp.to_string());
        s.push_str(",\"max_hp\":"); s.push_str(&self.state.max_hp.to_string());
        s.push_str(",\"mp\":"); s.push_str(&self.state.mp.to_string());
        s.push_str(",\"max_mp\":"); s.push_str(&self.state.max_mp.to_string());
        s.push_str(",\"gold\":"); s.push_str(&self.state.gold.to_string());
        s.push_str(",\"location\":\""); s.push_str(&json_escape(&self.state.location)); s.push_str("\"");
        s.push_str("}}");
        s
    }
}

impl Game {
    pub fn new(seed: u32) -> Self {
        Self {
            phase: Phase::Title,
            rng: Rng::new(seed),
            player: Player::new("Guy", "Arin".to_string()),
            party: Vec::new(),
            flags: Flags::new(),
            menu_cursor: 0,
            name_cursor: 0,
            fortune_cursor: 1,
            name_input: String::new(),
            fortune: "Well-Off (100 GP)",
            pending_battle_stage: 1,
            dialog_index: 0,
            battle: None,
            last_message: "Welcome to Lokarta (textcore).".to_string(),
        }
    }

    fn view_state(&self) -> ViewState {
        let loc = match self.phase {
            Phase::Town | Phase::Shop => "Town",
            Phase::Forest | Phase::Battle => "Forest",
            Phase::Dialog => "Forest",
            _ => "Title",
        };
        ViewState {
            phase: phase_name(&self.phase).to_string(),
            player_name: self.player.name.clone(),
            hp: self.player.hp,
            max_hp: self.player.max_hp,
            mp: self.player.mp,
            max_mp: self.player.max_mp,
            gold: self.player.gold,
            location: loc.to_string(),
        }
    }

    fn make_output(&self, title: &str, text: String, actions: Vec<Action>, log: Vec<String>) -> Output {
        Output {
            screen: phase_name(&self.phase).to_string(),
            title: title.to_string(),
            text,
            actions,
            log,
            state: self.view_state(),
        }
    }

    pub fn start_output(&self) -> Output {
        self.render()
    }

    pub fn step(&mut self, input: Input) -> Output {
        match input {
            Input::Start { seed } => {
                *self = Game::new(seed);
                self.last_message = fmt!("New game started (seed={}).", seed);
                self.render()
            }
            Input::Key(key) => self.handle_key(&key),
            Input::Action(id) => self.handle_action(&id),
            Input::Text(text) => self.handle_text(&text),
            Input::Unknown(_) => {
                let mut out = self.render();
                out.log.push("Unknown input. Use a listed number, action id, or JSONL key/text/start command.".to_string());
                out
            }
        }
    }

    fn handle_text(&mut self, text: &str) -> Output {
        match self.phase {
            Phase::NameInput => {
                let mut t = text.trim().to_string();
                if t.len() > 16 { t.truncate(16); }
                if !t.is_empty() {
                    self.name_input = t;
                }
                self.render()
            }
            _ => {
                let trimmed = text.trim();
                let lower = trimmed.to_ascii_lowercase();
                if ["up","down","left","right","enter","a","s","b","back","confirm","esc","escape","backspace"].contains(&lower.as_str()) {
                    return self.handle_key(match lower.as_str() { "confirm"=>"enter", "back"|"b"=>"s", "escape"=>"esc", x=>x });
                }
                if lower.starts_with("start") {
                    return self.step(parse_input(trimmed));
                }
                if is_number_token(&lower) {
                    return self.handle_key(&lower);
                }
                if self.try_action_id(&lower) {
                    return self.handle_action(&lower);
                }
                let mut out = self.render();
                out.log.push("Input ignored. Use a listed number, action id, or command.".to_string());
                out
            }
        }
    }
}

fn phase_name(p: &Phase) -> &'static str {
    match p {
        Phase::Title => "title",
        Phase::ChooseAdventurer => "choose_adventurer",
        Phase::NameSelect => "name_select",
        Phase::NameInput => "name_input",
        Phase::FortuneSelect => "fortune_select",
        Phase::Confirm => "confirm",
        Phase::Dialog => "dialog",
        Phase::Town => "town",
        Phase::Forest => "forest",
        Phase::Shop => "shop",
        Phase::Battle => "battle",
        Phase::Victory => "victory",
        Phase::GameOver => "game_over",
    }
}

impl Game {
    fn try_action_id(&self, id: &str) -> bool {
        // Accept known action ids for current phase.
        let ids: &[&str] = match self.phase {
            Phase::Title => &["confirm","start_seed","begin","new_game","start"],
            Phase::ChooseAdventurer => &["choose_guy","choose_gal","back","guy","gal"],
            Phase::NameSelect => &["back"], // numbered names handled separately; custom handled
            Phase::NameInput => &["confirm","backspace","back"],
            Phase::FortuneSelect => &["back"],
            Phase::Confirm => &["confirm","back","begin"],
            Phase::Dialog => &["confirm","continue"],
            Phase::Town => &["town_forest","town_shop","town_inn","town_status","status"],
            Phase::Forest => &["forest_seek","forest_potion","forest_ether","forest_town","back","status"],
            Phase::Shop => &["shop_potion","shop_ether","shop_leave","back"],
            Phase::Battle => &["back","cancel"],
            Phase::Victory => &["confirm","continue"],
            Phase::GameOver => &["confirm","continue","start_seed"],
        };
        if ids.contains(&id) { return true; }
        // dynamic name select / fortune / battle actions
        match self.phase {
            Phase::NameSelect => {
                // name_1..name_9 or custom
                if id == "custom" || id == "name_custom" { return true; }
                if let Some(n) = id.strip_prefix("name_") { return n.parse::<usize>().is_ok(); }
                false
            }
            Phase::FortuneSelect => {
                if let Some(n) = id.strip_prefix("fortune_") { return n.parse::<usize>().is_ok(); }
                false
            }
            Phase::Battle => {
                if let Some(n) = id.strip_prefix("target_") { return n.parse::<usize>().is_ok(); }
                if let Some(n) = id.strip_prefix("cmd_") { return !n.is_empty(); }
                matches!(id, "attack" | "defend" | "magic" | "spark" | "potion" | "ether" | "flee" | "confirm" | "continue")
            }
            _ => false,
        }
    }

    fn handle_action(&mut self, id: &str) -> Output {
        let id = id.trim().to_ascii_lowercase();
        // Map some action ids to numeric/key equivalents per phase for unified handling.
        match self.phase {
            Phase::Title => match id.as_str() {
                "confirm"|"begin"|"new_game"|"start" => return self.key_title("1"),
                "start_seed" => { let mut out = self.render(); out.log.push("Use: start <seed>".to_string()); return out; }
                _ => {}
            },
            Phase::ChooseAdventurer => match id.as_str() {
                "choose_guy"|"guy" => return self.key_choose_adventurer("1"),
                "choose_gal"|"gal" => return self.key_choose_adventurer("2"),
                "back" => return self.key_choose_adventurer("0"),
                _ => {}
            },
            Phase::NameSelect => {
                if id == "back" { return self.key_name_select("0"); }
                if id == "custom" || id == "name_custom" {
                    let n = self.name_options().len();
                    return self.key_name_select(&n.to_string());
                }
                if let Some(n) = id.strip_prefix("name_") { return self.key_name_select(n); }
            }
            Phase::NameInput => match id.as_str() {
                "confirm" => return self.key_name_input("enter"),
                "backspace" => return self.key_name_input("backspace"),
                "back" => return self.key_name_input("esc"),
                _ => {}
            },
            Phase::FortuneSelect => {
                if id == "back" { return self.key_fortune_select("0"); }
                if let Some(n) = id.strip_prefix("fortune_") { return self.key_fortune_select(n); }
            }
            Phase::Confirm => match id.as_str() {
                "confirm"|"begin" => return self.key_confirm("1"),
                "back" => return self.key_confirm("0"),
                _ => {}
            },
            Phase::Dialog => match id.as_str() {
                "confirm"|"continue" => return self.key_dialog("1"),
                _ => {}
            },
            Phase::Town => match id.as_str() {
                "town_forest" => return self.key_town("1"),
                "town_shop" => return self.key_town("2"),
                "town_inn" => return self.key_town("3"),
                "town_status"|"status" => return self.key_town("4"),
                _ => {}
            },
            Phase::Forest => match id.as_str() {
                "forest_seek" => return self.key_forest("1"),
                "forest_potion" => return self.key_forest("2"),
                "forest_ether" => return self.key_forest("3"),
                "forest_town"|"back" => return self.key_forest("4"),
                "status" => return self.key_forest("5"),
                _ => {}
            },
            Phase::Shop => match id.as_str() {
                "shop_potion" => return self.key_shop("1"),
                "shop_ether" => return self.key_shop("2"),
                "shop_leave"|"back" => return self.key_shop("3"),
                _ => {}
            },
            Phase::Battle => match id.as_str() {
                "attack" => return self.key_battle("1"),
                "defend" => return self.key_battle("2"),
                "magic"|"spark" => return self.key_battle("3"),
                "potion" => return self.key_battle("potion"),
                "ether" => return self.key_battle("ether"),
                "flee" => return self.key_battle("flee"),
                "back"|"cancel" => return self.key_battle("0"),
                "confirm"|"continue" => return self.key_battle("enter"),
                _ => {
                    if let Some(n) = id.strip_prefix("target_") { return self.key_battle(n); }
                    if let Some(n) = id.strip_prefix("cmd_") { return self.key_battle(n); }
                }
            },
            Phase::Victory => match id.as_str() {
                "confirm"|"continue" => return self.key_victory("1"),
                _ => {}
            },
            Phase::GameOver => match id.as_str() {
                "confirm"|"continue" => return self.key_game_over("1"),
                "start_seed" => { let mut out = self.render(); out.log.push("Use: start <seed>".to_string()); return out; }
                _ => {}
            },
        }
        // Fallback: if it's a number, treat as key
        if is_number_token(&id) { return self.handle_key(&id); }
        let mut out = self.render();
        out.log.push(fmt!("Unknown action: {}", id));
        out
    }

    fn handle_key(&mut self, key: &str) -> Output {
        let k = key.trim().to_ascii_lowercase();
        match self.phase {
            Phase::Title => self.key_title(&k),
            Phase::ChooseAdventurer => self.key_choose_adventurer(&k),
            Phase::NameSelect => self.key_name_select(&k),
            Phase::NameInput => self.key_name_input(&k),
            Phase::FortuneSelect => self.key_fortune_select(&k),
            Phase::Confirm => self.key_confirm(&k),
            Phase::Dialog => self.key_dialog(&k),
            Phase::Town => self.key_town(&k),
            Phase::Forest => self.key_forest(&k),
            Phase::Shop => self.key_shop(&k),
            Phase::Battle => self.key_battle(&k),
            Phase::Victory => self.key_victory(&k),
            Phase::GameOver => self.key_game_over(&k),
        }
    }

    fn key_title(&mut self, k: &str) -> Output {
        match k {
            "1" | "enter" | "a" | "confirm" | "start" => {
                self.phase = Phase::ChooseAdventurer;
                self.last_message = "Choose your adventurer.".to_string();
            }
            _ => {}
        }
        self.render()
    }

    fn key_choose_adventurer(&mut self, k: &str) -> Output {
        let options = ["Guy", "Gal"];
        match k {
            "1" | "2" => {
                let idx = if k == "1" { 0 } else { 1 };
                let arch = options[idx];
                self.player = Player::new(arch, self.player.name.clone());
                self.phase = Phase::NameSelect;
                self.last_message = "Pick a name.".to_string();
            }
            "0" | "s" | "back" | "esc" => { self.phase = Phase::Title; }
            _ => {}
        }
        self.render()
    }

    fn name_options(&self) -> Vec<String> {
        let base: &[&str] = if self.player.archetype == "Gal" { GAL_NAMES } else { PLAYER_NAMES };
        let mut v: Vec<String> = base.iter().take(8).map(|s| s.to_string()).collect();
        v.push("Custom...".to_string());
        v
    }

    fn key_name_select(&mut self, k: &str) -> Output {
        let opts = self.name_options();
        match k {
            "0" | "s" | "back" | "esc" => { self.phase = Phase::ChooseAdventurer; }
            _ => {
                if let Some(n) = parse_usize(k) {
                    if n >= 1 && n <= opts.len() {
                        let idx = n - 1;
                        if idx + 1 == opts.len() {
                            self.name_input = String::new();
                            self.phase = Phase::NameInput;
                            self.last_message = "Type a name, then press Enter.".to_string();
                        } else {
                            self.player.name = opts[idx].clone();
                            self.phase = Phase::FortuneSelect;
                            self.last_message = "Choose your fortune.".to_string();
                        }
                    }
                }
            }
        }
        self.render()
    }

    fn key_name_input(&mut self, k: &str) -> Output {
        match k {
            "enter" => {
                let mut name = self.name_input.trim().to_string();
                if name.is_empty() { name = "Hero".to_string(); }
                if name.len() > 16 { name.truncate(16); }
                self.player.name = name;
                self.phase = Phase::FortuneSelect;
                self.last_message = "Choose your fortune.".to_string();
            }
            "escape" | "esc" => { self.phase = Phase::NameSelect; }
            "backspace" => { self.name_input.pop(); }
            _ => {
                // allow single char appends via key for convenience (letters/numbers/spaces)
                // note: 'a' and 's' are letters here (name typing), so don't treat as confirm/back.
                if k.len() == 1 {
                    let ch = k.chars().next().unwrap();
                    if (ch.is_ascii_alphanumeric() || ch == ' ' || ch == '-' || ch == '_') && self.name_input.len() < 16 {
                        let up = if self.name_input.is_empty() { ch.to_ascii_uppercase() } else { ch };
                        self.name_input.push(up);
                    }
                }
            }
        }
        self.render()
    }

    fn key_fortune_select(&mut self, k: &str) -> Output {
        match k {
            "0" | "s" | "back" | "esc" => { self.phase = Phase::NameSelect; }
            _ => {
                if let Some(n) = parse_usize(k) {
                    if n >= 1 && n <= FORTUNES.len() {
                        let idx = n - 1;
                        let (label, gold) = FORTUNES[idx];
                        self.fortune = label;
                        self.player.gold = gold;
                        self.player.potions = if gold >= 100 { 2 } else { 1 };
                        self.player.ethers = if gold >= 200 { 1 } else { 0 };
                        self.phase = Phase::Confirm;
                        self.last_message = "Ready to begin?".to_string();
                    }
                }
            }
        }
        self.render()
    }

    fn key_confirm(&mut self, k: &str) -> Output {
        match k {
            "1" | "enter" | "a" | "confirm" => {
                self.flags.intro_done = true;
                self.dialog_index = 0;
                self.phase = Phase::Dialog;
                self.last_message = "A story begins...".to_string();
            }
            "0" | "s" | "back" | "esc" => { self.phase = Phase::FortuneSelect; }
            _ => {}
        }
        self.render()
    }

    fn current_dialog(&self) -> Option<&'static DialogNode> {
        INTRO_DIALOG.get(self.dialog_index)
    }

    fn apply_dialog_effect(&mut self, effect: DialogEffect) {
        match effect {
            DialogEffect::None => {}
            DialogEffect::GrantMycostaff => {
                self.flags.has_magic_staff = true;
                // Story beat grants the staff/spark and Mushy joins for the coming battle.
                if !self.flags.mushy_joined {
                    self.flags.mushy_joined = true;
                    self.party.push(Companion::mushy());
                }
                self.last_message = "You received the Mycostaff! You can now use Magic (Spark). Mushy joins you.".to_string();
            }
            DialogEffect::IntroBattle => {
                // Ensure party/state are ready, then go straight into the first crow battle.
                if !self.flags.mushy_joined {
                    self.flags.mushy_joined = true;
                    self.party.push(Companion::mushy());
                }
                self.flags.has_magic_staff = true;
                self.start_battle(1);
            }
        }
    }

    fn key_dialog(&mut self, k: &str) -> Output {
        match k {
            "1" | "enter" | "a" | "confirm" | "continue" => {
                let effect = self.current_dialog().map(|n| n.effect).unwrap_or(DialogEffect::None);
                // Apply effect. IntroBattle effect transitions phase itself.
                if effect == DialogEffect::IntroBattle {
                    self.apply_dialog_effect(effect);
                    return self.render();
                }
                self.apply_dialog_effect(effect);
                self.dialog_index += 1;
                if self.dialog_index >= INTRO_DIALOG.len() {
                    // Fallback: should not happen because last node triggers IntroBattle.
                    if !self.flags.stage1_cleared {
                        self.start_battle(1);
                    } else {
                        self.phase = Phase::Forest;
                    }
                    return self.render();
                }
                // keep phase Dialog
                self.phase = Phase::Dialog;
            }
            _ => {}
        }
        self.render()
    }

    fn key_victory(&mut self, k: &str) -> Output {
        if k == "enter" || k == "a" {
            *self = Game::new(self.rng.next_u32());
            self.last_message = "Back to title.".to_string();
        }
        self.render()
    }

    fn key_game_over(&mut self, k: &str) -> Output {
        if k == "enter" || k == "a" {
            let seed = self.rng.next_u32();
            *self = Game::new(seed);
            self.last_message = "Back to title.".to_string();
        }
        self.render()
    }
}

impl Game {
    fn key_town(&mut self, k: &str) -> Output {
        match k {
            "1" => { self.phase = Phase::Forest; self.last_message = "You enter the forest.".to_string(); }
            "2" => { self.phase = Phase::Shop; self.last_message = "Shopkeeper: \"Take a look.\"".to_string(); }
            "3" => {
                if self.player.gold >= 5 {
                    self.player.gold -= 5;
                    self.player.hp = self.player.max_hp;
                    self.player.mp = self.player.max_mp;
                    for c in &mut self.party { c.hp = c.max_hp; c.mp = c.max_mp; }
                    self.last_message = "You rest at the inn. HP/MP fully restored.".to_string();
                } else {
                    self.last_message = "Not enough gold to rest.".to_string();
                }
            }
            "4" => { self.last_message = self.status_line(); }
            _ => {}
        }
        self.render()
    }

    fn key_forest(&mut self, k: &str) -> Output {
        match k {
            "1" => { self.start_next_battle(); }
            "2" => { self.use_potion_field(); }
            "3" => { self.use_ether_field(); }
            "4" | "0" | "s" | "back" | "esc" => { self.phase = Phase::Town; self.last_message = "You return to town.".to_string(); }
            "5" => { self.last_message = self.status_line(); }
            _ => {}
        }
        self.render()
    }

    fn key_shop(&mut self, k: &str) -> Output {
        match k {
            "1" => {
                if self.player.gold >= 10 { self.player.gold -= 10; self.player.potions += 1; self.last_message = "Bought a Potion.".to_string(); }
                else { self.last_message = "Not enough gold.".to_string(); }
            }
            "2" => {
                if self.player.gold >= 15 { self.player.gold -= 15; self.player.ethers += 1; self.last_message = "Bought an Ether.".to_string(); }
                else { self.last_message = "Not enough gold.".to_string(); }
            }
            "3" | "0" | "s" | "back" | "esc" => { self.phase = Phase::Town; self.last_message = "You leave the shop.".to_string(); }
            _ => {}
        }
        self.render()
    }

    fn status_line(&self) -> String {
        let mut s = fmt!("{} Lv{} HP {}/{} MP {}/{} ATK {} DEF {} Gold {} Potions {} Ethers {}",
            self.player.name, self.player.level, self.player.hp, self.player.max_hp, self.player.mp, self.player.max_mp,
            self.player.atk, self.player.def, self.player.gold, self.player.potions, self.player.ethers);
        for c in &self.party {
            s.push_str(&fmt!(" | {} HP {}/{} MP {}/{}", c.name, c.hp, c.max_hp, c.mp, c.max_mp));
        }
        s
    }

    fn use_potion_field(&mut self) {
        if self.player.potions <= 0 { self.last_message = "No potions.".to_string(); return; }
        if self.player.hp >= self.player.max_hp { self.last_message = "HP is already full.".to_string(); return; }
        self.player.potions -= 1;
        let heal = 10;
        self.player.hp = core::cmp::min(self.player.max_hp, self.player.hp + heal);
        self.last_message = fmt!("{} used a Potion and recovered HP.", self.player.name);
    }
    fn use_ether_field(&mut self) {
        if self.player.ethers <= 0 { self.last_message = "No ethers.".to_string(); return; }
        if self.player.mp >= self.player.max_mp { self.last_message = "MP is already full.".to_string(); return; }
        self.player.ethers -= 1;
        let heal = 6;
        self.player.mp = core::cmp::min(self.player.max_mp, self.player.mp + heal);
        self.last_message = fmt!("{} used an Ether and recovered MP.", self.player.name);
    }
}


impl Game {
    fn start_next_battle(&mut self) {
        let stage = if !self.flags.stage1_cleared { 1 } else if !self.flags.stage2_cleared { 2 } else if !self.flags.stage3_cleared { 3 } else { 2 }; // repeat stage2 if postgame
        self.start_battle(stage);
    }

    fn start_battle(&mut self, stage: u8) {
        let enemies: Vec<Enemy> = match stage {
            1 => vec![Enemy::baby_crow()],
            2 => vec![Enemy::baby_crow(), Enemy::baby_crow_strong(), Enemy::baby_crow()],
            3 => vec![Enemy::hawk()],
            _ => vec![Enemy::baby_crow()],
        };
        let msg = match stage {
            1 => "A Baby Crow flutters into view!".to_string(),
            2 => "Three Baby Crows swoop in!".to_string(),
            3 => "A Hawk descends from the sky!".to_string(),
            _ => "Monsters appear!".to_string(),
        };
        self.battle = Some(BattleState {
            enemies,
            stage,
            log: vec![msg.clone()],
            player_turn: true,
            awaiting_target: false,
            target_cursor: 0,
            finished: false,
            victory: false,
        });
        self.pending_battle_stage = stage;
        self.phase = Phase::Battle;
        self.menu_cursor = 0;
        self.last_message = msg;
    }

    fn battle(&self) -> &BattleState {
        self.battle.as_ref().unwrap()
    }
    fn battle_mut(&mut self) -> &mut BattleState {
        self.battle.as_mut().unwrap()
    }

    fn key_battle(&mut self, k: &str) -> Output {
        if self.battle.is_none() { self.phase = Phase::Forest; return self.render(); }
        // if finished, confirm to continue
        let (finished, victory) = { let b = self.battle(); (b.finished, b.victory) };
        if finished {
            if k == "enter" || k == "a" || k == "1" || k == "confirm" || k == "continue" {
                return self.finish_battle(victory);
            }
            return self.render();
        }
        let awaiting_target = self.battle().awaiting_target;
        if awaiting_target {
            return self.key_battle_target(k);
        }
        // direct command selection by number or name
        let options = self.battle_options();
        // numeric selection
        if let Some(n) = parse_usize(k) {
            if n >= 1 && n <= options.len() {
                let choice = options[n - 1].clone();
                self.do_battle_choice(&choice);
                return self.render();
            }
        }
        // named selection
        let choice = match k {
            "attack" => Some("Attack"),
            "defend" => Some("Defend"),
            "magic" | "spark" => Some("Magic (Spark 2MP)"),
            "potion" => Some("Item (Potion)"),
            "ether" => Some("Item (Ether)"),
            "flee" | "run" => Some("Flee"),
            _ => None,
        };
        if let Some(c) = choice {
            // only allow if present in options (ether may not be listed)
            if options.iter().any(|o| o == c) {
                self.do_battle_choice(c);
            }
        }
        self.render()
    }

    fn battle_options(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        v.push("Attack".to_string());
        v.push("Defend".to_string());
        if self.flags.has_magic_staff {
            v.push("Magic (Spark 2MP)".to_string());
        }
        v.push("Item (Potion)".to_string());
        if self.player.ethers > 0 { v.push("Item (Ether)".to_string()); }
        v.push("Flee".to_string());
        v
    }

    fn living_enemy_indices(&self) -> Vec<usize> {
        let b = self.battle();
        let mut v = Vec::new();
        for (i, e) in b.enemies.iter().enumerate() { if e.alive() { v.push(i); } }
        v
    }

    fn key_battle_target(&mut self, k: &str) -> Output {
        let living = self.living_enemy_indices();
        if living.is_empty() { self.battle_mut().awaiting_target = false; return self.render(); }
        match k {
            "0" | "s" | "back" | "esc" | "cancel" => {
                self.battle_mut().awaiting_target = false;
                self.last_message = "Choose a command.".to_string();
            }
            _ => {
                if let Some(n) = parse_usize(k) {
                    if n >= 1 && n <= living.len() {
                        let target = living[n - 1];
                        self.battle_mut().awaiting_target = false;
                        self.player_attack(target);
                        self.after_player_action();
                    }
                }
            }
        }
        self.render()
    }

    fn do_battle_choice(&mut self, choice: &str) {
        self.player.defending = false;
        match choice {
            "Attack" => {
                let living = self.living_enemy_indices();
                if living.is_empty() { return; }
                if living.len() == 1 {
                    let t = living[0];
                    self.player_attack(t);
                    self.after_player_action();
                } else {
                    self.battle_mut().awaiting_target = true;
                    self.battle_mut().target_cursor = living[0];
                    self.last_message = "Choose a target.".to_string();
                }
            }
            "Defend" => {
                self.player.defending = true;
                self.push_battle_log(fmt!("{} defends.", self.player.name));
                self.after_player_action();
            }
            "Magic (Spark 2MP)" => {
                if self.player.mp < 2 {
                    self.last_message = "Not enough MP.".to_string();
                    self.push_battle_log("Not enough MP.".to_string());
                    return;
                }
                self.player.mp -= 2;
                let living = self.living_enemy_indices();
                if let Some(&t) = living.first() {
                    let dmg = self.rng.range(6, 10) + self.player.level;
                    let e = &mut self.battle_mut().enemies[t];
                    e.hp -= dmg;
                    let ename = e.name;
                    let hp = e.hp;
                    let msg = fmt!("{} casts Spark on {} for {} damage!", self.player.name, ename, dmg);
                    self.push_battle_log(msg.clone());
                    self.last_message = msg;
                    if hp <= 0 { self.push_battle_log(fmt!("{} is defeated!", ename)); }
                }
                self.after_player_action();
            }
            "Item (Potion)" => {
                self.use_potion_battle();
            }
            "Item (Ether)" => {
                self.use_ether_battle();
            }
            "Flee" => {
                if self.battle().stage == 3 {
                    self.push_battle_log("Can't flee from the Hawk!".to_string());
                    self.last_message = "Can't flee from the Hawk!".to_string();
                } else {
                    let ok = self.rng.chance(60);
                    if ok {
                        self.push_battle_log("You fled!".to_string());
                        let b = self.battle_mut();
                        b.finished = true; b.victory = false;
                        self.last_message = "You fled back to the forest.".to_string();
                        // mark as flee special via stage 0? handle in finish
                        self.battle_mut().stage = 99; // flee marker
                    } else {
                        self.push_battle_log("Couldn't flee!".to_string());
                        self.last_message = "Couldn't flee!".to_string();
                        self.after_player_action();
                    }
                }
            }
            _ => {}
        }
    }

    fn player_attack(&mut self, target: usize) {
        let dmg = self.calc_damage(self.player.atk, self.battle().enemies[target].def, false);
        let e = &mut self.battle_mut().enemies[target];
        e.hp -= dmg;
        let ename = e.name;
        let hp = e.hp;
        let msg = fmt!("{} attacks {} for {} damage!", self.player.name, ename, dmg);
        self.push_battle_log(msg.clone());
        self.last_message = msg;
        if hp <= 0 { self.push_battle_log(fmt!("{} is defeated!", ename)); }
    }

    fn use_potion_battle(&mut self) {
        if self.player.potions <= 0 { self.last_message = "No potions.".to_string(); return; }
        self.player.potions -= 1;
        let heal = 10;
        let before = self.player.hp;
        self.player.hp = core::cmp::min(self.player.max_hp, self.player.hp + heal);
        let got = self.player.hp - before;
        let msg = fmt!("{} uses a Potion (+{} HP).", self.player.name, got);
        self.push_battle_log(msg.clone());
        self.last_message = msg;
        self.after_player_action();
    }
    fn use_ether_battle(&mut self) {
        if self.player.ethers <= 0 { self.last_message = "No ethers.".to_string(); return; }
        self.player.ethers -= 1;
        let heal = 6;
        let before = self.player.mp;
        self.player.mp = core::cmp::min(self.player.max_mp, self.player.mp + heal);
        let got = self.player.mp - before;
        let msg = fmt!("{} uses an Ether (+{} MP).", self.player.name, got);
        self.push_battle_log(msg.clone());
        self.last_message = msg;
        self.after_player_action();
    }
}

impl Game {
    fn calc_damage(&mut self, atk: i32, def: i32, defending: bool) -> i32 {
        let mut dmg = atk - (def / 2) + self.rng.range(0, 2);
        if dmg < 1 { dmg = 1; }
        if defending { dmg = (dmg + 1) / 2; if dmg < 1 { dmg = 1; } }
        dmg
    }

    fn push_battle_log(&mut self, msg: String) {
        if let Some(b) = &mut self.battle {
            b.log.push(msg);
            if b.log.len() > 10 {
                let drain = b.log.len() - 10;
                b.log.drain(0..drain);
            }
        }
    }

    fn after_player_action(&mut self) {
        if self.check_battle_end() { return; }
        self.companion_act();
        if self.check_battle_end() { return; }
        self.enemies_act();
        if self.check_battle_end() { return; }
        // end of round: reset player defend flag? keep until next player choice; we reset on choice
    }

    fn companion_act(&mut self) {
        // simple Mushy AI
        let party_len = self.party.len();
        for i in 0..party_len {
            if !self.party[i].alive() { continue; }
            let living = self.living_enemy_indices();
            if living.is_empty() { return; }
            let player_low = self.player.hp <= (self.player.max_hp / 2);
            let can_heal = self.party[i].mp >= 2;
            if player_low && can_heal {
                // heal player (mushroom tea style)
                self.party[i].mp -= 2;
                let heal = 6 + self.rng.range(0, 2);
                let before = self.player.hp;
                self.player.hp = core::cmp::min(self.player.max_hp, self.player.hp + heal);
                let got = self.player.hp - before;
                let name = self.party[i].name;
                let msg = fmt!("{} uses Mushroom Tea on {} (+{} HP).", name, self.player.name, got);
                self.push_battle_log(msg.clone());
                self.last_message = msg;
            } else {
                // attack random living enemy
                let pick = self.rng.range(0, (living.len() as i32) - 1) as usize;
                let t = living[pick];
                let atk = self.party[i].atk;
                let def = self.battle().enemies[t].def;
                let dmg = self.calc_damage(atk, def, false);
                let e = &mut self.battle_mut().enemies[t];
                e.hp -= dmg;
                let ename = e.name;
                let hp = e.hp;
                let cname = self.party[i].name;
                let msg = fmt!("{} attacks {} for {} damage!", cname, ename, dmg);
                self.push_battle_log(msg.clone());
                self.last_message = msg;
                if hp <= 0 { self.push_battle_log(fmt!("{} is defeated!", ename)); }
                if self.living_enemy_indices().is_empty() { return; }
            }
        }
    }

    fn enemies_act(&mut self) {
        let enemy_count = self.battle().enemies.len();
        for i in 0..enemy_count {
            if !self.battle().enemies[i].alive() { continue; }
            if !self.player.alive() { return; }
            // pick target: player (or companion if present and random)
            let target_is_player = if !self.party.iter().any(|c| c.alive()) {
                true
            } else {
                // 70% player
                self.rng.chance(70)
            };
            if target_is_player {
                let atk = self.battle().enemies[i].atk;
                let def = self.player.def;
                let defending = self.player.defending;
                let dmg = self.calc_damage(atk, def, defending);
                self.player.hp -= dmg;
                let ename = self.battle().enemies[i].name;
                let msg = if defending {
                    fmt!("{} attacks {} for {} damage (defended)!", ename, self.player.name, dmg)
                } else {
                    fmt!("{} attacks {} for {} damage!", ename, self.player.name, dmg)
                };
                self.push_battle_log(msg.clone());
                self.last_message = msg;
                if self.player.hp <= 0 {
                    self.player.hp = 0;
                    self.push_battle_log(fmt!("{} fell!", self.player.name));
                    return;
                }
            } else {
                // target a living companion
                let living_c: Vec<usize> = self.party.iter().enumerate().filter(|(_,c)| c.alive()).map(|(i,_)| i).collect();
                if living_c.is_empty() { continue; }
                let pick = self.rng.range(0, (living_c.len() as i32)-1) as usize;
                let ci = living_c[pick];
                let atk = self.battle().enemies[i].atk;
                let def = self.party[ci].def;
                let dmg = self.calc_damage(atk, def, self.party[ci].defending);
                self.party[ci].hp -= dmg;
                let ename = self.battle().enemies[i].name;
                let cname = self.party[ci].name;
                let msg = fmt!("{} attacks {} for {} damage!", ename, cname, dmg);
                self.push_battle_log(msg.clone());
                self.last_message = msg;
                if self.party[ci].hp <= 0 { self.party[ci].hp = 0; self.push_battle_log(fmt!("{} fell!", cname)); }
            }
        }
    }

    fn check_battle_end(&mut self) -> bool {
        if !self.player.alive() {
            if let Some(b) = &mut self.battle { b.finished = true; b.victory = false; }
            self.last_message = "You were defeated...".to_string();
            return true;
        }
        let all_dead = self.battle().enemies.iter().all(|e| !e.alive());
        if all_dead {
            let (gold, xp) = self.battle().enemies.iter().fold((0,0), |acc,e| (acc.0 + e.gold, acc.1 + e.xp));
            self.player.gold += gold;
            self.player.xp += xp;
            // simple level up
            let need = self.player.level * 10;
            let mut leveled = false;
            if self.player.xp >= need {
                self.player.level += 1;
                self.player.max_hp += 3;
                self.player.max_mp += 1;
                self.player.atk += 1;
                self.player.def += 1;
                self.player.hp = self.player.max_hp;
                self.player.mp = self.player.max_mp;
                leveled = true;
            }
            let msg = if leveled {
                fmt!("Victory! +{}g +{}xp. Level up to {}!", gold, xp, self.player.level)
            } else {
                fmt!("Victory! +{}g +{}xp.", gold, xp)
            };
            self.push_battle_log(msg.clone());
            self.last_message = msg;
            if let Some(b) = &mut self.battle { b.finished = true; b.victory = true; }
            return true;
        }
        false
    }

    fn finish_battle(&mut self, victory: bool) -> Output {
        let stage = self.battle().stage;
        // flee special
        if stage == 99 {
            self.battle = None;
            self.phase = Phase::Forest;
            self.menu_cursor = 0;
            self.last_message = "You slipped away into the forest.".to_string();
            return self.render();
        }
        if !victory {
            self.battle = None;
            self.phase = Phase::GameOver;
            self.last_message = "Game Over. Press Enter to return to title.".to_string();
            return self.render();
        }
        // victory progression
        match stage {
            1 => {
                self.flags.stage1_cleared = true;
                if !self.flags.mushy_joined {
                    self.flags.mushy_joined = true;
                    self.party.push(Companion::mushy());
                    self.last_message = "Mushy the mushroom joins your party! (He can use Mushroom Tea.)".to_string();
                } else {
                    self.last_message = "The crow is driven off. The forest grows quieter.".to_string();
                }
                self.battle = None;
                self.phase = Phase::Forest;
                self.menu_cursor = 0;
            }
            2 => {
                self.flags.stage2_cleared = true;
                self.player.potions += 1;
                self.last_message = "You defeated the crow pack! Found a Potion. The Hawk still lurks...".to_string();
                self.battle = None;
                self.phase = Phase::Forest;
                self.menu_cursor = 0;
            }
            3 => {
                self.flags.stage3_cleared = true;
                self.battle = None;
                self.phase = Phase::Victory;
                self.last_message = "The Hawk is defeated! The forest is safe for now.".to_string();
            }
            _ => {
                self.battle = None;
                self.phase = Phase::Forest;
                self.menu_cursor = 0;
            }
        }
        self.render()
    }
}

impl Game {
    fn render(&self) -> Output {
        match self.phase {
            Phase::Title => self.render_title(),
            Phase::ChooseAdventurer => self.render_choose_adventurer(),
            Phase::NameSelect => self.render_name_select(),
            Phase::NameInput => self.render_name_input(),
            Phase::FortuneSelect => self.render_fortune_select(),
            Phase::Confirm => self.render_confirm(),
            Phase::Dialog => self.render_dialog(),
            Phase::Town => self.render_town(),
            Phase::Forest => self.render_forest(),
            Phase::Shop => self.render_shop(),
            Phase::Battle => self.render_battle(),
            Phase::Victory => self.render_victory(),
            Phase::GameOver => self.render_game_over(),
        }
    }

    fn render_title(&self) -> Output {
        let text = String::from(
"==============================\n  LOKARTA: CROW'S CURSE\n      (textcore v2 slice)\n==============================\n\nA deterministic no_std state machine demo.\nTitle -> New Game -> Town/Forest -> Battle"
        );
        let actions = vec![
            Action::new("confirm", &["1","enter"], "Start / New Game"),
            Action::new("start_seed", &["start <seed>"], "Restart with seed (text/JSON cmd=start)"),
        ];
        self.make_output("Title", text, actions, vec![self.last_message.clone()])
    }

    fn render_choose_adventurer(&self) -> Output {
        let text = String::from("Choose your adventurer:");
        let actions = vec![
            Action::new("choose_guy", &["1"], "Choose Guy"),
            Action::new("choose_gal", &["2"], "Choose Gal"),
            Action::new("back", &["0","s"], "Back to title"),
        ];
        self.make_output("Choose Adventurer", text, actions, vec![self.last_message.clone()])
    }

    fn render_name_select(&self) -> Output {
        let opts = self.name_options();
        let text = fmt!("Adventurer: {}\nChoose a name:", self.player.archetype);
        let mut actions: Vec<Action> = Vec::new();
        for (i, o) in opts.iter().enumerate() {
            let n = (i + 1).to_string();
            if i + 1 == opts.len() {
                actions.push(Action::new("name_custom", &[&n], "Enter a custom name"));
            } else {
                let id = fmt!("name_{}", i + 1);
                let desc = fmt!("Choose name {}", o);
                actions.push(Action::new(&id, &[&n], &desc));
            }
        }
        actions.push(Action::new("back", &["0","s"], "Back"));
        self.make_output("Name Select", text, actions, vec![self.last_message.clone()])
    }

    fn render_name_input(&self) -> Output {
        let text = fmt!(
"Type your name (custom).\nCurrent: {}\n\nType a name and press Enter to confirm.\n(enter confirms, backspace deletes, esc goes back)",
            if self.name_input.is_empty() { "_" } else { &self.name_input }
        );
        let actions = vec![
            Action::new("text", &["<text>"], "Type a name and press Enter"),
            Action::new("confirm", &["enter"], "Confirm name"),
            Action::new("backspace", &["backspace"], "Delete last character"),
            Action::new("back", &["0","esc"], "Back to name list"),
        ];
        self.make_output("Custom Name", text, actions, vec![self.last_message.clone()])
    }

    fn render_fortune_select(&self) -> Output {
        let text = fmt!("Choose a fortune for {}:", self.player.name);
        let mut actions: Vec<Action> = Vec::new();
        for (i, (label, _)) in FORTUNES.iter().enumerate() {
            let n = (i + 1).to_string();
            let id = fmt!("fortune_{}", i + 1);
            actions.push(Action::new(&id, &[&n], label));
        }
        actions.push(Action::new("back", &["0","s"], "Back"));
        self.make_output("Fortune Select", text, actions, vec![self.last_message.clone()])
    }

    fn render_confirm(&self) -> Output {
        let text = fmt!(
"Begin Adventure?\n\nAdventurer: {}\nName: {}\nFortune: {}\nStarting HP: {}  MP: {}\nStarting Gold: {}  Potions: {}  Ethers: {}",
            self.player.archetype, self.player.name, self.fortune, self.player.max_hp, self.player.max_mp, self.player.gold, self.player.potions, self.player.ethers
        );
        let actions = vec![
            Action::new("confirm", &["1","enter"], "Begin adventure"),
            Action::new("back", &["0","s"], "Back to fortune"),
        ];
        self.make_output("Confirm", text, actions, vec![self.last_message.clone()])
    }

    fn render_dialog(&self) -> Output {
        let node = self.current_dialog();
        let (speaker, body, action_label, node_id) = if let Some(n) = node {
            (n.speaker, n.body, n.action, n.id)
        } else {
            ("Story", "...", "Continue", "story_end")
        };
        let text = fmt!("{}", body);
        let actions = vec![
            Action::new("confirm", &["1","enter"], action_label),
        ];
        let mut out = self.make_output(speaker, text, actions, Vec::new());
        // Keep screen as dialog, but expose node id in title for host sidecar hints.
        out.title = fmt!("{}", speaker);
        // Expose node id for host-side art/hook decisions (JSONL keeps this clean as a field? no schema change).
        // We tuck it into screen-like hint via log only in human? No - keep JSONL clean.
        // Host can detect dialog by screen=="dialog" and speaker/title.
        let _ = node_id;
        out
    }

    fn render_town(&self) -> Output {
        let text = fmt!("== Town ==\n{}\n\nWhat will you do?", self.status_line());
        let actions = vec![
            Action::new("town_forest", &["1"], "Go to Forest"),
            Action::new("town_shop", &["2"], "Shop"),
            Action::new("town_inn", &["3"], "Rest at Inn (5g)"),
            Action::new("town_status", &["4"], "Status"),
        ];
        self.make_output("Town", text, actions, vec![self.last_message.clone()])
    }

    fn render_forest(&self) -> Output {
        let hint = if !self.flags.stage1_cleared { "A baby crow lurks nearby (stage 1)."
        } else if !self.flags.stage2_cleared { "More crows gather (stage 2)."
        } else if !self.flags.stage3_cleared { "A hawk circles overhead (stage 3 boss)."
        } else { "The forest is calmer, but monsters remain." };
        let text = fmt!("== Forest ==\n{}\n{}\n\nWhat will you do?", self.status_line(), hint);
        let actions = vec![
            Action::new("forest_seek", &["1"], "Seek Monsters"),
            Action::new("forest_potion", &["2"], "Use Potion"),
            Action::new("forest_ether", &["3"], "Use Ether"),
            Action::new("forest_town", &["4","0","s"], "Return to Town"),
            Action::new("status", &["5"], "Status"),
        ];
        self.make_output("Forest", text, actions, vec![self.last_message.clone()])
    }

    fn render_shop(&self) -> Output {
        let text = fmt!("== Shop ==\nGold: {}\nPotions: {}  Ethers: {}", self.player.gold, self.player.potions, self.player.ethers);
        let actions = vec![
            Action::new("shop_potion", &["1"], "Buy Potion (10g)"),
            Action::new("shop_ether", &["2"], "Buy Ether (15g)"),
            Action::new("shop_leave", &["3","0","s"], "Leave"),
        ];
        self.make_output("Shop", text, actions, vec![self.last_message.clone()])
    }

    fn render_victory(&self) -> Output {
        let text = fmt!(
"=== VICTORY ===\n\n{} has defeated the Hawk and cleared this v2 slice!\n\nFinal: {}",
            self.player.name, self.status_line()
        );
        let actions = vec![Action::new("confirm", &["1","enter"], "Return to title")];
        self.make_output("Victory", text, actions, vec![self.last_message.clone()])
    }

    fn render_game_over(&self) -> Output {
        let text = fmt!(
"=== GAME OVER ===\n\n{} has fallen.",
            self.player.name
        );
        let actions = vec![
            Action::new("confirm", &["1","enter"], "Return to title"),
            Action::new("start_seed", &["start <seed>"], "Restart with seed"),
        ];
        self.make_output("Game Over", text, actions, vec![self.last_message.clone()])
    }
}

impl Game {
    fn render_battle(&self) -> Output {
        let b = match &self.battle {
            Some(b) => b,
            None => return self.make_output("Battle", "No battle.".to_string(), vec![Action::new("confirm",&["1","enter"],"Continue")], vec![]),
        };
        let mut text = String::new();
        let stage_name = match b.stage { 1 => "Stage 1: Baby Crow", 2 => "Stage 2: Crow Pack", 3 => "Stage 3: Hawk Boss", 99 => "Fled", _ => "Battle" };
        text.push_str(&fmt!("== Battle ({}) ==\n", stage_name));
        text.push_str("Enemies:\n");
        let living = self.living_enemy_indices();
        for idx in living.iter() {
            let e = &b.enemies[*idx];
            text.push_str(&fmt!("  - {}  HP {}/{}\n", e.name, e.hp, e.max_hp));
        }
        for e in b.enemies.iter() {
            if !e.alive() {
                text.push_str(&fmt!("  - {}  DOWN\n", e.name));
            }
        }
        text.push_str("\nParty:\n");
        text.push_str(&fmt!("  {} (You) HP {}/{} MP {}/{}  Pot:{} Eth:{} Gold:{}\n",
            self.player.name, self.player.hp, self.player.max_hp, self.player.mp, self.player.max_mp, self.player.potions, self.player.ethers, self.player.gold));
        for c in &self.party {
            let status = if c.alive() { fmt!("HP {}/{} MP {}/{}", c.hp, c.max_hp, c.mp, c.max_mp) } else { "DOWN".to_string() };
            text.push_str(&fmt!("  {} - {}\n", c.name, status));
        }

        let actions: Vec<Action>;
        if b.finished {
            text.push_str(if b.victory { "\nVictory!" } else { "\nDefeat..." });
            actions = vec![Action::new("confirm", &["1","enter"], "Continue")];
        } else if b.awaiting_target {
            text.push_str("\nSelect a target.");
            let mut acts: Vec<Action> = Vec::new();
            for (li, idx) in living.iter().enumerate() {
                let e = &b.enemies[*idx];
                let n = (li + 1).to_string();
                let id = fmt!("target_{}", li + 1);
                let desc = fmt!("Target {} (HP {}/{})", e.name, e.hp, e.max_hp);
                acts.push(Action { id, keys: vec![n], desc });
            }
            acts.push(Action::new("back", &["0","s"], "Cancel target"));
            actions = acts;
        } else {
            text.push_str("\nChoose a command.");
            let opts = self.battle_options();
            let mut acts: Vec<Action> = Vec::new();
            for (i, o) in opts.iter().enumerate() {
                let n = (i + 1).to_string();
                let (id, desc) = match o.as_str() {
                    "Attack" => ("attack".to_string(), "Attack an enemy".to_string()),
                    "Defend" => ("defend".to_string(), "Defend (reduce damage)".to_string()),
                    "Magic (Spark 2MP)" => ("magic".to_string(), "Cast Spark (2 MP)".to_string()),
                    "Item (Potion)" => ("potion".to_string(), "Use Potion".to_string()),
                    "Item (Ether)" => ("ether".to_string(), "Use Ether".to_string()),
                    "Flee" => ("flee".to_string(), "Try to flee".to_string()),
                    other => (fmt!("cmd_{}", i+1), other.to_string()),
                };
                acts.push(Action { id, keys: vec![n], desc });
            }
            actions = acts;
        }

        let mut log = b.log.clone();
        if log.is_empty() { log.push(self.last_message.clone()); }
        self.make_output("Battle", text, actions, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(game: &mut Game, k: &str) -> Output {
        game.step(Input::Key(k.to_string()))
    }

    #[test]
    fn deterministic_new_game() {
        let a = Game::new(42);
        let b = Game::new(42);
        assert_eq!(a.player.name, b.player.name);
        assert_eq!(a.rng.state, b.rng.state);
        let oa = a.start_output().to_json_line();
        let ob = b.start_output().to_json_line();
        assert_eq!(oa, ob);
    }

    #[test]
    fn onboarding_to_dialog_to_battle() {
        let mut g = Game::new(1);
        assert_eq!(phase_name(&g.phase), "title");
        key(&mut g, "1"); // -> choose adventurer
        assert_eq!(phase_name(&g.phase), "choose_adventurer");
        key(&mut g, "1"); // Guy
        assert_eq!(phase_name(&g.phase), "name_select");
        key(&mut g, "1"); // pick default name
        assert_eq!(phase_name(&g.phase), "fortune_select");
        key(&mut g, "2"); // Well-Off
        assert_eq!(phase_name(&g.phase), "confirm");
        key(&mut g, "1"); // confirm -> intro dialog
        assert_eq!(phase_name(&g.phase), "dialog");
        // story_1
        let o = g.render();
        assert_eq!(o.title, "Story");
        assert!(o.text.contains("One day as you are walking home you hear a commotion."));
        assert!(o.actions.iter().any(|a| a.id == "confirm"));
        key(&mut g, "1"); // -> story_4
        assert_eq!(phase_name(&g.phase), "dialog");
        let o = g.render();
        assert_eq!(o.title, "Mushy");
        assert!(o.text.contains("Hey you! You seem like a nice person. Would you come help me deal with this pesky crow?"));
        key(&mut g, "1"); // -> story_5
        let o = g.render();
        assert_eq!(o.title, "Mushy");
        assert!(o.text.contains("I have a Magic Staff embued with the Magic Spark spell."));
        assert!(o.actions.iter().any(|a| a.desc == "Accept Mycostaff"));
        key(&mut g, "1"); // accept staff -> story_6 (grant effect applied)
        assert!(g.flags.has_magic_staff);
        assert!(g.flags.mushy_joined);
        assert!(g.party.iter().any(|c| c.name == "Mushy"));
        let o = g.render();
        assert_eq!(o.title, "Mushy");
        assert!(o.text.contains("Great! Now let's show this crow who is boss around here."));
        key(&mut g, "1"); // -> intro battle (stage 1 crow)
        assert_eq!(phase_name(&g.phase), "battle");
        let b = g.battle.as_ref().unwrap();
        assert_eq!(b.stage, 1);
        assert_eq!(b.enemies.len(), 1);
        assert_eq!(b.enemies[0].name, "Baby Crow");
        // Spark is available because staff was granted
        let o = g.render();
        assert!(o.actions.iter().any(|a| a.id == "magic"));
    }

    #[test]
    fn battle_runs_deterministically() {
        let mut g1 = Game::new(7);
        let mut g2 = Game::new(7);
        // quick start: title -> guy -> name1 -> fortune2 -> confirm -> dialog(4 beats) -> battle
        for k in ["1","1","1","2","1"] { key(&mut g1, k); key(&mut g2, k); }
        assert_eq!(phase_name(&g1.phase), "dialog");
        for _ in 0..4 { key(&mut g1, "1"); key(&mut g2, "1"); } // story_1,4,5,6 -> battle
        assert_eq!(phase_name(&g1.phase), "battle");
        // attack until battle ends or many steps
        for _ in 0..60 {
            let o1 = key(&mut g1, "1").to_json_line();
            let o2 = key(&mut g2, "1").to_json_line();
            assert_eq!(o1, o2);
            if g1.phase != Phase::Battle { break; }
        }
        assert_eq!(phase_name(&g1.phase), phase_name(&g2.phase));
    }

    #[test]
    fn direct_action_id_and_json_action_work() {
        let mut g = Game::new(1);
        // JSON action command
        g.step(parse_input(r#"{"cmd":"action","id":"confirm"}"#));
        assert_eq!(phase_name(&g.phase), "choose_adventurer");
        // action id directly via Action input
        g.step(Input::Action("choose_gal".to_string()));
        assert_eq!(phase_name(&g.phase), "name_select");
        assert_eq!(g.player.archetype, "Gal");
        // numeric key
        key(&mut g, "2"); // second name
        assert_eq!(phase_name(&g.phase), "fortune_select");
        // action id for fortune
        g.step(Input::Action("fortune_3".to_string()));
        assert_eq!(phase_name(&g.phase), "confirm");
        assert_eq!(g.player.gold, 200);
        key(&mut g, "1"); // confirm -> intro dialog
        assert_eq!(phase_name(&g.phase), "dialog");
        // direct dialog action id
        g.step(Input::Action("confirm".to_string())); // story_1 -> story_4
        assert_eq!(phase_name(&g.phase), "dialog");
        key(&mut g, "1"); // story_4 -> story_5
        key(&mut g, "1"); // story_5 -> story_6 (grants staff)
        assert!(g.flags.has_magic_staff);
        key(&mut g, "1"); // story_6 -> intro battle
        assert_eq!(phase_name(&g.phase), "battle");
        // finish intro battle, then verify town actions still work
        if let Some(b) = g.battle.as_mut() { for e in b.enemies.iter_mut() { e.hp = 0; } b.finished = true; b.victory = true; }
        key(&mut g, "1"); // -> forest
        assert_eq!(phase_name(&g.phase), "forest");
        g.step(Input::Action("forest_town".to_string()));
        assert_eq!(phase_name(&g.phase), "town");
        // direct town action ids
        g.step(Input::Action("town_forest".to_string()));
        assert_eq!(phase_name(&g.phase), "forest");
    }

    #[test]
    fn battle_target_direct_selection() {
        let mut g = Game::new(7);
        // to town via dialog+battle path: get through intro quickly
        for k in ["1","1","1","2","1"] { key(&mut g, k); } // to dialog
        for _ in 0..4 { key(&mut g, "1"); } // dialog -> intro battle
        assert_eq!(phase_name(&g.phase), "battle");
        // finish intro battle quickly by forcing victory
        if let Some(b) = g.battle.as_mut() { for e in b.enemies.iter_mut() { e.hp = 0; } b.finished = true; b.victory = true; }
        key(&mut g, "1"); // finish battle -> forest
        assert_eq!(phase_name(&g.phase), "forest");
        // force stage 2 (multi-enemy) by clearing stage1
        g.flags.stage1_cleared = true;
        // forest seek monsters -> stage 2 (3 crows)
        key(&mut g, "1"); // seek monsters
        assert_eq!(phase_name(&g.phase), "battle");
        let b = g.battle.as_ref().unwrap();
        assert_eq!(b.enemies.len(), 3);
        // attack -> should await target because multiple enemies
        key(&mut g, "1"); // attack
        let b = g.battle.as_ref().unwrap();
        assert!(b.awaiting_target);
        // manifest should show target actions (numbers) not up/down
        let out = g.render();
        assert!(out.actions.iter().any(|a| a.id == "target_1"));
        assert!(!out.actions.iter().any(|a| a.id == "up" || a.id == "down"));
        // pick target 2
        key(&mut g, "2");
        let b = g.battle.as_ref().unwrap();
        assert!(!b.awaiting_target);
    }
}
