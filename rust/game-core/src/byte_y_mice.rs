//! Byte-Y-Mice — single-player maze-chase over the vendored [`bym_core`]
//! engine.
//!
//! A thin, transport-neutral GAP/1 adapter. The vendored engine owns the maze,
//! ticks, movement, pickups, creature AI, friendly conditions, lives, and the
//! win/loss rules. This adapter owns only the intent grammar, the canonical
//! event lines, the text projection, and the match hash. It never reimplements
//! a rule.
//!
//! ## Board
//!
//! The demo level is a fixed 15x19 maze (`bym_core::level::DEMO_LEVEL`). The
//! mouse starts at `(1,1)`; row 0 is the top row. One tick is one accepted
//! direction, jump, wait, or step intent.
//!
//! ## Intents
//!
//! Direction tokens (`up`/`u`/`north`/`n`, `down`/`d`/`south`/`s`,
//! `left`/`l`/`west`/`w`, `right`/`r`/`east`/`e`), `wait`, and
//! `step`/`space` (repeat `last_dir` if any, else wait). Jump tokens
//! (`jump-up`/`ju`/`jump-north`, … or the two-token form `jump up`) are
//! accepted at all times; the engine reports `BLOCKED` when no charge or
//! cooldown applies. A leading `MOVE` prefix is optional and matching is
//! ASCII-case-insensitive. `help`/`h` and `menu`/`q` are accepted as no-ops for
//! hosts that intercept them. `new` is host-handled and rejected here.
//!
//! ## Events
//!
//! One newline-terminated line per engine event:
//! `MOVE r c`, `JUMP r c`, `BLOCKED`, `CRUMB r c +score`, `CHEESE r c`,
//! `SHIELD r c`, `SPEED r c`, `BOOTS r c`, `BITE <kind> r c`,
//! `HIT <kind> r c`, `ABSORB <kind> r c`, `FRIEND <kind> r c`, `LIFE <n>`,
//! `CLEARED`, `OVER`. `Nothing` writes no line.
//!
//! A rejected intent writes nothing and leaves the engine, hash, and
//! `last_dir` unchanged.
//!
//! ## Hash
//!
//! FNV-1a 64 over `SEED <hex>\n` followed by one `ACTION <token>\n` line per
//! accepted tick, where `<token>` is the resolved engine action (`up`, `wait`,
//! `jump-right`, …). Events are not folded; replaying the same seed and
//! accepted action sequence reproduces the hash.
//!
//! ## View
//!
//! The full board is always shown (visibility is open): the mouse is `@`, then
//! creatures `C/D/Q/N/H/O`, then `#` wall, `.` crumb, `o` cheese, `S` shield,
//! `V` speed, `J` boots, and a space for empty floor. The HUD reports score,
//! lives, crumbs left, tick, effect counters, friendly creatures, status, the
//! last action, and the hash.
//!
//! ## Snapshot/restore
//!
//! Not implemented (trait defaults). The engine state is small and `Clone`, so
//! a later version can add a canonical text snapshot; today replaying the
//! accepted transcript is the supported route.

use core::fmt::{self, Write as _};

use bym_core::level::DEMO_LEVEL;
use bym_core::{
    Action as BymAction, Cell, CreatureKind, Dir, Event, Game as BymGame, Pos, Status, COLS, ROWS,
};
use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;

/// Board cell count for the fixed demo level.
const CELL_COUNT: usize = ROWS * COLS;

/// Direction order used by the deterministic demo policy.
const DEMO_DIRS: [Dir; 4] = [Dir::Up, Dir::Down, Dir::Left, Dir::Right];

// Presentation cadence (the guest is driven by a host frame clock).
const PLAYER_BEAT_FRAMES: u8 = 3;
const PLAYER_CYCLE_FRAMES: u8 = 6;
const ENEMY_CASE_FRAMES: u8 = 4;
const POWERUP_VISIBLE_FRAMES: u8 = 5;
const POWERUP_CYCLE_FRAMES: u8 = 7;
const TRY_AGAIN: &str = "Try again. 1..2..3";
const TRY_AGAIN_HOLD_FRAMES: u8 = 3;

/// Small deterministic generator for non-demo boards.
struct LevelRng(u32);

impl LevelRng {
    fn new(seed: u64) -> Self {
        Self((seed as u32) ^ 0x9E37_79B9)
    }

    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }

    fn index(&mut self, bound: usize) -> usize {
        if bound == 0 { 0 } else { (self.next() as usize) % bound }
    }
}

/// Build a seeded 15x19 maze with a connected floor network and a fresh
/// placement of pickups and creatures. Seed 42 remains the hand-built demo.
fn generated_board(seed: u64) -> Option<BymGame> {
    if seed == 42 {
        return Some(BymGame::from_level(&DEMO_LEVEL, 42));
    }

    let mut rng = LevelRng::new(seed);
    let mut open = [[false; COLS]; ROWS];
    let mut stack = [(0u8, 0u8); 64];
    let mut sp = 1usize;
    stack[0] = (1, 1);
    open[1][1] = true;

    while sp > 0 {
        let (r, c) = stack[sp - 1];
        let mut dirs = [(0i16, -2i16), (0, 2), (-2, 0), (2, 0)];
        for i in (1..4).rev() {
            let j = rng.index(i + 1);
            dirs.swap(i, j);
        }
        let mut carved = false;
        for (dr, dc) in dirs {
            let nr_i = i16::from(r) + dr;
            let nc_i = i16::from(c) + dc;
            if nr_i < 1 || nr_i >= ROWS as i16 - 1 || nc_i < 1 || nc_i >= COLS as i16 - 1 {
                continue;
            }
            let nr = nr_i as usize;
            let nc = nc_i as usize;
            if open[nr][nc] {
                continue;
            }
            open[nr][nc] = true;
            open[((i16::from(r) + nr_i) / 2) as usize]
                [((i16::from(c) + nc_i) / 2) as usize] = true;
            stack[sp] = (nr as u8, nc as u8);
            sp += 1;
            carved = true;
            break;
        }
        if !carved {
            sp -= 1;
        }
    }

    // Punch some walls to make loops and less claustrophobic rooms.
    for r in 1..ROWS - 1 {
        for c in 1..COLS - 1 {
            if open[r][c] || rng.index(100) >= 16 {
                continue;
            }
            let vertical = open[r - 1][c] && open[r + 1][c];
            let horizontal = open[r][c - 1] && open[r][c + 1];
            if vertical != horizontal {
                open[r][c] = true;
            }
        }
    }

    let mut floors = [(0u8, 0u8); CELL_COUNT];
    let mut floor_count = 0usize;
    for r in 1..ROWS - 1 {
        for c in 1..COLS - 1 {
            if open[r][c] && !(r == 1 && c == 1) {
                floors[floor_count] = (r as u8, c as u8);
                floor_count += 1;
            }
        }
    }
    if floor_count < 24 {
        return None;
    }
    for i in (1..floor_count).rev() {
        let j = rng.index(i + 1);
        floors.swap(i, j);
    }

    let mut grid = [[b'#'; COLS]; ROWS];
    for r in 1..ROWS - 1 {
        for c in 1..COLS - 1 {
            if open[r][c] {
                grid[r][c] = b'.';
            }
        }
    }
    grid[1][1] = b'M';

    let mut cursor = 0usize;
    let mut take = |ch: u8| {
        if cursor < floor_count {
            let (r, c) = floors[cursor];
            cursor += 1;
            grid[usize::from(r)][usize::from(c)] = ch;
        }
    };
    for _ in 0..4 { take(b'o'); }
    take(b'S');
    take(b'V');
    take(b'J');
    // Keep creatures away from the mouse start when possible.
    let far_start = cursor;
    let far_end = floor_count;
    let mut placed = 0usize;
    while placed < 6 && cursor < far_end {
        let (r, c) = floors[cursor];
        cursor += 1;
        if (i16::from(r) - 1).abs() + (i16::from(c) - 1).abs() < 4 {
            continue;
        }
        grid[usize::from(r)][usize::from(c)] = [b'C', b'D', b'Q', b'N', b'H', b'O'][placed];
        placed += 1;
    }
    // If the far filter ran out, use the remaining floors.
    cursor = far_start;
    while placed < 6 && cursor < far_end {
        let (r, c) = floors[cursor];
        cursor += 1;
        if matches!(
            grid[usize::from(r)][usize::from(c)],
            b'C' | b'D' | b'Q' | b'N' | b'H' | b'O'
        ) {
            continue;
        }
        grid[usize::from(r)][usize::from(c)] = [b'C', b'D', b'Q', b'N', b'H', b'O'][placed];
        placed += 1;
    }
    if placed < 6 {
        return None;
    }

    let rows = grid;
    let refs: [&str; ROWS] = core::array::from_fn(|i| {
        core::str::from_utf8(&rows[i]).unwrap_or("")
    });
    Some(BymGame::from_ascii(ROWS, COLS, &refs, seed as u32))
}

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi byte-y-mice-solo 1
game byte-y-mice
variant solo
seats 1
turn_mode alternating
visibility open
board 15x19
level demo
tick 1 action
powerups cheese shield speed boots
creatures cat dog squirrel snake hawk owl
friendliness dog=shield owl=quiet
intent move(direction:up|down|left|right) jump(direction:up|down|left|right) wait step demo manual
events move jump blocked crumb cheese shield speed boots bite hit absorb friend life cleared over
frame presentation-only
new_game seed optional
hash fnv1a64(seed+accepted_actions)
snapshot none
";

/// Declared action vocabulary for single-player Byte-Y-Mice.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "up/down/left/right/wait",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::AutoStep,
        name: "auto_step",
        label: "Step",
        key: "step",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Autopilot,
        name: "demo",
        label: "Start demo",
        key: "demo",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Manual,
        name: "manual",
        label: "Take control",
        key: "manual",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::ShowHelp,
        name: "show_help",
        label: "Help",
        key: "h",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Menu,
        name: "menu",
        label: "Menu",
        key: "q",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::NewMatch,
        name: "new_match",
        label: "New match",
        key: "new",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Reset,
        name: "new_seed",
        label: "New game with seed",
        key: "seed",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Frame,
        name: "frame",
        label: "Frame",
        key: "",
        control: ControlKind::Hidden,
    },
];

/// The Byte-Y-Mice 1P contract.
pub const CONTRACT: Contract = Contract {
    game: "byte-y-mice",
    variant: "solo",
    version: 1,
    manifest: MANIFEST,
    seats: 1,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// One parsed intent line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Move(Dir),
    Jump(Dir),
    Wait,
    Step,
    Demo,
    Manual,
    Frame,
    Help,
    Menu,
    New,
}

/// Fixed-state single-player Byte-Y-Mice.
#[derive(Clone, Debug)]
pub struct ByteYMiceGame {
    game: BymGame,
    seed: u64,
    hash: u64,
    last_dir: Dir,
    last_action: Option<BymAction>,
    demo: bool,
    demo_started: bool,
    demo_target: Option<u8>,
    anim_frame: u8,
    caught: bool,
    caught_frames: u8,
    phase: GamePhase,
}

impl PartialEq for ByteYMiceGame {
    fn eq(&self, other: &Self) -> bool {
        // `bym_core::Game` has no public equality. The accepted-action hash
        // plus the observable engine fields identify the state well enough for
        // the adapter's own invariants and tests.
        self.seed == other.seed
            && self.hash == other.hash
            && self.last_dir == other.last_dir
            && self.last_action == other.last_action
            && self.demo == other.demo
            && self.demo_started == other.demo_started
            && self.demo_target == other.demo_target
            && self.anim_frame == other.anim_frame
            && self.caught == other.caught
            && self.caught_frames == other.caught_frames
            && self.phase == other.phase
            && self.game.mouse() == other.game.mouse()
            && self.game.lives() == other.game.lives()
            && self.game.score() == other.game.score()
            && self.game.tick_count() == other.game.tick_count()
            && self.game.crumbs_remaining() == other.game.crumbs_remaining()
            && self.game.status() == other.game.status()
    }
}

impl Eq for ByteYMiceGame {}

impl ByteYMiceGame {
    /// A fresh, unstarted demo game. Call [`Game::reset`] before submitting.
    pub fn new() -> Self {
        Self {
            game: BymGame::new(),
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            last_dir: Dir::None,
            last_action: None,
            demo: false,
            demo_started: false,
            demo_target: None,
            anim_frame: 0,
            caught: false,
            caught_frames: 0,
            phase: GamePhase::Waiting,
        }
    }

    /// A fresh, active game on a caller-supplied 15x19 ASCII level. Intended
    /// for tests and custom boards; [`Game::reset`] always returns to the demo
    /// level.
    ///
    /// Panics if the map is not `ROWS` rows of `COLS` bytes.
    pub fn from_ascii(map: &[&str], seed: u64) -> Self {
        let mut game = Self {
            game: BymGame::from_ascii(ROWS, COLS, map, seed as u32),
            seed,
            hash: Fnv1a64::OFFSET_BASIS,
            last_dir: Dir::None,
            last_action: None,
            demo: false,
            demo_started: false,
            demo_target: None,
            anim_frame: 0,
            caught: false,
            caught_frames: 0,
            phase: GamePhase::Active,
        };
        game.hash = Self::seed_hash(seed);
        game
    }

    /// The underlying engine, for diagnostics and tests.
    pub const fn game(&self) -> &BymGame {
        &self.game
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub const fn last_dir(&self) -> Dir {
        self.last_dir
    }

    pub const fn last_action(&self) -> Option<BymAction> {
        self.last_action
    }

    /// Arm demo mode. The next accepted `demo` intent starts the autonomous
    /// policy; `manual` returns control without resetting the board.
    pub fn arm_demo(&mut self) {
        self.demo = true;
        self.demo_started = false;
        self.demo_target = None;
    }

    pub const fn is_demo(&self) -> bool {
        self.demo
    }

    pub const fn demo_started(&self) -> bool {
        self.demo_started
    }

    pub const fn is_caught(&self) -> bool {
        self.caught
    }

    fn shifted(pos: Pos, dir: Dir) -> Option<Pos> {
        let (dr, dc) = dir.delta();
        let row = i16::from(pos.r) + i16::from(dr);
        let col = i16::from(pos.c) + i16::from(dc);
        if (0..ROWS as i16).contains(&row) && (0..COLS as i16).contains(&col) {
            Some(Pos::new(row as u8, col as u8))
        } else {
            None
        }
    }

    fn is_hostile(game: &BymGame, creature: &bym_core::Creature) -> bool {
        if !creature.alive || creature.respawn > 0 {
            return false;
        }
        match creature.kind {
            CreatureKind::Cat => creature.scared == 0,
            CreatureKind::Dog => game.shield_ticks() == 0,
            CreatureKind::Owl => !matches!(game.last_action(), BymAction::Wait),
            CreatureKind::Squirrel => false,
            CreatureKind::Snake | CreatureKind::Hawk => true,
        }
    }

    fn hostile_at(game: &BymGame, pos: Pos) -> bool {
        game.creatures()
            .any(|c| c.pos == pos && Self::is_hostile(game, c))
    }

    fn hostile_near(game: &BymGame, pos: Pos) -> bool {
        game.creatures().any(|c| {
            if !Self::is_hostile(game, c) {
                return false;
            }
            let dr = i16::from(c.pos.r) - i16::from(pos.r);
            let dc = i16::from(c.pos.c) - i16::from(pos.c);
            dr.abs() + dc.abs() <= 1
        })
    }

    /// Deterministic demo policy: shortest path to the nearest crumb/cheese.
    ///
    /// The policy intentionally searches aggressively: it does not stop for
    /// power-ups, and it only treats cells occupied by hostile creatures as
    /// blocked. After finding the nearest target it runs a second BFS from
    /// that target so each candidate first step is scored by distance to the
    /// goal, not merely by distance from the mouse. A small penalty for
    /// stepping beside a hostile creature breaks ties without making the
    /// mouse timid.
    fn demo_action(&mut self) -> BymAction {
        let game = &self.game;
        let start = game.mouse();
        let start_index = usize::from(start.r) * COLS + usize::from(start.c);

        // Keep a target until it is consumed or becomes unreachable. Recomputing
        // on every tick can make the mouse reverse over a freshly eaten cell;
        // the lock makes the demo commit to a search line.
        let mut target_index = self.demo_target.filter(|&index| {
            let pos = Pos::new((usize::from(index) / COLS) as u8, (usize::from(index) % COLS) as u8);
            matches!(game.cell(pos), Cell::Crumb | Cell::Cheese)
        });
        if target_index.is_none() {
            let mut seen = [false; CELL_COUNT];
            let mut queue = [0u16; CELL_COUNT];
            let mut head = 0usize;
            let mut tail = 1usize;
            seen[start_index] = true;
            queue[0] = start_index as u16;
            while head < tail {
                let index = usize::from(queue[head]);
                head += 1;
                let pos = Pos::new((index / COLS) as u8, (index % COLS) as u8);
                if index != start_index && matches!(game.cell(pos), Cell::Crumb | Cell::Cheese) {
                    target_index = Some(index as u8);
                    break;
                }
                for dir in DEMO_DIRS {
                    let Some(next) = Self::shifted(pos, dir) else {
                        continue;
                    };
                    if !game.cell(next).is_walkable() || Self::hostile_at(game, next) {
                        continue;
                    }
                    let next_index = usize::from(next.r) * COLS + usize::from(next.c);
                    if seen[next_index] {
                        continue;
                    }
                    seen[next_index] = true;
                    queue[tail] = next_index as u16;
                    tail += 1;
                }
            }
        }

        let Some(target_index) = target_index else {
            return BymAction::Wait;
        };
        let target_index = usize::from(target_index);

        // Distance from the target to every reachable cell. This is the score
        // that makes the mouse actually move toward a crumb instead of merely
        // choosing the first free direction every tick.
        let mut to_target = [u16::MAX; CELL_COUNT];
        let mut queue = [0u16; CELL_COUNT];
        let mut head = 0usize;
        let mut tail = 1usize;
        to_target[target_index] = 0;
        queue[0] = target_index as u16;
        while head < tail {
            let index = usize::from(queue[head]);
            head += 1;
            let pos = Pos::new((index / COLS) as u8, (index % COLS) as u8);
            for dir in DEMO_DIRS {
                let Some(next) = Self::shifted(pos, dir) else {
                    continue;
                };
                if !game.cell(next).is_walkable() || Self::hostile_at(game, next) {
                    continue;
                }
                let next_index = usize::from(next.r) * COLS + usize::from(next.c);
                if to_target[next_index] != u16::MAX {
                    continue;
                }
                to_target[next_index] = to_target[index].saturating_add(1);
                queue[tail] = next_index as u16;
                tail += 1;
            }
        }

        let mut best: Option<(Dir, i32)> = None;
        for dir in DEMO_DIRS {
            let Some(next) = Self::shifted(start, dir) else {
                continue;
            };
            if !game.cell(next).is_walkable() || Self::hostile_at(game, next) {
                continue;
            }
            let next_index = usize::from(next.r) * COLS + usize::from(next.c);
            if to_target[next_index] == u16::MAX {
                continue;
            }
            let mut score = i32::from(to_target[next_index]);
            if Self::hostile_near(game, next) {
                score += 4;
            }
            if best.map_or(true, |(_, best_score)| score < best_score) {
                best = Some((dir, score));
            }
        }

        match best {
            Some((dir, _)) => {
                self.demo_target = Some(target_index as u8);
                BymAction::Move(dir)
            }
            None => {
                self.demo_target = None;
                BymAction::Wait
            }
        }
    }

    fn fold(state: u64, bytes: &[u8]) -> u64 {
        let mut hash = state;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(Fnv1a64::PRIME);
        }
        hash
    }

    fn seed_hash(seed: u64) -> u64 {
        let mut buf = [0u8; 32];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            let _ = write!(sink, "SEED {:016x}\n", seed);
            sink.len()
        };
        Self::fold(Fnv1a64::OFFSET_BASIS, &buf[..len])
    }

    /// Parse a bare direction token (`up`/`u`/`north`/`n`, …).
    fn dir_token(token: &str) -> Option<Dir> {
        if token.eq_ignore_ascii_case("up")
            || token.eq_ignore_ascii_case("u")
            || token.eq_ignore_ascii_case("north")
            || token.eq_ignore_ascii_case("n")
        {
            Some(Dir::Up)
        } else if token.eq_ignore_ascii_case("down")
            || token.eq_ignore_ascii_case("d")
            || token.eq_ignore_ascii_case("south")
            || token.eq_ignore_ascii_case("s")
        {
            Some(Dir::Down)
        } else if token.eq_ignore_ascii_case("left")
            || token.eq_ignore_ascii_case("l")
            || token.eq_ignore_ascii_case("west")
            || token.eq_ignore_ascii_case("w")
        {
            Some(Dir::Left)
        } else if token.eq_ignore_ascii_case("right")
            || token.eq_ignore_ascii_case("r")
            || token.eq_ignore_ascii_case("east")
            || token.eq_ignore_ascii_case("e")
        {
            Some(Dir::Right)
        } else {
            None
        }
    }

    /// Parse a jump token (`jump-up`/`ju`/`jump-north`, …).
    fn jump_token(token: &str) -> Option<Dir> {
        if token.eq_ignore_ascii_case("jump-up")
            || token.eq_ignore_ascii_case("ju")
            || token.eq_ignore_ascii_case("jump-north")
        {
            Some(Dir::Up)
        } else if token.eq_ignore_ascii_case("jump-down")
            || token.eq_ignore_ascii_case("jd")
            || token.eq_ignore_ascii_case("jump-south")
        {
            Some(Dir::Down)
        } else if token.eq_ignore_ascii_case("jump-left")
            || token.eq_ignore_ascii_case("jl")
            || token.eq_ignore_ascii_case("jump-west")
        {
            Some(Dir::Left)
        } else if token.eq_ignore_ascii_case("jump-right")
            || token.eq_ignore_ascii_case("jr")
            || token.eq_ignore_ascii_case("jump-east")
        {
            Some(Dir::Right)
        } else {
            None
        }
    }

    /// Parse one non-prefixed token into a command.
    fn command_token(token: &str) -> Result<Command, Reject> {
        if let Some(dir) = Self::dir_token(token) {
            return Ok(Command::Move(dir));
        }
        if token.eq_ignore_ascii_case("wait") {
            return Ok(Command::Wait);
        }
        if let Some(dir) = Self::jump_token(token) {
            return Ok(Command::Jump(dir));
        }
        if token.eq_ignore_ascii_case("step") || token.eq_ignore_ascii_case("space") {
            return Ok(Command::Step);
        }
        if token.eq_ignore_ascii_case("demo") || token.eq_ignore_ascii_case("autoplay") {
            return Ok(Command::Demo);
        }
        if token.eq_ignore_ascii_case("manual") || token.eq_ignore_ascii_case("m") {
            return Ok(Command::Manual);
        }
        if token.eq_ignore_ascii_case("_frame") || token.eq_ignore_ascii_case("frame") {
            return Ok(Command::Frame);
        }
        if token.eq_ignore_ascii_case("help") || token.eq_ignore_ascii_case("h") {
            return Ok(Command::Help);
        }
        if token.eq_ignore_ascii_case("menu") || token.eq_ignore_ascii_case("q") {
            return Ok(Command::Menu);
        }
        if token.eq_ignore_ascii_case("new") {
            return Ok(Command::New);
        }
        Err(Reject::Invalid)
    }

    /// Parse one intent line: an optional `MOVE` prefix, a two-token
    /// `jump <dir>`, or one bare command token.
    fn parse_command(line: &[u8]) -> Result<Command, Reject> {
        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut tokens = text.split_ascii_whitespace();
        let first = tokens.next().ok_or(Reject::BadLine)?;

        if first.eq_ignore_ascii_case("MOVE") {
            let token = tokens.next().ok_or(Reject::Invalid)?;
            if tokens.next().is_some() {
                return Err(Reject::Invalid);
            }
            return Self::command_token(token);
        }

        if first.eq_ignore_ascii_case("jump") {
            let token = tokens.next().ok_or(Reject::Invalid)?;
            if tokens.next().is_some() {
                return Err(Reject::Invalid);
            }
            return Self::dir_token(token)
                .map(Command::Jump)
                .ok_or(Reject::Invalid);
        }

        if tokens.next().is_some() {
            return Err(Reject::Invalid);
        }
        Self::command_token(first)
    }

    /// Canonical action token used by the hash and the view.
    fn action_token(action: BymAction) -> &'static str {
        match action {
            BymAction::Move(Dir::Up) => "up",
            BymAction::Move(Dir::Down) => "down",
            BymAction::Move(Dir::Left) => "left",
            BymAction::Move(Dir::Right) => "right",
            BymAction::Move(Dir::None) => "wait",
            BymAction::Jump(Dir::Up) => "jump-up",
            BymAction::Jump(Dir::Down) => "jump-down",
            BymAction::Jump(Dir::Left) => "jump-left",
            BymAction::Jump(Dir::Right) => "jump-right",
            BymAction::Jump(Dir::None) => "jump",
            BymAction::Wait => "wait",
        }
    }

    fn creature_name(kind: CreatureKind) -> &'static str {
        match kind {
            CreatureKind::Cat => "cat",
            CreatureKind::Dog => "dog",
            CreatureKind::Squirrel => "squirrel",
            CreatureKind::Snake => "snake",
            CreatureKind::Hawk => "hawk",
            CreatureKind::Owl => "owl",
        }
    }

    fn creature_glyph(kind: CreatureKind) -> char {
        match kind {
            CreatureKind::Cat => 'C',
            CreatureKind::Dog => 'D',
            CreatureKind::Squirrel => 'Q',
            CreatureKind::Snake => 'N',
            CreatureKind::Hawk => 'H',
            CreatureKind::Owl => 'O',
        }
    }

    fn cell_glyph(cell: Cell) -> char {
        match cell {
            Cell::Wall => '+',
            Cell::Empty => ' ',
            Cell::Crumb => '.',
            Cell::Cheese => 'o',
            Cell::Shield => 'S',
            Cell::Speed => 'V',
            Cell::Boots => 'J',
        }
    }

    /// Render a wall tile as a wall run or junction, like the Theseus board.
    ///
    /// A wall with floor above/below is a horizontal wall (`-`); one with
    /// floor left/right is a vertical wall (`|`); a corner/junction or a solid
    /// wall interior is `+`.
    fn wall_glyph(&self, pos: Pos) -> char {
        let open = |dir| {
            Self::shifted(pos, dir)
                .map(|next| self.game.cell(next).is_walkable())
                .unwrap_or(false)
        };
        let horizontal = open(Dir::Up) || open(Dir::Down);
        let vertical = open(Dir::Left) || open(Dir::Right);
        match (horizontal, vertical) {
            (true, true) => '+',
            (true, false) => '-',
            (false, true) => '|',
            (false, false) => '+',
        }
    }

    fn creature_at(&self, pos: Pos) -> Option<CreatureKind> {
        self.game
            .creatures()
            .find(|creature| creature.alive && creature.respawn == 0 && creature.pos == pos)
            .map(|creature| creature.kind)
    }

    fn status_token(&self) -> &'static str {
        match self.game.status() {
            Status::Playing => "playing",
            Status::Won => "won",
            Status::GameOver => "game-over",
        }
    }

    fn write_event<W: fmt::Write>(out: &mut W, event: Event) -> fmt::Result {
        match event {
            Event::Moved { to } => writeln!(out, "MOVE {} {}", to.r, to.c),
            Event::Jumped { to } => writeln!(out, "JUMP {} {}", to.r, to.c),
            Event::Blocked => writeln!(out, "BLOCKED"),
            Event::AteCrumb { pos, score } => {
                writeln!(out, "CRUMB {} {} +{}", pos.r, pos.c, score)
            }
            Event::AteCheese { pos } => writeln!(out, "CHEESE {} {}", pos.r, pos.c),
            Event::GotShield { pos } => writeln!(out, "SHIELD {} {}", pos.r, pos.c),
            Event::GotSpeed { pos } => writeln!(out, "SPEED {} {}", pos.r, pos.c),
            Event::GotBoots { pos } => writeln!(out, "BOOTS {} {}", pos.r, pos.c),
            Event::BitCat { kind, pos } => {
                writeln!(
                    out,
                    "BITE {} {} {}",
                    Self::creature_name(kind),
                    pos.r,
                    pos.c
                )
            }
            Event::HitBy { kind, pos } => {
                writeln!(out, "HIT {} {} {}", Self::creature_name(kind), pos.r, pos.c)
            }
            Event::ShieldAbsorbed { kind, pos } => writeln!(
                out,
                "ABSORB {} {} {}",
                Self::creature_name(kind),
                pos.r,
                pos.c
            ),
            Event::FriendNudge { kind, pos } => writeln!(
                out,
                "FRIEND {} {} {}",
                Self::creature_name(kind),
                pos.r,
                pos.c
            ),
            Event::LifeLost { lives } => writeln!(out, "LIFE {}", lives),
            Event::LevelCleared => writeln!(out, "CLEARED"),
            Event::GameOver => writeln!(out, "OVER"),
            Event::Nothing => Ok(()),
        }
    }
}

impl Default for ByteYMiceGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for ByteYMiceGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.game = generated_board(seed).unwrap_or_else(|| BymGame::from_level(&DEMO_LEVEL, 42));
        self.seed = seed;
        self.last_dir = Dir::None;
        self.last_action = None;
        self.demo = false;
        self.demo_started = false;
        self.demo_target = None;
        self.anim_frame = 0;
        self.caught = false;
        self.caught_frames = 0;
        self.phase = GamePhase::Active;
        self.hash = Self::seed_hash(seed);
    }

    fn can_submit(&self, seat: u8) -> bool {
        seat == 0 && self.phase == GamePhase::Active
    }

    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        if seat != 0 {
            return Err(Reject::WrongSeat);
        }
        match self.phase {
            GamePhase::Waiting => return Err(Reject::NotReady),
            GamePhase::Over => return Err(Reject::Over),
            GamePhase::Active => {}
        }

        let command = Self::parse_command(line)?;
        if self.caught {
            if matches!(command, Command::Frame) {
                self.anim_frame = self.anim_frame.wrapping_add(1);
                self.caught_frames = self.caught_frames.saturating_add(1);
                let total = TRY_AGAIN.len() as u8 + TRY_AGAIN_HOLD_FRAMES;
                if self.caught_frames >= total {
                    self.caught = false;
                    self.caught_frames = 0;
                }
            }
            // Direction/wait/demo intents are swallowed during the death beat.
            return Ok(());
        }
        if matches!(command, Command::Frame) {
            self.anim_frame = self.anim_frame.wrapping_add(1);
            return Ok(());
        }
        if self.demo
            && matches!(
                command,
                Command::Move(_) | Command::Jump(_) | Command::Wait
            )
        {
            return Err(Reject::Invalid);
        }

        if matches!(command, Command::Demo) {
            if !self.demo || !self.demo_started {
                self.demo = true;
                self.demo_started = true;
                let line = b"DEMO ON\n";
                if out.write_str(core::str::from_utf8(line).unwrap_or("")).is_err() {
                    return Err(Reject::Overflow);
                }
                self.hash = Self::fold(self.hash, line);
            }
            return Ok(());
        }
        if matches!(command, Command::Manual) {
            if self.demo {
                self.demo = false;
                self.demo_started = false;
                let line = b"DEMO OFF\n";
                if out.write_str(core::str::from_utf8(line).unwrap_or("")).is_err() {
                    return Err(Reject::Overflow);
                }
                self.hash = Self::fold(self.hash, line);
            }
            return Ok(());
        }

        let action = match command {
            Command::Move(dir) => BymAction::Move(dir),
            Command::Jump(dir) => BymAction::Jump(dir),
            Command::Wait => BymAction::Wait,
            Command::Step => {
                if self.demo {
                    self.demo_started = true;
                    self.demo_action()
                } else {
                    match self.last_dir {
                        Dir::None => BymAction::Wait,
                        dir => BymAction::Move(dir),
                    }
                }
            }
            Command::Demo | Command::Manual | Command::Frame | Command::Help | Command::Menu => {
                return Ok(())
            }
            Command::New => return Err(Reject::Invalid),
        };

        // Apply to a scratch copy first. The clone keeps the "reject changes
        // nothing" contract local, including the engine's own event buffer.
        let mut next = self.game.clone();
        let events = next.step(action);

        let mut buf = [0u8; 512];
        let mut lost_life = false;
        let len = {
            let mut sink = EventSink::new(&mut buf);
            for &event in events {
                if let Event::LifeLost { lives } = event {
                    if lives > 0 {
                        lost_life = true;
                    }
                }
                if Self::write_event(&mut sink, event).is_err() {
                    return Err(Reject::Overflow);
                }
            }
            sink.len()
        };
        let text = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(text).is_err() {
            return Err(Reject::Overflow);
        }

        let token = Self::action_token(action);
        let mut action_buf = [0u8; 32];
        let action_len = {
            let mut sink = EventSink::new(&mut action_buf);
            if write!(sink, "ACTION {}\n", token).is_err() {
                return Err(Reject::Overflow);
            }
            sink.len()
        };

        // Commit only after the sink accepted the whole event text.
        self.game = next;
        self.last_action = Some(action);
        if let BymAction::Move(dir) | BymAction::Jump(dir) = action {
            self.last_dir = dir;
        }
        self.hash = Self::fold(self.hash, &action_buf[..action_len]);
        if lost_life {
            self.caught = true;
            self.caught_frames = 0;
            self.anim_frame = 0;
        }
        if matches!(self.game.status(), Status::Won | Status::GameOver) {
            self.phase = GamePhase::Over;
        }
        Ok(())
    }

    fn view(&self, _seat: u8, out: &mut EventSink<'_>) {
        let result = (|| -> fmt::Result {
            writeln!(out, "BYM {}x{}", ROWS, COLS)?;

            // Slow presentation cadence: the player is on for one beat and
            // off for the next, enemies change case every four frames, and
            // power-ups shimmer for five frames then hide for two. None of
            // this changes the game tick or hash.
            let player_beat = self.anim_frame % PLAYER_CYCLE_FRAMES;
            let player_visible = if self.caught {
                self.caught_frames % 2 == 0
            } else {
                player_beat < PLAYER_BEAT_FRAMES
            };
            // Freeze the other animated glyphs during the death beat.
            let enemy_lower = !self.caught && (self.anim_frame / ENEMY_CASE_FRAMES) % 2 == 1;
            let powerup_visible = self.caught
                || (self.anim_frame % POWERUP_CYCLE_FRAMES) < POWERUP_VISIBLE_FRAMES;
            for row in 0..ROWS as u8 {
                for col in 0..COLS as u8 {
                    let pos = Pos::new(row, col);
                    let cell = self.game.cell(pos);
                    let glyph = if pos == self.game.mouse() {
                        if player_visible {
                            match self.game.mouse_dir() {
                                Dir::Up | Dir::None => '^',
                                Dir::Right => '>',
                                Dir::Down => 'v',
                                Dir::Left => '<',
                            }
                        } else if cell == Cell::Wall {
                            self.wall_glyph(pos)
                        } else {
                            Self::cell_glyph(cell)
                        }
                    } else if let Some(kind) = self.creature_at(pos) {
                        let glyph = Self::creature_glyph(kind);
                        if enemy_lower {
                            glyph.to_ascii_lowercase()
                        } else {
                            glyph
                        }
                    } else if cell == Cell::Wall {
                        self.wall_glyph(pos)
                    } else if matches!(
                        cell,
                        Cell::Cheese | Cell::Shield | Cell::Speed | Cell::Boots
                    ) {
                        if powerup_visible {
                            Self::cell_glyph(cell)
                        } else {
                            ' '
                        }
                    } else {
                        Self::cell_glyph(cell)
                    };
                    write!(out, "{}", glyph)?;
                }
                writeln!(out)?;
            }

            writeln!(
                out,
                "SCORE {}  LIVES {}  CRUMBS {}  TICK {}",
                self.game.score(),
                self.game.lives(),
                self.game.crumbs_remaining(),
                self.game.tick_count()
            )?;
            writeln!(out, "SEED 0x{:016x}", self.seed)?;
            writeln!(
                out,
                "EFFECTS BITE {}  SHIELD {}  SPEED {}  BOOTS {}  COOLDOWN {}",
                self.game.bite_back_ticks(),
                self.game.shield_ticks(),
                self.game.speed_ticks(),
                self.game.boots_charges(),
                self.game.boots_cooldown()
            )?;

            write!(out, "FRIENDLY")?;
            let mut any = false;
            for creature in self.game.creatures() {
                if creature.alive && creature.respawn == 0 && self.game.is_friendly(creature) {
                    write!(out, " {}", Self::creature_name(creature.kind))?;
                    any = true;
                }
            }
            if !any {
                write!(out, " none")?;
            }
            writeln!(out)?;

            let last = self.last_action.map(Self::action_token).unwrap_or("-");
            let mode = if self.demo {
                if self.demo_started {
                    "demo-auto"
                } else {
                    "demo-ready"
                }
            } else {
                "manual"
            };
            writeln!(
                out,
                "MODE {}  STATUS {}  LAST {}",
                mode,
                self.status_token(),
                last
            )?;
            if self.caught {
                let visible = usize::from(self.caught_frames).min(TRY_AGAIN.len());
                writeln!(out, "{}", &TRY_AGAIN[..visible])?;
            }
            writeln!(out, "HASH {:016x}", self.hash)
        })();
        let _ = result;
    }

    fn actions(&self, seat: u8, out: &mut ActionSet) {
        out.clear();
        if seat != 0 {
            return;
        }
        match self.phase {
            GamePhase::Over => {
                out.push(ActionId::NewMatch, "new", "New match");
                out.push(ActionId::Reset, "seed", "New game with seed");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Active => {
                if self.demo {
                    if self.demo_started {
                        out.push(ActionId::AutoStep, "step", "Step");
                    } else {
                        out.push(ActionId::Autopilot, "demo", "Start demo");
                    }
                    out.push(ActionId::Manual, "manual", "Take control");
                } else {
                    out.push(ActionId::PlayMove, "up", "Up");
                    out.push(ActionId::PlayMove, "down", "Down");
                    out.push(ActionId::PlayMove, "left", "Left");
                    out.push(ActionId::PlayMove, "right", "Right");
                    out.push(ActionId::PlayMove, "wait", "Wait");
                    out.push(ActionId::AutoStep, "step", "Step");
                    if self.game.boots_charges() > 0 && self.game.boots_cooldown() == 0 {
                        out.push(ActionId::PlayMove, "jump-up", "Jump up");
                        out.push(ActionId::PlayMove, "jump-down", "Jump down");
                        out.push(ActionId::PlayMove, "jump-left", "Jump left");
                        out.push(ActionId::PlayMove, "jump-right", "Jump right");
                    }
                }
                out.push(ActionId::Reset, "seed", "New game with seed");
                out.push(ActionId::Frame, "_frame", " ");
                out.push(ActionId::ShowHelp, "h", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Waiting => {
                out.push(ActionId::ShowHelp, "h", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
        }
    }

    fn hash(&self) -> u64 {
        self.hash
    }

    fn phase(&self) -> GamePhase {
        self.phase
    }

    fn winner(&self) -> Option<u8> {
        if self.phase == GamePhase::Over && self.game.status() == Status::Won {
            Some(0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{string::String, vec::Vec};

    fn active() -> ByteYMiceGame {
        let mut game = ByteYMiceGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut ByteYMiceGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 512];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &ByteYMiceGame) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &ByteYMiceGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    fn game_with(map: &[&str], seed: u64) -> ByteYMiceGame {
        ByteYMiceGame::from_ascii(map, seed)
    }

    #[test]
    fn reset_starts_active_on_the_demo_board() {
        let game = active();
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
        assert_eq!(game.game().lives(), 3);
        assert_eq!(game.game().score(), 0);
        assert_eq!(game.game().mouse(), Pos::new(1, 1));
        assert!(game.game().crumbs_remaining() > 0);
        assert_eq!(game.last_dir(), Dir::None);
        assert_eq!(game.last_action(), None);

        let listed = actions(&game, 0);
        assert_eq!(
            listed,
            vec![
                (ActionId::PlayMove, "up".to_string(), "Up".to_string()),
                (ActionId::PlayMove, "down".to_string(), "Down".to_string()),
                (ActionId::PlayMove, "left".to_string(), "Left".to_string()),
                (ActionId::PlayMove, "right".to_string(), "Right".to_string()),
                (ActionId::PlayMove, "wait".to_string(), "Wait".to_string()),
                (ActionId::AutoStep, "step".to_string(), "Step".to_string()),
                (ActionId::Reset, "seed".to_string(), "New game with seed".to_string()),
                (ActionId::Frame, "_frame".to_string(), " ".to_string()),
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        assert!(!listed.iter().any(|(_, token, _)| token.starts_with("jump")));
        assert!(actions(&game, 1).is_empty());

        let text = view(&game);
        assert!(text.starts_with("BYM 15x19\n"), "{text}");
        let board: Vec<&str> = text.lines().skip(1).take(15).collect();
        assert_eq!(board.len(), 15);
        assert!(
            board.iter().all(|line| line.chars().count() == 19),
            "{text}"
        );
        assert!(board[1].chars().nth(1) == Some('^'), "{text}");
    }

    #[test]
    fn generated_boards_are_seeded_and_not_the_demo_layout() {
        let mut a = ByteYMiceGame::new();
        a.reset(43);
        let mut b = ByteYMiceGame::new();
        b.reset(43);
        assert_eq!(a.hash(), b.hash());
        let a_view = view(&a);
        assert_eq!(a_view, view(&b));
        assert!(!a_view.contains('#'), "{a_view}");
        for glyph in ['C', 'D', 'Q', 'N', 'H', 'O', 'S', 'V', 'J', 'o'] {
            assert!(a_view.contains(glyph), "missing {glyph}:\n{a_view}");
        }
        let board: Vec<&str> = a_view.lines().skip(1).take(15).collect();
        assert!(board.iter().all(|line| line.chars().count() == 19), "{a_view}");

        let mut c = ByteYMiceGame::new();
        c.reset(44);
        assert_ne!(view(&a), view(&c));
    }

    #[test]
    fn move_right_emits_move_and_changes_the_hash() {
        let mut game = active();
        let before = game.hash();
        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("MOVE 1 2\n"), "{text}");
        assert!(text.contains("CRUMB 1 2 +10\n"), "{text}");
        assert_eq!(game.game().mouse(), Pos::new(1, 2));
        let text = view(&game);
        assert!(text.lines().nth(2).is_some_and(|row| row.chars().nth(2) == Some('>')));
        assert_ne!(game.hash(), before);
        assert_eq!(game.last_dir(), Dir::Right);
        assert_eq!(game.last_action(), Some(BymAction::Move(Dir::Right)));
        assert_eq!(game.game().tick_count(), 1);
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn blocked_move_still_advances_tick_and_hash() {
        let mut game = active();
        let before_tick = game.game().tick_count();
        let before_hash = game.hash();
        let (result, text) = submit(&mut game, 0, "up");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "BLOCKED\n");
        assert_eq!(game.game().mouse(), Pos::new(1, 1));
        assert_eq!(game.game().tick_count(), before_tick + 1);
        assert_ne!(game.hash(), before_hash);
        assert_eq!(game.last_dir(), Dir::Up);
    }

    #[test]
    fn step_repeats_the_last_direction_and_waits_initially() {
        let mut game = active();
        let (result, text) = submit(&mut game, 0, "step");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "");
        assert_eq!(game.game().tick_count(), 1);
        assert_eq!(game.last_action(), Some(BymAction::Wait));
        assert_eq!(game.last_dir(), Dir::None);

        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(game.last_dir(), Dir::Right);
        let (result, text) = submit(&mut game, 0, "step");
        assert_eq!(result, Ok(()));
        assert!(text.contains("MOVE 1 3\n"), "{text}");
        assert_eq!(game.game().mouse(), Pos::new(1, 3));
        assert_eq!(game.last_action(), Some(BymAction::Move(Dir::Right)));
    }

    #[test]
    fn jump_actions_are_gated_on_boots_and_cooldown() {
        // Mouse, boots, wall, floor: jumping right clears the wall.
        let mut game = game_with(
            &[
                "###################",
                "#MJ#..#############",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            7,
        );
        assert!(!actions(&game, 0)
            .iter()
            .any(|(_, t, _)| t.starts_with("jump")));

        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert!(game.game().boots_charges() > 0);
        assert_eq!(game.game().boots_cooldown(), 0);
        let listed = actions(&game, 0);
        for token in ["jump-up", "jump-down", "jump-left", "jump-right"] {
            assert!(
                listed.iter().any(|(_, t, _)| t == token),
                "missing {token}: {listed:?}"
            );
        }

        // The two-token spelling is accepted; this one is blocked by the top wall.
        let (result, text) = submit(&mut game, 0, "jump up");
        assert_eq!(result, Ok(()));
        assert!(text.contains("BLOCKED"), "{text}");

        let (result, text) = submit(&mut game, 0, "jump-right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("JUMP 1 4\n"), "{text}");
        assert_eq!(game.game().mouse(), Pos::new(1, 4));
        assert!(game.game().boots_cooldown() > 0);
        assert!(!actions(&game, 0)
            .iter()
            .any(|(_, t, _)| t.starts_with("jump")));
    }

    #[test]
    fn clearing_the_last_crumb_wins() {
        let mut game = game_with(
            &[
                "###################",
                "#M.################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            9,
        );
        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("CRUMB 1 2 +10\n"), "{text}");
        assert!(text.ends_with("CLEARED\n"), "{text}");
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert!(!game.can_submit(0));
        assert_eq!(
            actions(&game, 0),
            vec![
                (
                    ActionId::NewMatch,
                    "new".to_string(),
                    "New match".to_string()
                ),
                (
                    ActionId::Reset,
                    "seed".to_string(),
                    "New game with seed".to_string()
                ),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        assert_eq!(submit(&mut game, 0, "right").0, Err(Reject::Over));
    }

    #[test]
    fn hostile_contact_hits_and_loses_a_life() {
        let mut game = game_with(
            &[
                "###################",
                "#M.C.##############",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            11,
        );
        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("HIT cat 1 2\n"), "{text}");
        assert!(text.contains("LIFE 2\n"), "{text}");
        assert_eq!(game.game().lives(), 2);
        assert_eq!(game.game().mouse(), Pos::new(1, 1));
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn life_loss_runs_a_typed_try_again_beat_before_resuming() {
        let mut game = game_with(
            &[
                "###################",
                "#M.C.##############",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            31,
        );
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert!(game.is_caught());
        let tick = game.game().tick_count();
        // Gameplay intents are swallowed during the death beat.
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(game.game().tick_count(), tick);

        // The message grows one character per presentation frame.
        assert_eq!(submit(&mut game, 0, "_frame").0, Ok(()));
        assert!(view(&game).contains("T\n"), "{}", view(&game));
        for _ in 1..TRY_AGAIN.len() {
            assert_eq!(submit(&mut game, 0, "_frame").0, Ok(()));
        }
        assert!(view(&game).contains(TRY_AGAIN), "{}", view(&game));

        for _ in 0..TRY_AGAIN_HOLD_FRAMES {
            assert_eq!(submit(&mut game, 0, "_frame").0, Ok(()));
        }
        assert!(!game.is_caught());
        assert!(!view(&game).contains(TRY_AGAIN));
        let tick = game.game().tick_count();
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(game.game().tick_count(), tick + 1);
    }

    #[test]
    fn shield_absorbs_a_hit_without_losing_a_life() {
        let mut game = game_with(
            &[
                "###################",
                "#MS.C##############",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            13,
        );
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert!(game.game().shield_ticks() > 0);
        let lives = game.game().lives();
        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("ABSORB cat 1 3\n"), "{text}");
        assert_eq!(game.game().lives(), lives);
        assert_eq!(game.game().shield_ticks(), 0);
    }

    #[test]
    fn dog_is_friendly_while_the_shield_is_active() {
        let mut game = game_with(
            &[
                "###################",
                "#MS.D.#############",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            17,
        );
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        let lives = game.game().lives();
        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert!(text.contains("FRIEND dog 1 4\n"), "{text}");
        assert_eq!(game.game().lives(), lives);
    }

    #[test]
    fn demo_mode_arms_and_solves_a_single_crumb_level() {
        let mut game = game_with(
            &[
                "###################",
                "#M.################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
                "###################",
            ],
            23,
        );
        game.arm_demo();
        assert!(game.is_demo());
        assert!(!game.demo_started());
        let pending = actions(&game, 0);
        assert!(pending.iter().any(|(_, token, _)| token == "demo"));
        assert!(pending.iter().any(|(_, token, _)| token == "manual"));
        assert!(!pending.iter().any(|(_, token, _)| token == "right"));
        assert!(view(&game).contains("MODE demo-ready"));

        let (result, text) = submit(&mut game, 0, "demo");
        assert_eq!(result, Ok(()));
        assert!(text.contains("DEMO ON\n"), "{text}");
        assert!(game.demo_started());
        assert!(actions(&game, 0)
            .iter()
            .any(|(_, token, _)| token == "step"));

        let (result, text) = submit(&mut game, 0, "step");
        assert_eq!(result, Ok(()), "{text}");
        assert_eq!(game.game().status(), Status::Won);
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert!(view(&game).contains("MODE demo-auto"));
    }

    #[test]
    fn demo_mode_makes_progress_on_the_demo_board() {
        let mut game = active();
        game.arm_demo();
        assert_eq!(submit(&mut game, 0, "demo").0, Ok(()));
        let start = game.game().crumbs_remaining();
        for _ in 0..80 {
            if game.phase() == GamePhase::Over {
                break;
            }
            assert_eq!(submit(&mut game, 0, "step").0, Ok(()));
        }
        assert!(game.game().tick_count() > 0);
        assert!(game.game().score() > 0);
        assert!(game.game().crumbs_remaining() < start);
    }

    #[test]
    fn manual_returns_control_without_resetting_the_board() {
        let mut game = active();
        game.arm_demo();
        assert_eq!(submit(&mut game, 0, "demo").0, Ok(()));
        let mouse = game.game().mouse();
        let (result, text) = submit(&mut game, 0, "manual");
        assert_eq!(result, Ok(()));
        assert!(text.contains("DEMO OFF\n"), "{text}");
        assert!(!game.is_demo());
        assert_eq!(game.game().mouse(), mouse);
        assert!(actions(&game, 0)
            .iter()
            .any(|(_, token, _)| token == "right"));
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
    }

    #[test]
    fn wrong_seat_help_menu_and_invalid_tokens_change_nothing() {
        let mut game = active();
        let before = game.clone();

        assert_eq!(submit(&mut game, 1, "right").0, Err(Reject::WrongSeat));
        assert_eq!(submit(&mut game, 2, "step").0, Err(Reject::WrongSeat));
        assert_eq!(game, before);

        for line in ["help", "h", "menu", "q"] {
            let (result, text) = submit(&mut game, 0, line);
            assert_eq!(result, Ok(()), "{line}");
            assert_eq!(text, "", "{line}");
            assert_eq!(game, before, "{line}");
        }

        for line in [
            "",
            "x",
            "MOVE",
            "MOVE x",
            "up down",
            "jump sideways",
            "5",
            "new",
            "NEW",
        ] {
            assert!(submit(&mut game, 0, line).0.is_err(), "{line:?}");
            assert_eq!(game, before, "{line:?}");
        }
    }

    #[test]
    fn hash_is_deterministic_across_identical_sequences() {
        let run = |seed: u64| {
            let mut game = ByteYMiceGame::new();
            game.reset(seed);
            let mut transcript = String::new();
            for token in ["right", "down", "right", "step", "left", "up", "wait"] {
                let (result, text) = submit(&mut game, 0, token);
                assert_eq!(result, Ok(()), "{token}: {text}");
                transcript.push_str(&text);
            }
            (game.hash(), transcript)
        };
        let (hash_a, text_a) = run(42);
        let (hash_b, text_b) = run(42);
        assert_eq!(text_a, text_b);
        assert_eq!(hash_a, hash_b);

        let (hash_c, _) = run(43);
        assert_ne!(hash_a, hash_c);

        let mut game = active();
        let start = game.hash();
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_ne!(game.hash(), start);
        game.reset(42);
        assert_eq!(game.hash(), start);
    }

    #[test]
    fn view_shows_the_full_board_and_hud() {
        let game = active();
        let text = view(&game);
        for glyph in [
            '-', '|', '+', '.', 'o', 'S', 'V', 'J', '^', 'C', 'D', 'Q', 'N', 'H', 'O',
        ] {
            assert!(text.contains(glyph), "missing {glyph}:\n{text}");
        }
        assert!(text.contains("SCORE 0  LIVES 3  CRUMBS "), "{text}");
        assert!(!text.contains('#'), "wall tiles should use +|- glyphs:\n{text}");
        assert!(
            text.contains("EFFECTS BITE 0  SHIELD 0  SPEED 0  BOOTS 0  COOLDOWN 0"),
            "{text}"
        );
        // The engine starts quiet, so the owl is friendly; the dog is not.
        assert!(text.contains("FRIENDLY owl\n"), "{text}");
        assert!(text.contains("STATUS playing  LAST -\n"), "{text}");
        assert!(text.contains("HASH "), "{text}");

        let mut moved = active();
        assert_eq!(submit(&mut moved, 0, "right").0, Ok(()));
        let moved_text = view(&moved);
        assert!(moved_text.contains("FRIENDLY none\n"), "{moved_text}");
        assert!(
            moved_text.contains("STATUS playing  LAST right\n"),
            "{moved_text}"
        );
    }

    #[test]
    fn animation_frames_flash_the_player_and_oscillate_creatures() {
        let mut game = active();
        let before = game.clone();
        let first = view(&game);
        let first_board: Vec<&str> = first.lines().skip(1).take(15).collect();
        assert_eq!(first_board[1].chars().nth(1), Some('^'));
        assert!(first_board[1].contains('C'), "{first}");

        // Four frames put the player in the invisible half of the six-frame
        // beat and enemies in the lowercase half of their four-frame case beat.
        for _ in 0..4 {
            assert_eq!(submit(&mut game, 0, "_frame").0, Ok(()));
        }
        assert_eq!(game.game().tick_count(), before.game().tick_count());
        assert_eq!(game.hash(), before.hash());
        let hidden = view(&game);
        let hidden_board: Vec<&str> = hidden.lines().skip(1).take(15).collect();
        assert_ne!(hidden_board[1].chars().nth(1), Some('^'));
        assert!(hidden_board[1].contains('c'), "{hidden}");

        // A frame is presentation-only and the next accepted tick still moves.
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(game.game().tick_count(), 1);
    }

    #[test]
    fn powerups_flash_faster_than_the_player_beat() {
        let mut game = active();
        let mut seen = [false; 7];
        for frame in 0..7 {
            let text = view(&game);
            let board: Vec<&str> = text.lines().skip(1).take(15).collect();
            // Shield pickup at row 4, column 7.
            seen[frame] = board[4].chars().nth(7) == Some('S');
            assert_eq!(submit(&mut game, 0, "_frame").0, Ok(()));
        }
        assert_eq!(seen, [true, true, true, true, true, false, false]);
    }

    #[test]
    fn contract_and_action_vocabulary_are_declared() {
        let contract = ByteYMiceGame::new().contract();
        assert_eq!(contract.game, "byte-y-mice");
        assert_eq!(contract.variant, "solo");
        assert_eq!(contract.seats, 1);
        assert_eq!(contract.version, 1);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
        assert_ne!(contract.fingerprint(), 0);
        assert!(contract.matches(contract.fingerprint()));

        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
            assert!(CONTRACT.actions.contains(action));
        }
        for id in [
            ActionId::PlayMove,
            ActionId::AutoStep,
            ActionId::ShowHelp,
            ActionId::Menu,
            ActionId::NewMatch,
        ] {
            assert!(ACTIONS.iter().any(|a| a.id == id));
        }

        let mut manifest = String::new();
        CONTRACT.write_manifest(&mut manifest).unwrap();
        assert!(manifest.contains("game|byte-y-mice"));
        assert!(manifest.contains("variant|solo"));
        assert!(manifest.contains("seats|1"));
        assert!(manifest.contains("turn_mode|alternating"));
        assert!(manifest.contains("visibility|open"));
        assert!(CONTRACT.manifest.contains("board 15x19"));
        assert!(CONTRACT.manifest.contains("level demo"));
        assert!(CONTRACT.manifest.contains("friendliness"));
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("`auto_step`"));
        assert!(manual.contains("Seats: 1"));
        assert!(manual.contains("Visibility: open"));
    }

    #[test]
    fn snapshot_is_declared_unsupported() {
        let game = active();
        let mut buf = [0u8; 256];
        assert!(game.snapshot(&mut buf).is_none());
        let mut target = active();
        assert!(!target.restore(b"BYTE-Y-MICE 1\n"));
    }

    #[test]
    fn one_seat_referee_activates_after_its_only_join() {
        use crate::referee::{Config, Referee, RefereePhase};

        let mut referee = Referee::new(Config::new(10, 42), ByteYMiceGame::new());
        let fingerprint = referee.contract().fingerprint();
        referee.join(0, fingerprint, "mouse").expect("seat 0");
        assert_eq!(referee.phase(), RefereePhase::Active);
        assert_eq!(referee.seat_count(), 1);
    }
}
