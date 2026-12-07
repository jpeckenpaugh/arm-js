//! A deterministic, `no_std` state machine for **Theseus**, Claude Shannon's
//! 1950 relay-based maze-solving mouse.
//!
//! Vendored unchanged (except for this header and the removal of the crate-level
//! `#![no_std]` attribute) into arm-rs `game-core` from
//! `gh://jpeckenpaugh/theseus` `lib.rs` (`theseus-sm` 0.1.0). The rules/state
//! machine are the upstream code; the adapter that gives it a GAP/1 contract is
//! [`crate::theseus`].
//!
//! Upstream: <https://github.com/jpeckenpaugh/theseus>
//!
//! MIT OR Apache-2.0. Copyright (c) 2026 The theseus-sm Authors.
//!
//! - `LICENSE-MIT`: <https://github.com/jpeckenpaugh/theseus/blob/main/LICENSE-MIT>
//! - `LICENSE-APACHE`: <https://github.com/jpeckenpaugh/theseus/blob/main/LICENSE-APACHE>
//!
//! The crate has two surfaces:
//!
//! * [`Theseus::autopilot_step`] runs the historical explore/goal strategy from
//!   Shannon's 1951 paper, as implemented by the HNF museum replica and the
//!   `raigl/TheseusSimProcessing` simulator.
//! * [`Theseus::apply`] exposes the same machine as an action-driven
//!   environment: an agent chooses a direction, the mouse turns, attempts the
//!   move, and the relay memory records the outcome. This is the surface to use
//!   when evaluating learned policies.
//!
//! The core is dependency-free and allocation-free. It targets a 5x5 maze with
//! reconfigurable interior walls, a goal in any cell, and one 2-bit
//! "last exit direction" per cell.
//!
//! # Faithfulness notes
//!
//! * Memory starts at [`Direction::East`], matching the HNF replica's
//!   `resetExitDirs`.
//! * The default turn is **clockwise**, matching the HNF replica's
//!   `TURN_MOUSE` (its direction order is N, W, S, E) and the 1952
//!   *Electrical Engineering* description. Shannon's spoken answer used the
//!   word "counterclockwise"; use [`Theseus::with_turn`] to switch.
//! * On a wall contact, the stored exit direction is rotated one step. On a
//!   successful exit, it is replaced by the chosen direction.
//! * In explore mode the first choice after entering a cell is one turn from
//!   the stored direction, and the direction back to the previous cell is
//!   skipped once. In goal mode the stored direction is followed directly.
//! * Goal mode abandons after [`GOAL_TIMEOUT`] cell entries without reaching the
//!   goal, then returns to exploration without clearing memory.

use core::fmt;

/// Side length of the maze.
pub const GRID: usize = 5;
/// Number of cells in the maze.
pub const N_CELLS: usize = GRID * GRID;
/// Number of possible movement actions (one per direction).
pub const N_ACTIONS: usize = 4;
/// Number of cell entries in goal mode before falling back to exploration.
pub const GOAL_TIMEOUT: u16 = 24;

/// Canonical observation length. See [`Theseus::write_observation`].
pub const N_OBS: usize = 168;

// Observation layout.
const OBS_MEMORY: usize = 0; // 25 cells * 4 directions
const OBS_WALLS: usize = OBS_MEMORY + N_CELLS * 4; // 4
const OBS_GOAL: usize = OBS_WALLS + 4; // 25
const OBS_POS: usize = OBS_GOAL + N_CELLS; // 25
const OBS_HEADING: usize = OBS_POS + N_CELLS; // 4
const OBS_MODE: usize = OBS_HEADING + 4; // 2
const OBS_ENTRY: usize = OBS_MODE + 2; // 4
const OBS_ENTRY_LOCK: usize = OBS_ENTRY + 4; // 1
const OBS_GOAL_MOVES: usize = OBS_ENTRY_LOCK + 1; // 1
const OBS_STATUS: usize = OBS_GOAL_MOVES + 1; // 1
const OBS_JUST_ENTERED: usize = OBS_STATUS + 1; // 1

/// A cardinal direction.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Direction {
    North = 0,
    East = 1,
    South = 2,
    West = 3,
}

impl Direction {
    /// All directions in observation/mask order: N, E, S, W.
    pub const ALL: [Direction; 4] = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];

    /// Index in `0..4`.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The opposite direction.
    pub const fn opposite(self) -> Direction {
        match self {
            Direction::North => Direction::South,
            Direction::East => Direction::West,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
        }
    }

    /// Rotate 90 degrees in the given direction.
    pub const fn turn(self, turn: TurnDirection) -> Direction {
        match turn {
            TurnDirection::Clockwise => match self {
                Direction::North => Direction::East,
                Direction::East => Direction::South,
                Direction::South => Direction::West,
                Direction::West => Direction::North,
            },
            TurnDirection::CounterClockwise => match self {
                Direction::North => Direction::West,
                Direction::West => Direction::South,
                Direction::South => Direction::East,
                Direction::East => Direction::North,
            },
        }
    }

    /// Row/column delta for a step in this direction.
    pub const fn delta(self) -> (i8, i8) {
        match self {
            Direction::North => (-1, 0),
            Direction::East => (0, 1),
            Direction::South => (1, 0),
            Direction::West => (0, -1),
        }
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Direction::North => "N",
            Direction::East => "E",
            Direction::South => "S",
            Direction::West => "W",
        })
    }
}

/// Which way the mouse turns when the strategy rotates.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TurnDirection {
    Clockwise,
    CounterClockwise,
}

/// A cell in the 5x5 grid, stored as a row-major index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell(u8);

impl Cell {
    /// Construct a cell from zero-based `row` and `col`.
    pub const fn new(row: u8, col: u8) -> Option<Cell> {
        if row < GRID as u8 && col < GRID as u8 {
            Some(Cell(row * GRID as u8 + col))
        } else {
            None
        }
    }

    /// Construct a cell from a row-major index in `0..25`.
    pub const fn from_index(index: u8) -> Option<Cell> {
        if index < N_CELLS as u8 {
            Some(Cell(index))
        } else {
            None
        }
    }

    /// Row-major index in `0..25`.
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// Zero-based row.
    pub const fn row(self) -> u8 {
        self.0 / GRID as u8
    }

    /// Zero-based column.
    pub const fn col(self) -> u8 {
        self.0 % GRID as u8
    }

    /// The neighboring cell in `dir`, or `None` off the board.
    pub const fn neighbor(self, dir: Direction) -> Option<Cell> {
        let (dr, dc) = dir.delta();
        let row = self.row() as i8 + dr;
        let col = self.col() as i8 + dc;
        if row >= 0 && row < GRID as i8 && col >= 0 && col < GRID as i8 {
            Some(Cell(row as u8 * GRID as u8 + col as u8))
        } else {
            None
        }
    }
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({},{})", self.row(), self.col())
    }
}

// Horizontal walls: (GRID + 1) rows x GRID columns = 30 bits.
const H_MASK: u32 = (1u32 << 30) - 1;
// Vertical walls: GRID rows x (GRID + 1) columns = 30 bits.
const V_MASK: u32 = (1u32 << 30) - 1;

const BOUNDARY_H: u32 = {
    let mut mask = 0u32;
    let mut col = 0usize;
    while col < GRID {
        mask |= 1u32 << col;
        mask |= 1u32 << (GRID * GRID + col);
        col += 1;
    }
    mask
};

const BOUNDARY_V: u32 = {
    let mut mask = 0u32;
    let mut row = 0usize;
    while row < GRID {
        mask |= 1u32 << (row * (GRID + 1));
        mask |= 1u32 << (row * (GRID + 1) + GRID);
        row += 1;
    }
    mask
};

/// The reconfigurable 5x5 maze.
///
/// Walls live on cell edges. `horizontal` has `6 * 5` bits (a wall above each
/// cell row, including the top and bottom boundary); `vertical` has `5 * 6`
/// bits (a wall left of each cell column, including the left and right
/// boundary). The two cells sharing an interior wall see the same bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Maze {
    horizontal: u32,
    vertical: u32,
}

impl Maze {
    /// A maze with boundary walls and no interior partitions.
    pub const fn open() -> Maze {
        Maze {
            horizontal: BOUNDARY_H,
            vertical: BOUNDARY_V,
        }
    }

    /// A maze with boundary walls and no interior partitions.
    pub const fn boundary() -> Maze {
        Maze::open()
    }

    /// Build from raw horizontal/vertical masks. Boundary bits are forced on.
    pub const fn from_masks(horizontal: u32, vertical: u32) -> Maze {
        Maze {
            horizontal: (horizontal & H_MASK) | BOUNDARY_H,
            vertical: (vertical & V_MASK) | BOUNDARY_V,
        }
    }

    /// Raw horizontal wall mask (30 bits).
    pub const fn horizontal_mask(self) -> u32 {
        self.horizontal
    }

    /// Raw vertical wall mask (30 bits).
    pub const fn vertical_mask(self) -> u32 {
        self.vertical
    }

    /// Whether the cell has a wall on the given side.
    pub const fn has_wall(self, cell: Cell, dir: Direction) -> bool {
        let row = cell.row() as u32;
        let col = cell.col() as u32;
        match dir {
            Direction::North => self.horizontal & (1u32 << (row * GRID as u32 + col)) != 0,
            Direction::South => self.horizontal & (1u32 << ((row + 1) * GRID as u32 + col)) != 0,
            Direction::West => self.vertical & (1u32 << (row * (GRID as u32 + 1) + col)) != 0,
            Direction::East => self.vertical & (1u32 << (row * (GRID as u32 + 1) + col + 1)) != 0,
        }
    }

    /// Set or clear the wall on one side of a cell. Boundary walls cannot be
    /// removed.
    pub fn set_wall(&mut self, cell: Cell, dir: Direction, present: bool) {
        match dir {
            Direction::North => {
                if cell.row() > 0 {
                    set_bit(
                        &mut self.horizontal,
                        cell.row() as u32 * GRID as u32 + cell.col() as u32,
                        present,
                    );
                }
            }
            Direction::South => {
                if cell.row() + 1 < GRID as u8 {
                    set_bit(
                        &mut self.horizontal,
                        (cell.row() as u32 + 1) * GRID as u32 + cell.col() as u32,
                        present,
                    );
                }
            }
            Direction::West => {
                if cell.col() > 0 {
                    set_bit(
                        &mut self.vertical,
                        cell.row() as u32 * (GRID as u32 + 1) + cell.col() as u32,
                        present,
                    );
                }
            }
            Direction::East => {
                if cell.col() + 1 < GRID as u8 {
                    set_bit(
                        &mut self.vertical,
                        cell.row() as u32 * (GRID as u32 + 1) + cell.col() as u32 + 1,
                        present,
                    );
                }
            }
        }
    }

    /// Toggle the wall on one side of a cell. Boundary walls do not change.
    pub fn toggle_wall(&mut self, cell: Cell, dir: Direction) {
        let present = self.has_wall(cell, dir);
        self.set_wall(cell, dir, !present);
    }

    fn set_h(&mut self, row: u8, col: u8, present: bool) {
        set_bit(
            &mut self.horizontal,
            row as u32 * GRID as u32 + col as u32,
            present,
        );
    }

    fn set_v(&mut self, row: u8, col: u8, present: bool) {
        set_bit(
            &mut self.vertical,
            row as u32 * (GRID as u32 + 1) + col as u32,
            present,
        );
    }

    /// Parse the 11-line ASCII layout used by `raigl/TheseusSimProcessing`'s
    /// `*.maze` files.
    ///
    /// ```text
    /// +--+--+--+--+--+
    /// |           |  |
    /// +  +  +  +--+  +
    /// ...
    /// ```
    pub fn from_ascii(text: &str) -> Result<Maze, MazeParseError> {
        let mut lines = [""; 11];
        let mut count = 0usize;

        for raw in text.lines() {
            let line = raw.trim_end_matches([' ', '\r']);
            if line.is_empty() {
                continue;
            }
            if count == lines.len() {
                return Err(MazeParseError::WrongLineCount { found: count + 1 });
            }
            lines[count] = line;
            count += 1;
        }

        if count != lines.len() {
            return Err(MazeParseError::WrongLineCount { found: count });
        }

        let mut maze = Maze::boundary();

        // Interior horizontal walls: rows 1..=4, i.e. lines 2, 4, 6, 8.
        for row in 1..GRID {
            let line = lines[2 * row];
            for col in 0..GRID {
                let start = 3 * col + 1;
                let a = line.as_bytes().get(start).copied().unwrap_or(b' ');
                let b = line.as_bytes().get(start + 1).copied().unwrap_or(b' ');
                match (a, b) {
                    (b'-', b'-') => maze.set_h(row as u8, col as u8, true),
                    (b' ', b' ') => maze.set_h(row as u8, col as u8, false),
                    _ => {
                        return Err(MazeParseError::BadHorizontalSegment {
                            line: 2 * row,
                            cell: col,
                        })
                    }
                }
            }
        }

        // Interior vertical walls: columns 1..=4 on the five cell rows.
        for row in 0..GRID {
            let line = lines[2 * row + 1];
            for col in 1..GRID {
                match line.as_bytes().get(3 * col).copied().unwrap_or(b' ') {
                    b'|' => maze.set_v(row as u8, col as u8, true),
                    b' ' => maze.set_v(row as u8, col as u8, false),
                    _ => {
                        return Err(MazeParseError::BadVerticalSegment {
                            line: 2 * row + 1,
                            cell: col,
                        })
                    }
                }
            }
        }

        Ok(maze)
    }
}

impl Default for Maze {
    fn default() -> Maze {
        Maze::open()
    }
}

fn set_bit(mask: &mut u32, index: u32, present: bool) {
    if present {
        *mask |= 1u32 << index;
    } else {
        *mask &= !(1u32 << index);
    }
}

/// Error from [`Maze::from_ascii`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MazeParseError {
    WrongLineCount { found: usize },
    BadHorizontalSegment { line: usize, cell: usize },
    BadVerticalSegment { line: usize, cell: usize },
}

impl fmt::Display for MazeParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MazeParseError::WrongLineCount { found } => {
                write!(f, "expected 11 lines, found {found}")
            }
            MazeParseError::BadHorizontalSegment { line, cell } => {
                write!(f, "bad horizontal segment at line {line}, cell {cell}")
            }
            MazeParseError::BadVerticalSegment { line, cell } => {
                write!(f, "bad vertical segment at line {line}, cell {cell}")
            }
        }
    }
}

/// Explore or goal-following mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Explore,
    Goal,
}

/// Whether a run is still active.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Running,
    Solved,
}

/// One movement attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Turn to face `direction` and attempt to step into it.
    Move(Direction),
}

impl Action {
    pub const fn direction(self) -> Direction {
        match self {
            Action::Move(direction) => direction,
        }
    }
}

/// Outcome of [`Theseus::apply`] or [`Theseus::autopilot_step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepResult {
    /// The action was accepted. Only false after the goal has been reached.
    pub valid: bool,
    /// The mouse entered the next cell.
    pub moved: bool,
    /// The whiskers hit a wall. The mouse stayed put; memory was rotated.
    pub bumped: bool,
    /// This move entered the goal cell.
    pub reached_goal: bool,
    /// Goal mode exceeded [`GOAL_TIMEOUT`] and returned to exploration.
    pub timed_out: bool,
    pub from: Cell,
    pub to: Cell,
    pub direction: Direction,
    pub mode: Mode,
    pub status: Status,
}

impl StepResult {
    /// True if the machine produced a movement or a bump.
    pub const fn advanced(self) -> bool {
        self.moved || self.bumped
    }
}

/// The Theseus machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Theseus {
    maze: Maze,
    memory: [Direction; N_CELLS],
    pos: Cell,
    heading: Direction,
    goal: Cell,
    mode: Mode,
    entry: Option<Direction>,
    entry_lock: bool,
    just_entered: bool,
    goal_moves: u16,
    run_moves: u32,
    status: Status,
    turn: TurnDirection,
}

impl Theseus {
    /// Create an exploring machine with memory initialized to East.
    pub fn new(maze: Maze, start: Cell, goal: Cell) -> Theseus {
        Theseus::with_turn(maze, start, goal, TurnDirection::Clockwise)
    }

    /// Create a machine with an explicit turn direction.
    pub fn with_turn(maze: Maze, start: Cell, goal: Cell, turn: TurnDirection) -> Theseus {
        Theseus {
            maze,
            memory: [Direction::East; N_CELLS],
            pos: start,
            heading: Direction::East,
            goal,
            mode: Mode::Explore,
            entry: None,
            entry_lock: false,
            just_entered: false,
            goal_moves: 0,
            run_moves: 0,
            status: Status::Running,
            turn,
        }
    }

    /// Parse an ASCII maze and create a machine at `start` with `goal`.
    pub fn from_ascii(text: &str, start: Cell, goal: Cell) -> Result<Theseus, MazeParseError> {
        Ok(Theseus::new(Maze::from_ascii(text)?, start, goal))
    }

    /// Reset the position and counters for a new exploration run. Memory is
    /// preserved.
    pub fn start_explore(&mut self, start: Cell) {
        self.start_run(start, Mode::Explore);
    }

    /// Set the mouse down on a cell without clearing relay memory.
    ///
    /// This is the manual-placement path: the heading follows the direction
    /// remembered for that cell, the entry latch is cleared, and the run is
    /// marked active again. The current mode is preserved.
    pub fn place_mouse(&mut self, cell: Cell) {
        self.pos = cell;
        self.heading = self.memory[cell.index()];
        self.entry = None;
        self.entry_lock = false;
        self.just_entered = false;
        self.goal_moves = 0;
        self.run_moves = 0;
        self.status = Status::Running;
    }

    /// Reset the position and counters for a new goal-following run. Memory is
    /// preserved, which is the whole point of the relay bank.
    pub fn start_goal_run(&mut self, start: Cell) {
        self.start_run(start, Mode::Goal);
    }

    fn start_run(&mut self, start: Cell, mode: Mode) {
        self.pos = start;
        self.heading = Direction::East;
        self.mode = mode;
        self.entry = None;
        self.entry_lock = false;
        self.just_entered = false;
        self.goal_moves = 0;
        self.run_moves = 0;
        self.status = Status::Running;
    }

    /// Restore every cell's memory to `direction`.
    pub fn reset_memory(&mut self, direction: Direction) {
        self.memory = [direction; N_CELLS];
    }

    /// The maze being navigated.
    pub const fn maze(&self) -> &Maze {
        &self.maze
    }

    /// Set or clear a wall without clearing relay memory.
    pub fn set_wall(&mut self, cell: Cell, dir: Direction, present: bool) {
        self.maze.set_wall(cell, dir, present);
    }

    /// Toggle a wall without clearing relay memory.
    pub fn toggle_wall(&mut self, cell: Cell, dir: Direction) {
        self.maze.toggle_wall(cell, dir);
    }

    /// Current cell.
    pub const fn position(&self) -> Cell {
        self.pos
    }

    /// Current facing direction.
    pub const fn heading(&self) -> Direction {
        self.heading
    }

    /// Goal cell.
    pub const fn goal(&self) -> Cell {
        self.goal
    }

    /// Change the goal cell without clearing relay memory.
    pub fn set_goal(&mut self, goal: Cell) {
        self.goal = goal;
        if self.status == Status::Solved {
            self.status = Status::Running;
        }
    }

    /// Whether the current cell is open in `dir`.
    pub const fn is_open(&self, dir: Direction) -> bool {
        !self.maze.has_wall(self.pos, dir)
    }

    /// Current mode.
    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// Current run status.
    pub const fn status(&self) -> Status {
        self.status
    }

    /// Configured turn direction.
    pub const fn turn_direction(&self) -> TurnDirection {
        self.turn
    }

    /// Change the turn direction. Affects the strategy and bump handling.
    pub fn set_turn_direction(&mut self, turn: TurnDirection) {
        self.turn = turn;
    }

    /// Relay memory for one cell.
    pub const fn memory_at(&self, cell: Cell) -> Direction {
        self.memory[cell.index()]
    }

    /// Overwrite one cell's relay memory.
    pub fn set_memory(&mut self, cell: Cell, direction: Direction) {
        self.memory[cell.index()] = direction;
    }

    /// The full relay memory.
    pub const fn memory(&self) -> &[Direction; N_CELLS] {
        &self.memory
    }

    /// Number of successful cell entries in the current run.
    pub const fn run_moves(&self) -> u32 {
        self.run_moves
    }

    /// Number of goal-mode cell entries since the last mode start.
    pub const fn goal_moves(&self) -> u16 {
        self.goal_moves
    }

    /// Attempt one movement in `direction`.
    ///
    /// This is the action-driven surface for RL and policy evaluation. It does
    /// not apply Shannon's explore heuristic; it only executes the chosen
    /// direction and updates the relay memory the way the hardware does:
    ///
    /// * a successful exit stores the chosen direction in the current cell;
    /// * a wall contact rotates the stored direction one step;
    /// * entering a cell sets the entry direction used by the historical
    ///   strategy.
    pub fn apply(&mut self, action: Action) -> StepResult {
        let from = self.pos;
        let direction = action.direction();

        if self.status == Status::Solved {
            return StepResult {
                valid: false,
                moved: false,
                bumped: false,
                reached_goal: false,
                timed_out: false,
                from,
                to: from,
                direction,
                mode: self.mode,
                status: self.status,
            };
        }

        self.heading = direction;
        self.memory[from.index()] = direction;

        if self.maze.has_wall(from, direction) {
            self.memory[from.index()] = self.memory[from.index()].turn(self.turn);
            self.just_entered = false;
            return StepResult {
                valid: true,
                moved: false,
                bumped: true,
                reached_goal: false,
                timed_out: false,
                from,
                to: from,
                direction,
                mode: self.mode,
                status: self.status,
            };
        }

        let to = from
            .neighbor(direction)
            .expect("a passable wall implies an on-board neighbor");

        self.pos = to;
        self.heading = direction;
        self.entry = Some(direction.opposite());
        self.entry_lock = true;
        self.just_entered = true;
        self.run_moves += 1;
        if self.mode == Mode::Goal {
            self.goal_moves += 1;
        }

        let reached_goal = to == self.goal;
        if reached_goal {
            self.status = Status::Solved;
        }

        StepResult {
            valid: true,
            moved: true,
            bumped: false,
            reached_goal,
            timed_out: false,
            from,
            to,
            direction,
            mode: self.mode,
            status: self.status,
        }
    }

    /// Advance the historical explore/goal strategy by one decision.
    ///
    /// Returns `None` once the goal has been reached. A goal-mode timeout
    /// returns `Some` with `timed_out = true` and no movement; call again to
    /// continue in exploration mode.
    pub fn autopilot_step(&mut self) -> Option<StepResult> {
        if self.status == Status::Solved {
            return None;
        }

        if self.mode == Mode::Goal && self.goal_moves > GOAL_TIMEOUT {
            self.mode = Mode::Explore;
            self.goal_moves = 0;
            self.just_entered = false;
            return Some(StepResult {
                valid: true,
                moved: false,
                bumped: false,
                reached_goal: false,
                timed_out: true,
                from: self.pos,
                to: self.pos,
                direction: self.heading,
                mode: self.mode,
                status: self.status,
            });
        }

        let stored = self.memory[self.pos.index()];
        let mut outdir = if self.mode == Mode::Explore && self.just_entered {
            stored.turn(self.turn)
        } else {
            stored
        };

        if self.entry_lock {
            if let Some(entry) = self.entry {
                if outdir == entry {
                    outdir = outdir.turn(self.turn);
                    self.entry_lock = false;
                }
            }
        }

        self.just_entered = false;
        Some(self.apply(Action::Move(outdir)))
    }

    /// Run the historical strategy until the goal or `max_steps` calls.
    ///
    /// Returns the number of strategy calls used, including timeout events.
    pub fn run_autopilot(&mut self, max_steps: u32) -> Option<u32> {
        self.run_autopilot_summary(max_steps).map(|run| run.steps)
    }

    /// Run the historical strategy and return a breakdown of the run.
    pub fn run_autopilot_summary(&mut self, max_steps: u32) -> Option<RunSummary> {
        let mut summary = RunSummary::default();
        if self.status == Status::Solved {
            return Some(summary);
        }

        for _ in 0..max_steps {
            let Some(result) = self.autopilot_step() else {
                return Some(summary);
            };
            summary.record(result);
        }
        None
    }

    /// Run an action-selecting policy until the goal or `max_steps` actions.
    pub fn run_policy<P: Policy>(&mut self, max_steps: u32, policy: &mut P) -> Option<RunSummary> {
        let mut summary = RunSummary::default();
        if self.status == Status::Solved {
            return Some(summary);
        }

        for _ in 0..max_steps {
            let action = policy.next_action(self);
            summary.record(self.apply(action));
            if self.status == Status::Solved {
                return Some(summary);
            }
        }
        None
    }

    /// Run a deterministic random policy over open exits.
    pub fn run_random(&mut self, seed: u64, max_steps: u32) -> Option<RunSummary> {
        let mut policy = RandomPolicy::new(seed);
        self.run_policy(max_steps, &mut policy)
    }

    /// Write the canonical observation tensor.
    ///
    /// Layout (offsets are float indices):
    ///
    /// | Range | Meaning |
    /// |---|---|
    /// | `0..100` | relay memory one-hot, `cell * 4 + direction` |
    /// | `100..104` | walls of the current cell, N/E/S/W |
    /// | `104..129` | goal one-hot |
    /// | `129..154` | mouse position one-hot |
    /// | `154..158` | heading one-hot |
    /// | `158..160` | mode: explore, goal |
    /// | `160..164` | entry direction one-hot (all zero if none) |
    /// | `164` | entry lock active |
    /// | `165` | goal-mode entries / 24 |
    /// | `166` | solved |
    /// | `167` | just entered a cell |
    pub fn write_observation(&self, out: &mut [f32]) {
        assert!(out.len() >= N_OBS, "observation buffer is too small");
        out[..N_OBS].fill(0.0);

        for cell in 0..N_CELLS {
            out[OBS_MEMORY + cell * 4 + self.memory[cell].index()] = 1.0;
        }

        for (offset, dir) in Direction::ALL.iter().enumerate() {
            if self.maze.has_wall(self.pos, *dir) {
                out[OBS_WALLS + offset] = 1.0;
            }
        }

        out[OBS_GOAL + self.goal.index()] = 1.0;
        out[OBS_POS + self.pos.index()] = 1.0;
        out[OBS_HEADING + self.heading.index()] = 1.0;
        out[OBS_MODE + if self.mode == Mode::Goal { 1 } else { 0 }] = 1.0;

        if let Some(entry) = self.entry {
            out[OBS_ENTRY + entry.index()] = 1.0;
        }

        out[OBS_ENTRY_LOCK] = if self.entry_lock { 1.0 } else { 0.0 };
        out[OBS_GOAL_MOVES] = self.goal_moves as f32 / GOAL_TIMEOUT as f32;
        out[OBS_STATUS] = if self.status == Status::Solved {
            1.0
        } else {
            0.0
        };
        out[OBS_JUST_ENTERED] = if self.just_entered { 1.0 } else { 0.0 };
    }

    /// Write the action mask. Every direction is a valid *attempt* while the run
    /// is active, because hitting a wall is a normal machine event rather than
    /// an illegal move. Once solved, the mask is all zeros.
    pub fn write_action_mask(&self, out: &mut [f32]) {
        assert!(out.len() >= N_ACTIONS, "action mask buffer is too small");
        let value = if self.status == Status::Running {
            1.0
        } else {
            0.0
        };
        out[..N_ACTIONS].fill(value);
    }

    /// Write a convenience mask of directions that are currently open. Unlike
    /// [`Theseus::write_action_mask`], this excludes wall directions.
    pub fn write_open_mask(&self, out: &mut [f32]) {
        assert!(out.len() >= N_ACTIONS, "open mask buffer is too small");
        for (offset, dir) in Direction::ALL.iter().enumerate() {
            out[offset] = if self.status == Status::Running && !self.maze.has_wall(self.pos, *dir) {
                1.0
            } else {
                0.0
            };
        }
    }

    /// Pack the policy-relevant state into a `u128` for replay, hashing, or
    /// deduplication. Excludes `run_moves`, `goal_moves`, and `status`.
    pub fn state_key(&self) -> u128 {
        let mut key = 0u128;
        let mut shift = 0u32;

        push_key(&mut key, &mut shift, self.maze.horizontal as u128, 30);
        push_key(&mut key, &mut shift, self.maze.vertical as u128, 30);
        for dir in self.memory {
            push_key(&mut key, &mut shift, dir as u128, 2);
        }
        push_key(&mut key, &mut shift, self.pos.0 as u128, 5);
        push_key(&mut key, &mut shift, self.heading as u128, 2);
        push_key(&mut key, &mut shift, self.goal.0 as u128, 5);
        push_key(
            &mut key,
            &mut shift,
            if self.mode == Mode::Goal { 1 } else { 0 },
            1,
        );
        push_key(
            &mut key,
            &mut shift,
            match self.entry {
                Some(dir) => dir as u128,
                None => 7,
            },
            3,
        );
        push_key(&mut key, &mut shift, self.entry_lock as u128, 1);
        push_key(&mut key, &mut shift, self.just_entered as u128, 1);

        key
    }
}

fn push_key(key: &mut u128, shift: &mut u32, value: u128, bits: u32) {
    let mask = (1u128 << bits) - 1;
    *key |= (value & mask) << *shift;
    *shift += bits;
}

/// Counters for one policy run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunSummary {
    /// Decisions made (including bumps and timeout events).
    pub steps: u32,
    /// Successful cell entries.
    pub moves: u32,
    /// Wall contacts.
    pub bumps: u32,
    /// Goal-mode timeout events.
    pub timeouts: u32,
}

impl RunSummary {
    fn record(&mut self, result: StepResult) {
        self.steps += 1;
        if result.moved {
            self.moves += 1;
        }
        if result.bumped {
            self.bumps += 1;
        }
        if result.timed_out {
            self.timeouts += 1;
        }
    }
}

/// An action-selecting policy over the machine state.
///
/// Implement this to evaluate a learned policy. The historical autopilot is
/// exposed separately as [`Theseus::autopilot_step`] because it also owns the
/// explore/goal mode state.
pub trait Policy {
    fn next_action(&mut self, machine: &Theseus) -> Action;
}

/// Deterministic SplitMix64, shared with the rest of the corpus.
#[derive(Clone, Debug)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// A deterministic baseline that chooses uniformly among open exits.
#[derive(Clone, Debug)]
pub struct RandomPolicy {
    rng: SplitMix64,
}

impl RandomPolicy {
    pub const fn new(seed: u64) -> RandomPolicy {
        RandomPolicy {
            rng: SplitMix64::new(seed),
        }
    }

    pub fn next_action(&mut self, machine: &Theseus) -> Action {
        let mut open = [Direction::North; N_ACTIONS];
        let mut count = 0usize;
        for dir in Direction::ALL {
            if machine.is_open(dir) {
                open[count] = dir;
                count += 1;
            }
        }

        if count == 0 {
            return Action::Move(Direction::ALL[(self.rng.next_u64() % 4) as usize]);
        }

        let pick = (self.rng.next_u64() % count as u64) as usize;
        Action::Move(open[pick])
    }
}

impl Policy for RandomPolicy {
    fn next_action(&mut self, machine: &Theseus) -> Action {
        RandomPolicy::next_action(self, machine)
    }
}
