//! Deterministic World Maker RPG. Only accepted actions advance the state.
use crate::{
    ActionId, ActionSet, ActionSpec, Contract, ControlKind, EventSink, Game, GamePhase, Reject,
    TurnMode, Visibility,
};
use core::fmt::Write;

struct Page {
    name: &'static str,
    body: &'static str,
    routes: &'static [(&'static str, &'static str, u8)],
}
include!("world_maker_data.rs");

struct Item {
    name: &'static str,
    hp: u32,
    mp: u32,
    price: u32,
    desc: &'static str,
}
struct Species {
    name: &'static str,
    level: u32,
    hp: u32,
    atk: u32,
    def: u32,
    chance: u32,
    desc: &'static str,
    art: &'static str,
}
pub const CONTRACT: Contract = Contract {
    game:"lokarta-world-maker", variant:"solo", version:2, seats:1,
    turn_mode:TurnMode::Alternating, visibility:Visibility::Open,
    manifest:"abi lokarta-world-maker 2\nsolo rpg; town forest venues combat spells inventory leveling\nsnapshot le v2\n",
    actions:&[ActionSpec{id:ActionId::PlayMove,name:"play",label:"Choose action",key:"",control:ControlKind::Button}],
};
const TITLE: u8 = 0;
const TOWN: u8 = 1;
const FOREST: u8 = 2;
const SHOP: u8 = 3;
const HALL: u8 = 4;
const INN: u8 = 5;
const NUMBERS: [&str; 4] = ["1", "2", "3", "4"];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Panel {
    Main,
    Bag,
    Magic,
    Heal,
    Spark,
    AttackTarget,
    SparkTarget,
    Level,
    Overwrite,
    Bestiary,
    Catalog,
}
const PANELS: [Panel; 11] = [
    Panel::Main,
    Panel::Bag,
    Panel::Magic,
    Panel::Heal,
    Panel::Spark,
    Panel::AttackTarget,
    Panel::SparkTarget,
    Panel::Level,
    Panel::Overwrite,
    Panel::Bestiary,
    Panel::Catalog,
];
#[derive(Clone, Copy, Debug, Default)]
struct Enemy {
    kind: u8,
    hp: u32,
    stun: u8,
}
#[derive(Clone, Debug)]
pub struct WorldMakerGame {
    page: u8,
    panel: Panel,
    seed: u64,
    rng: u64,
    started: bool,
    boosted: bool,
    hp: u32,
    max_hp: u32,
    mp: u32,
    max_mp: u32,
    atk: u32,
    defense: u32,
    gold: u32,
    xp: u32,
    level: u32,
    points: u32,
    loot_xp: u32,
    loot_gold: u32,
    bag: [u32; 3],
    enemies: [Enemy; 3],
    notice: Notice,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Notice {
    None,
    Purchased,
    Poor,
    Full,
    Restored,
    Empty,
    Used,
    Encounter,
    Miss,
    Hit,
    Critical,
    Felled,
    Victory,
    Defeat,
    Cast,
    Target,
    LevelUp,
    Allocated,
    Stunned,
}
const NOTICES: &[Notice] = &[
    Notice::None,
    Notice::Purchased,
    Notice::Poor,
    Notice::Full,
    Notice::Restored,
    Notice::Empty,
    Notice::Used,
    Notice::Encounter,
    Notice::Miss,
    Notice::Hit,
    Notice::Critical,
    Notice::Felled,
    Notice::Victory,
    Notice::Defeat,
    Notice::Cast,
    Notice::Target,
    Notice::LevelUp,
    Notice::Allocated,
    Notice::Stunned,
];
impl Notice {
    fn message(self) -> &'static str {
        match self {
            Notice::None => "",
            Notice::Purchased => "Purchased.",
            Notice::Poor => "Not enough GP.",
            Notice::Full => "HP and MP are already full.",
            Notice::Restored => "Restored.",
            Notice::Empty => "Inventory is empty.",
            Notice::Used => "Used item.",
            Notice::Encounter => "Encounter started.",
            Notice::Miss => "Attack missed.",
            Notice::Hit => "Hit.",
            Notice::Critical => "Critical hit!",
            Notice::Felled => "Opponent defeated.",
            Notice::Victory => "Victory! Loot collected.",
            Notice::Defeat => "Defeated. You wake in town with half your gold lost.",
            Notice::Cast => "Spell cast.",
            Notice::Target => "Choose a target.",
            Notice::LevelUp => "Level up! Allocate your points.",
            Notice::Allocated => "Level up complete.",
            Notice::Stunned => "Target stunned.",
        }
    }
}
impl Default for WorldMakerGame {
    fn default() -> Self {
        Self::new()
    }
}
impl WorldMakerGame {
    pub fn new() -> Self {
        Self {
            page: TITLE,
            panel: Panel::Main,
            seed: 42,
            rng: 42,
            started: false,
            boosted: false,
            hp: 10,
            max_hp: 10,
            mp: 10,
            max_mp: 10,
            atk: 10,
            defense: 10,
            gold: 10,
            xp: 0,
            level: 1,
            points: 0,
            loot_xp: 0,
            loot_gold: 0,
            bag: [0; 3],
            enemies: [Enemy::default(); 3],
            notice: Notice::None,
        }
    }
    fn clear_encounter(&mut self) {
        self.enemies = [Enemy::default(); 3];
        self.loot_xp = 0;
        self.loot_gold = 0;
        self.boosted = false;
    }
    pub fn return_to_title(&mut self) {
        self.clear_encounter();
        self.page = TITLE;
        self.panel = Panel::Main;
        self.notice = Notice::None;
    }
    fn roll(&mut self, min: u32, max: u32) -> u32 {
        self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.rng;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        min + ((x ^ (x >> 31)) % (u64::from(max - min) + 1)) as u32
    }
    fn living(&self) -> usize {
        self.enemies.iter().filter(|e| e.hp > 0).count()
    }
    fn spawn(&mut self) {
        self.clear_encounter();
        let mut remaining = self.level;
        for i in 0..3 {
            let eligible = FOES.iter().filter(|f| f.level <= remaining).count();
            if eligible == 0 {
                break;
            }
            let pick = self.roll(0, eligible as u32 - 1) as usize;
            let (kind, f) = FOES
                .iter()
                .enumerate()
                .filter(|(_, f)| f.level <= remaining)
                .nth(pick)
                .unwrap();
            self.enemies[i] = Enemy {
                kind: kind as u8,
                hp: f.hp,
                stun: 0,
            };
            remaining -= f.level;
            if remaining == 0 {
                break;
            }
        }
        self.notice = Notice::Encounter;
    }
    fn damage(&mut self, atk: u32, def: u32) -> (u32, bool) {
        let crit = self.roll(1, 100) <= 15;
        if self.roll(1, 100) <= 10 {
            return (0, false);
        }
        let base = atk
            .saturating_sub(def)
            .max(1)
            .saturating_mul(if crit { 2 } else { 1 });
        (self.roll((base / 2).max(1), base), crit)
    }
    fn retaliate(&mut self) {
        for i in 0..3 {
            let enemy = self.enemies[i];
            if enemy.hp == 0 {
                continue;
            }
            if enemy.stun > 0 {
                self.enemies[i].stun -= 1;
                continue;
            }
            let f = &FOES[enemy.kind as usize];
            if self.roll(1, 100) > f.chance {
                continue;
            }
            let (damage, _) = self.damage(f.atk, self.defense);
            self.hp = self.hp.saturating_sub(damage);
            if self.hp == 0 {
                self.gold -= self.gold / 2;
                self.hp = self.max_hp;
                self.mp = self.max_mp;
                self.clear_encounter();
                self.page = TOWN;
                self.notice = Notice::Defeat;
                break;
            }
        }
    }
    fn strike(&mut self, i: usize, spark: bool) {
        let f = &FOES[self.enemies[i].kind as usize];
        let boosted = self.boosted;
        self.boosted = false;
        self.panel = Panel::Main;
        let atk = if spark {
            self.mp -= if boosted {
                SPARK_BOOSTED_MP_COST
            } else {
                SPARK_MP_COST
            };
            self.atk.saturating_add(SPARK_ATK_BONUS)
        } else {
            self.atk
        };
        let (mut damage, crit) = self.damage(atk, f.def);
        if spark && boosted {
            damage = damage.saturating_mul(SPARK_BOOSTED_MULTIPLIER);
        }
        self.enemies[i].hp = self.enemies[i].hp.saturating_sub(damage);
        self.notice = if damage == 0 {
            Notice::Miss
        } else if crit {
            Notice::Critical
        } else {
            Notice::Hit
        };
        if self.enemies[i].hp == 0 {
            self.notice = Notice::Felled;
            self.loot_xp += self.roll(f.hp / 2, f.hp);
            self.loot_gold += self.roll(f.hp / 2, f.hp);
        } else if spark
            && damage > 0
            && self.roll(1, 100)
                <= if boosted {
                    SPARK_BOOSTED_STUN_CHANCE
                } else {
                    SPARK_STUN_CHANCE
                }
        {
            self.enemies[i].stun = self.enemies[i].stun.max(self.roll(1, 3) as u8);
            self.notice = Notice::Stunned;
        }
        if self.living() > 0 {
            self.retaliate();
            return;
        }
        self.gold = self.gold.saturating_add(self.loot_gold);
        self.xp = self.xp.saturating_add(self.loot_xp);
        self.clear_encounter();
        self.notice = Notice::Victory;
        while u64::from(self.xp) >= u64::from(self.level) * 50 {
            self.level += 1;
            self.points += 10;
        }
        if self.points > 0 {
            self.panel = Panel::Level;
            self.notice = Notice::LevelUp;
        }
    }
    fn target(&mut self, spark: bool) {
        if self.living() == 1 {
            let index = self.enemies.iter().position(|e| e.hp > 0).unwrap();
            self.strike(index, spark);
        } else {
            self.panel = if spark {
                Panel::SparkTarget
            } else {
                Panel::AttackTarget
            };
            self.notice = Notice::Target;
        }
    }
    fn heal(&mut self, hp: u32, mp: u32) {
        self.hp = self.hp.saturating_add(hp).min(self.max_hp);
        self.mp = self.mp.saturating_add(mp).min(self.max_mp);
    }
    fn full(&self) -> bool {
        self.hp == self.max_hp && self.mp == self.max_mp
    }
    fn cast(&mut self, spark: bool, boost: bool) {
        self.boosted = boost;
        if spark {
            self.target(true);
        } else {
            self.mp -= if boost {
                HEALING_BOOSTED_MP_COST
            } else {
                HEALING_MP_COST
            };
            self.heal(
                if boost {
                    HEALING_BOOSTED_HEAL
                } else {
                    HEALING_HEAL
                },
                0,
            );
            self.boosted = false;
            self.panel = Panel::Main;
            self.notice = Notice::Cast;
            if self.living() > 0 {
                self.retaliate();
            }
        }
    }
    fn spend(&mut self, stat: usize) {
        match stat {
            0 => {
                self.max_hp += 1;
                self.hp += 1
            }
            1 => {
                self.max_mp += 1;
                self.mp += 1
            }
            2 => self.atk += 1,
            _ => self.defense += 1,
        };
        self.points -= 1;
    }
    fn new_player(&mut self) {
        let seed = self.seed;
        self.reset(seed);
        self.started = true;
        self.page = TOWN;
    }
    fn bag_entries(&self) -> impl Iterator<Item = usize> + '_ {
        // The reference numbers owned items in alphabetical item-id order.
        [2, 1, 0].into_iter().filter(|&i| self.bag[i] > 0)
    }
    fn step(&mut self, key: &str) {
        self.notice = Notice::None;
        let number = NUMBERS.iter().position(|&s| s == key);
        match self.panel {
            Panel::Overwrite => {
                if key == "y" {
                    self.new_player()
                } else {
                    self.panel = Panel::Main;
                }
                return;
            }
            Panel::Bestiary | Panel::Catalog => {
                if key == "b" {
                    self.page = TOWN;
                    self.panel = Panel::Main;
                } else {
                    self.panel = if key == "1" {
                        Panel::Bestiary
                    } else {
                        Panel::Catalog
                    };
                }
                return;
            }
            Panel::Level => {
                if let Some(i) = number {
                    self.spend(i)
                } else {
                    let mut i = 0;
                    while self.points > 0 {
                        let stat = if key == "x" {
                            self.roll(0, 3) as usize
                        } else {
                            i % 4
                        };
                        self.spend(stat);
                        i += 1;
                    }
                }
                if self.points == 0 {
                    self.hp = self.max_hp;
                    self.mp = self.max_mp;
                    self.panel = Panel::Main;
                    self.notice = Notice::Allocated;
                }
                return;
            }
            Panel::Bag => {
                if key == "b" {
                    self.panel = Panel::Main;
                    return;
                }
                let i = self.bag_entries().nth(number.unwrap()).unwrap();
                if self.full() {
                    self.notice = Notice::Full;
                } else {
                    let item = &STOCK[i];
                    self.heal(item.hp, item.mp);
                    self.bag[i] -= 1;
                    self.notice = Notice::Used;
                    if self.bag_entries().next().is_none() {
                        self.panel = Panel::Main;
                    }
                }
                return;
            }
            Panel::Magic => {
                if key == "b" {
                    self.panel = Panel::Main;
                    return;
                }
                let spark = key == "2";
                if self.mp
                    >= if spark {
                        SPARK_BOOSTED_MP_COST
                    } else {
                        HEALING_BOOSTED_MP_COST
                    }
                {
                    self.panel = if spark { Panel::Spark } else { Panel::Heal };
                } else {
                    self.cast(spark, false);
                }
                return;
            }
            Panel::Spark | Panel::Heal => {
                self.cast(self.panel == Panel::Spark, key == "y");
                return;
            }
            Panel::AttackTarget | Panel::SparkTarget => {
                self.strike(number.unwrap(), self.panel == Panel::SparkTarget);
                return;
            }
            Panel::Main => {}
        }
        match (self.page, key) {
            (TITLE, "n") if self.started => self.panel = Panel::Overwrite,
            (TITLE, "n") => self.new_player(),
            (TITLE, "c") => {
                self.page = TOWN;
                if self.points > 0 {
                    self.panel = Panel::Level;
                }
            }
            (FOREST, "f") => self.spawn(),
            (FOREST, "a") => self.target(false),
            (TOWN | FOREST, "m") => self.panel = Panel::Magic,
            (TOWN | FOREST, "o") => {
                if self.bag_entries().next().is_some() {
                    self.panel = Panel::Bag;
                } else {
                    self.notice = Notice::Empty;
                }
            }
            (SHOP, _) if number.is_some() => {
                let i = number.unwrap();
                let item = &STOCK[i];
                if self.gold < item.price {
                    self.notice = Notice::Poor;
                } else {
                    self.gold -= item.price;
                    self.bag[i] += 1;
                    self.notice = Notice::Purchased;
                }
            }
            (HALL, "1") => self.panel = Panel::Bestiary,
            (HALL, "2") => self.panel = Panel::Catalog,
            (INN, "r" | "m") => {
                let rest = key == "r";
                let price = if rest { REST_PRICE } else { MEAL_PRICE };
                if self.full() {
                    self.notice = Notice::Full;
                } else if self.gold < price {
                    self.notice = Notice::Poor;
                } else {
                    self.gold -= price;
                    self.heal(
                        if rest { self.max_hp } else { MEAL_HP },
                        if rest { self.max_mp } else { MEAL_MP },
                    );
                    self.notice = Notice::Restored;
                }
            }
            _ => {
                let (_, _, dest) = PAGES[self.page as usize]
                    .routes
                    .iter()
                    .find(|(k, _, _)| *k == key)
                    .unwrap();
                self.page = *dest;
                self.clear_encounter();
            }
        }
    }
}
impl Game for WorldMakerGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }
    fn reset(&mut self, seed: u64) {
        *self = Self::new();
        self.seed = seed;
        self.rng = seed;
    }
    fn can_submit(&self, seat: u8) -> bool {
        seat == 0
    }
    fn phase(&self) -> GamePhase {
        GamePhase::Active
    }
    fn winner(&self) -> Option<u8> {
        None
    }
    fn submit(&mut self, seat: u8, input: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        if seat != 0 {
            return Err(Reject::WrongSeat);
        }
        let mut actions = ActionSet::new();
        self.actions(seat, &mut actions);
        let action = actions
            .iter()
            .find(|a| a.token().as_bytes().eq_ignore_ascii_case(input))
            .ok_or(Reject::Invalid)?;
        let mut next = self.clone();
        next.step(action.token());
        writeln!(out, "ACTION {} {}", action.token(), next.notice.message())
            .map_err(|_| Reject::Overflow)?;
        *self = next;
        Ok(())
    }
    fn actions(&self, seat: u8, out: &mut ActionSet) {
        out.clear();
        if seat != 0 {
            return;
        }
        let mut add = |key: &str, label: &str| {
            out.push(ActionId::PlayMove, key, label);
        };
        match self.panel {
            Panel::Overwrite => {
                add("y", "Yes, start new");
                add("n", "Keep save");
            }
            Panel::Spark | Panel::Heal => {
                add("y", "Boost");
                add("n", "Normal cast");
            }
            Panel::Magic => {
                if self.hp < self.max_hp && self.mp >= HEALING_MP_COST {
                    add("1", "Healing");
                }
                if self.living() > 0 && self.mp >= SPARK_MP_COST {
                    add("2", "Spark");
                }
                add("b", "Back");
            }
            Panel::Bag => {
                for (n, i) in self.bag_entries().enumerate() {
                    add(NUMBERS[n], STOCK[i].name);
                }
                add("b", "Back");
            }
            Panel::AttackTarget | Panel::SparkTarget => {
                for (i, e) in self.enemies.iter().enumerate() {
                    if e.hp > 0 {
                        add(NUMBERS[i], FOES[e.kind as usize].name);
                    }
                }
            }
            Panel::Level => {
                for (key, name) in NUMBERS.iter().zip(["HP", "MP", "Attack", "Defense"]) {
                    add(key, name);
                }
                add("b", "Balanced");
                add("x", "Random");
            }
            Panel::Bestiary | Panel::Catalog => {
                add("1", "Opponents");
                add("2", "Items");
                add("b", "Back");
            }
            Panel::Main => {
                for &(key, label, _) in PAGES[self.page as usize].routes {
                    add(key, label);
                }
                match self.page {
                    TITLE if self.started => add("c", "Continue"),
                    FOREST => {
                        if self.living() > 0 {
                            add("a", "Attack");
                        } else {
                            add("f", "Find an opponent to fight");
                        }
                    }
                    SHOP => {
                        for (i, item) in STOCK.iter().enumerate() {
                            add(NUMBERS[i], item.name);
                        }
                    }
                    HALL => {
                        add("1", "Opponents");
                        add("2", "Items");
                    }
                    INN => {
                        add("r", "Rest");
                        add("m", "Hot meal");
                    }
                    _ => {}
                }
                if matches!(self.page, TOWN | FOREST) {
                    add("m", "Magic");
                    add("o", "Open inventory");
                }
            }
        }
    }
    fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        if seat != 0 {
            return;
        }
        let p = &PAGES[self.page as usize];
        let _ = writeln!(out, "Lokarta: World Maker | {}\n", p.name);
        match self.panel {
            Panel::Bag => {
                let _ = writeln!(out, "Inventory");
                for i in self.bag_entries() {
                    let _ = writeln!(out, "{} x{}", STOCK[i].name, self.bag[i]);
                }
            }
            Panel::Magic => {
                let _ = writeln!(out, "Spellbook");
                if self.hp == self.max_hp && self.living() == 0 {
                    let _ = writeln!(out, "HP is full. Spark requires an opponent.");
                }
            }
            Panel::Spark | Panel::Heal => {
                let _ = writeln!(
                    out,
                    "Boost {}?",
                    if self.panel == Panel::Spark {
                        "Spark"
                    } else {
                        "Healing"
                    }
                );
            }
            Panel::Bestiary => {
                for f in FOES {
                    let _ = writeln!(out, "{}: {}", f.name, f.desc);
                }
            }
            Panel::Catalog => {
                for item in STOCK {
                    let _ = writeln!(out, "{}: {}", item.name, item.desc);
                }
            }
            Panel::Overwrite => {
                let _ = writeln!(out, "Overwrite existing save?");
            }
            Panel::Level => {
                let _ = writeln!(out, "Allocate {} stat points.", self.points);
            }
            Panel::Main if self.page == SHOP => {
                let _ = writeln!(out, "{}", p.body);
                for item in STOCK {
                    let _ = writeln!(out, "{}: {} GP", item.name, item.price);
                }
            }
            _ if self.living() > 0 => {
                let e = self.enemies.iter().find(|e| e.hp > 0).unwrap();
                let _ = writeln!(out, "{}", FOES[e.kind as usize].art);
                for (i, e) in self.enemies.iter().enumerate() {
                    if e.hp > 0 {
                        let _ = writeln!(
                            out,
                            "{}: {}  HP {}  Stun {}",
                            i + 1,
                            FOES[e.kind as usize].name,
                            e.hp,
                            e.stun
                        );
                    }
                }
            }
            _ => {
                let _ = writeln!(out, "{}", p.body);
            }
        }
        if self.page != TITLE {
            let _ = writeln!(
                out,
                "\nHP {}/{}  MP {}/{}  ATK {}  DEF {}  GP {}  XP {}  Level {}",
                self.hp,
                self.max_hp,
                self.mp,
                self.max_mp,
                self.atk,
                self.defense,
                self.gold,
                self.xp,
                self.level
            );
        }
        if self.notice != Notice::None {
            let _ = writeln!(out, "{}", self.notice.message());
        }
    }
    fn hash(&self) -> u64 {
        let mut bytes = [0; 128];
        let n = self.snapshot(&mut bytes).unwrap();
        bytes[..n].iter().fold(0xcbf29ce484222325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        })
    }
    fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        let mut cursor = out.get_mut(..100)?;
        use core::mem::take;
        macro_rules! put {
            ($bytes:expr) => {{
                let bytes = $bytes;
                let (dst, rest) = take(&mut cursor).split_at_mut(bytes.len());
                dst.copy_from_slice(&bytes);
                cursor = rest;
            }};
        }
        put!([
            2,
            self.page,
            self.panel as u8,
            self.started as u8,
            self.boosted as u8,
            self.notice as u8
        ]);
        put!(self.seed.to_le_bytes());
        put!(self.rng.to_le_bytes());
        for v in [
            self.hp,
            self.max_hp,
            self.mp,
            self.max_mp,
            self.atk,
            self.defense,
            self.gold,
            self.xp,
            self.level,
            self.points,
            self.loot_xp,
            self.loot_gold,
        ] {
            put!(v.to_le_bytes());
        }
        for v in self.bag {
            put!(v.to_le_bytes());
        }
        for e in self.enemies {
            put!([e.kind, e.stun]);
            put!(e.hp.to_le_bytes());
        }
        Some(100 - cursor.len())
    }
    fn restore(&mut self, b: &[u8]) -> bool {
        if b.len() == 10 && b[0] == 1 && usize::from(b[1]) < PAGES.len() {
            self.reset(u64::from_le_bytes(b[2..].try_into().unwrap()));
            self.page = b[1];
            self.started = self.page != TITLE;
            return true;
        }
        if b.len() != 100
            || b[0] != 2
            || usize::from(b[1]) >= PAGES.len()
            || usize::from(b[2]) >= PANELS.len()
            || b[3] > 1
            || b[4] > 1
            || usize::from(b[5]) >= NOTICES.len()
        {
            return false;
        }
        let mut next = Self::new();
        next.page = b[1];
        next.panel = PANELS[b[2] as usize];
        next.started = b[3] == 1;
        next.boosted = b[4] == 1;
        next.notice = NOTICES[b[5] as usize];
        next.seed = u64::from_le_bytes(b[6..14].try_into().unwrap());
        next.rng = u64::from_le_bytes(b[14..22].try_into().unwrap());
        let mut words = b[22..82]
            .chunks_exact(4)
            .map(|v| u32::from_le_bytes(v.try_into().unwrap()));
        for field in [
            &mut next.hp,
            &mut next.max_hp,
            &mut next.mp,
            &mut next.max_mp,
            &mut next.atk,
            &mut next.defense,
            &mut next.gold,
            &mut next.xp,
            &mut next.level,
            &mut next.points,
            &mut next.loot_xp,
            &mut next.loot_gold,
        ]
        .into_iter()
        .chain(next.bag.iter_mut())
        {
            *field = words.next().unwrap();
        }
        for (e, raw) in next.enemies.iter_mut().zip(b[82..].chunks_exact(6)) {
            e.kind = raw[0];
            e.stun = raw[1];
            e.hp = u32::from_le_bytes(raw[2..].try_into().unwrap());
            if usize::from(e.kind) >= FOES.len() || e.hp > FOES[e.kind as usize].hp || e.stun > 3 {
                return false;
            }
        }
        if next.hp == 0
            || next.hp > next.max_hp
            || next.mp > next.max_mp
            || next.level == 0
            || next.level != 1 + next.xp / 50
            || next.bag.iter().any(|&n| n == u32::MAX)
            || [next.max_hp, next.max_mp, next.atk, next.defense]
                .iter()
                .any(|&n| n > 10 + next.level.saturating_mul(10))
            || next.points > 10
            || next.loot_xp > 30
            || next.loot_gold > 30
            || next.living() > 0 && next.page != FOREST
        {
            return false;
        }
        let valid = match next.panel {
            Panel::Overwrite => next.page == TITLE && next.started,
            Panel::Level => next.points > 0,
            Panel::Bag => next.bag_entries().next().is_some(),
            Panel::Spark | Panel::SparkTarget => {
                next.living() > 0
                    && next.mp
                        >= if next.boosted || next.panel == Panel::Spark {
                            SPARK_BOOSTED_MP_COST
                        } else {
                            SPARK_MP_COST
                        }
            }
            Panel::Heal => next.mp >= HEALING_BOOSTED_MP_COST,
            Panel::AttackTarget => next.living() > 0,
            Panel::Catalog | Panel::Bestiary => next.page == HALL,
            _ => true,
        };
        if !valid {
            return false;
        }
        *self = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn play(g: &mut WorldMakerGame, key: &str) {
        let mut buf = [0; 128];
        g.submit(0, key.as_bytes(), &mut EventSink::new(&mut buf))
            .unwrap();
    }
    #[test]
    fn replay_to_level_and_restore() {
        let mut g = WorldMakerGame::new();
        for key in ["n", "s", "1", "2", "b", "o", "1", "b", "f"] {
            play(&mut g, key);
        }
        assert_eq!((g.gold, g.bag), (4, [1, 0, 0]));
        let mut fights = 0;
        while g.level == 1 {
            play(&mut g, "f");
            fights += 1;
            if fights == 1 {
                for key in ["m", "2", "y"] {
                    play(&mut g, key);
                }
            }
            while g.living() > 0 {
                play(&mut g, "a");
            }
            if g.page == TOWN {
                play(&mut g, "f");
            }
            assert!(fights < 50);
        }
        assert_eq!(g.points, 10);
        play(&mut g, "b");
        assert_eq!((g.max_hp, g.max_mp, g.atk, g.defense), (13, 13, 12, 12));
        let mut b = [0; 100];
        assert_eq!(g.snapshot(&mut b), Some(100));
        let mut restored = WorldMakerGame::new();
        assert!(restored.restore(&b));
        assert_eq!(restored.hash(), g.hash());
        for game in [&mut g, &mut restored] {
            for key in ["t", "h", "1", "2", "b", "i", "r", "b"] {
                play(game, key);
            }
        }
        assert_eq!(restored.hash(), g.hash());
        assert_eq!(g.hash(), 0x6d1dbd90f3b0185c);
        assert_eq!(CONTRACT.fingerprint(), 0x5a4407e7911742f9);
    }
    #[test]
    fn saving_and_refusing_invalid_input() {
        let mut g = WorldMakerGame::new();
        for k in ["n", "s", "1", "b"] {
            play(&mut g, k);
        }
        g.return_to_title();
        for k in ["n", "n", "c"] {
            play(&mut g, k);
        }
        assert_eq!(g.gold, 4);
        let before = g.hash();
        let mut buf = [0; 80];
        assert_eq!(
            g.submit(0, b"a", &mut EventSink::new(&mut buf)),
            Err(Reject::Invalid)
        );
        assert_eq!(g.hash(), before);
        assert_eq!(
            g.submit(1, b"f", &mut EventSink::new(&mut buf)),
            Err(Reject::WrongSeat)
        );
        assert_eq!(g.hash(), before);
        assert!(!g.restore(&[255; 100]));
        assert_eq!(g.hash(), before);
        g.return_to_title();
        play(&mut g, "n");
        play(&mut g, "y");
        assert_eq!(g.gold, 10);
    }
    #[test]
    fn target_selection_defeat_and_recovery() {
        let mut g = WorldMakerGame::new();
        play(&mut g, "n");
        play(&mut g, "f");
        g.xp = 100;
        g.level = 3;
        for _ in 0..20 {
            play(&mut g, "f");
            if g.living() > 1 {
                break;
            }
            play(&mut g, "t");
            play(&mut g, "f");
        }
        play(&mut g, "m");
        play(&mut g, "2");
        play(&mut g, "n");
        assert_eq!(g.panel, Panel::SparkTarget);
        let hp = g.enemies[0].hp;
        play(&mut g, "2");
        assert_eq!(g.enemies[0].hp, hp);
        g.hp = 1;
        for _ in 0..100 {
            g.retaliate();
            if g.page == TOWN {
                break;
            }
        }
        assert_eq!((g.page, g.gold, g.hp, g.mp), (TOWN, 5, 10, 10));
        g.gold = 30;
        g.hp = 2;
        g.mp = 0;
        for k in ["i", "m"] {
            play(&mut g, k);
        }
        assert_eq!((g.gold, g.hp, g.mp), (27, 5, 3));
        play(&mut g, "r");
        assert_eq!((g.gold, g.hp, g.mp), (17, 10, 10));
    }
}
