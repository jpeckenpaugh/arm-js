//! Lokarta: Crow's Curse — single-player GAP/1 adapter.
//!
//! A thin, transport-neutral adapter over the vendored deterministic
//! [`crate::textcore_sm`] state machine (formerly the standalone `textcore`
//! crate). The adapter owns no rules: it maps seat input to the core's
//! [`Input`] vocabulary, projects the resulting [`Output`] into an action set
//! and a fixed-capacity text view, and keeps a replayable hash.
//!
//! Input routing:
//!
//! - a token that matches one of the current `Output.actions` ids becomes
//!   [`Input::Action`] (case-insensitive);
//! - while the core is in `name_input`, any other line becomes [`Input::Text`]
//!   so a custom name can be typed;
//! - otherwise the token becomes [`Input::Key`] lowered to textcore's key
//!   vocabulary (`1..9`, `up`/`down`/`left`/`right`/`enter`, `a`/`s`/`esc`, …).
//!
//! Unknown tokens are not an error at the core boundary: textcore's key/router
//! ignores unmatched keys (it stays in the same phase and renders the same
//! screen, with a fresh hash fold). The adapter never panics on user input.
//!
//! Hash: FNV-1a 64 over `SEED <hex>\n`, then one `INPUT <token>\n` line per
//! accepted input, then `VICTORY\n` if the run ends in victory. Replaying the
//! same inputs at the same seed reproduces the hash.
//!
//! Snapshot/restore: **not implemented** (trait defaults). The vendored core
//! owns a `String`/`Vec` state with no stable public snapshot format; replaying
//! the accepted transcript is the supported route today. The referee's own log
//! snapshot is unaffected.

use alloc::string::{String, ToString};

use core::fmt::{self, Write as _};

use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;
use crate::textcore_sm::{Action, Game as CoreGame, Input, Output};

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi lokarta-textcore 1
game lokarta
variant crow-curse
seats 1
turn_mode alternating
visibility open
screens title choose_adventurer name_select name_input fortune_select confirm dialog town forest shop battle victory game_over
intent action(id)|key(token)|text(name)
events input view
seed u64
hash fnv1a64(seed+accepted_tokens+terminal)
snapshot none
";

/// Declared action vocabulary for Lokarta.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "choose",
        label: "Choose",
        key: "",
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
];

/// The Lokarta solo contract.
pub const CONTRACT: Contract = Contract {
    game: "lokarta",
    variant: "crow-curse",
    version: 1,
    manifest: MANIFEST,
    seats: 1,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// Fixed-state Lokarta adapter.
#[derive(Clone, Debug)]
pub struct TextcoreGame {
    game: CoreGame,
    last: Output,
    seed: u64,
    hash: u64,
    phase: GamePhase,
}

impl TextcoreGame {
    /// A fresh game at seed 0 (the appliance calls [`Game::reset`] with its
    /// fixed seed immediately after construction).
    pub fn new() -> Self {
        Self::from_seed(0)
    }

    fn from_seed(seed: u64) -> Self {
        let game = CoreGame::new(seed as u32);
        let last = game.start_output();
        Self {
            game,
            last,
            seed,
            hash: Self::seed_hash(seed),
            phase: GamePhase::Active,
        }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The underlying textcore state machine, for diagnostics and tests.
    pub const fn core(&self) -> &CoreGame {
        &self.game
    }

    /// Compose the player-facing screen: sidecar art, a 60-column header, a
    /// status HUD once play has started, the body, the last six log lines, and
    /// the numbered action menu. The hash is not shown here; the guest's Help
    /// screen is the debug escape hatch. No allocation is performed.
    fn write_view(&self, out: &mut impl fmt::Write) -> fmt::Result {
        const RULE: &str = "============================================================";

        if let Some(result) =
            crate::textcore_art::render_for_screen(&self.last.screen, &self.last.text, out)
        {
            result?;
            writeln!(out)?;
        }

        writeln!(out, "{RULE}")?;
        writeln!(
            out,
            "  {}",
            screen_title(&self.last.screen, &self.last.title)
        )?;
        if let Some(context) = screen_context(&self.last.screen) {
            writeln!(out, "  {context}")?;
        }
        writeln!(out, "{RULE}")?;

        if show_hud(&self.last.screen) {
            let state = &self.last.state;
            writeln!(
                out,
                "  {}  ·  HP {}/{}  ·  MP {}/{}  ·  Gold {}",
                state.player_name, state.hp, state.max_hp, state.mp, state.max_mp, state.gold
            )?;
        }

        writeln!(out)?;
        // The title screen's core text is a legacy development banner
        // ("textcore v2 slice", "Title -> New Game -> Town/Forest -> Battle").
        // The sidecar logo and friendly header replace it.
        if self.last.screen != "title" {
            write_body(out, &self.last.text)?;
        }

        if !self.last.log.is_empty() {
            writeln!(out)?;
            writeln!(out, "-- Log --")?;
            let start = self.last.log.len().saturating_sub(6);
            for line in &self.last.log[start..] {
                writeln!(out, "- {line}")?;
            }
        }

        if !self.last.actions.is_empty() {
            writeln!(out)?;
            writeln!(out, "Actions:")?;
            for (index, action) in self.last.actions.iter().enumerate() {
                writeln!(out, "  {}) {}", index + 1, action_label(action))?;
            }
        }

        Ok(())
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
}

impl Default for TextcoreGame {
    fn default() -> Self {
        Self::new()
    }
}

fn has_token(set: &ActionSet, token: &str) -> bool {
    set.iter()
        .any(|action| action.token().eq_ignore_ascii_case(token))
}

fn push_unique(set: &mut ActionSet, id: ActionId, token: &str, label: &str) {
    if !has_token(set, token) {
        let _ = set.push(id, token, label);
    }
}

/// Player-facing header title. Creation screens get a friendly name; gameplay
/// screens keep the core's own title (speaker name for dialog).
fn screen_title<'a>(screen: &str, fallback: &'a str) -> &'a str {
    match screen {
        "title" => "Lokarta: Crow's Curse",
        "choose_adventurer" => "Choose Your Adventurer",
        "name_select" => "Choose a Name",
        "name_input" => "Custom Name",
        "fortune_select" => "Choose a Fortune",
        "confirm" => "Begin Adventure",
        _ => fallback,
    }
}

/// Optional second header line. Title and character-creation screens get a
/// quiet subtitle so the header is never just a bare rule.
fn screen_context(screen: &str) -> Option<&'static str> {
    match screen {
        "title" => Some("A deterministic crow-curse adventure"),
        "choose_adventurer" | "name_select" | "name_input" | "fortune_select" | "confirm" => {
            Some("Character creation")
        }
        _ => None,
    }
}

/// Show the player HUD only once a character exists and play has started.
fn show_hud(screen: &str) -> bool {
    matches!(
        screen,
        "town" | "forest" | "shop" | "battle" | "dialog" | "victory" | "game_over"
    )
}

/// Presentation-only override for the few action descriptions that carry
/// implementation detail ("text/JSON cmd=start").
fn action_label(action: &Action) -> &str {
    match action.id.as_str() {
        "start_seed" => "Restart with a seed",
        "name_custom" => "Enter a custom name",
        _ => action.desc.as_str(),
    }
}

/// Write the body with line endings normalised and trailing blanks trimmed.
fn write_body(out: &mut impl fmt::Write, text: &str) -> fmt::Result {
    for line in text.lines() {
        writeln!(out, "{}", line.trim_end())?;
    }
    Ok(())
}

impl Game for TextcoreGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        *self = Self::from_seed(seed);
    }

    fn can_submit(&self, seat: u8) -> bool {
        seat == 0 && self.phase == GamePhase::Active
    }

    fn submit(&mut self, seat: u8, line: &[u8], _out: &mut EventSink<'_>) -> Result<(), Reject> {
        if seat != 0 {
            return Err(Reject::WrongSeat);
        }
        match self.phase {
            GamePhase::Waiting => return Err(Reject::NotReady),
            GamePhase::Over => return Err(Reject::Over),
            GamePhase::Active => {}
        }

        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let token = text.trim();
        if token.is_empty() {
            return Err(Reject::BadLine);
        }

        let mut matched: Option<usize> = None;
        for (index, action) in self.last.actions.iter().enumerate() {
            if action.id.eq_ignore_ascii_case(token) {
                matched = Some(index);
                break;
            }
        }

        let (input, accepted): (Input, String) = if let Some(index) = matched {
            let id = self.last.actions[index].id.clone();
            (Input::Action(id.clone()), id)
        } else if self.last.state.phase == "name_input" {
            (Input::Text(token.to_string()), token.to_string())
        } else {
            let key = token.to_ascii_lowercase();
            (Input::Key(key.clone()), key)
        };

        self.last = self.game.step(input);

        self.hash = Self::fold(self.hash, b"INPUT ");
        self.hash = Self::fold(self.hash, accepted.as_bytes());
        self.hash = Self::fold(self.hash, b"\n");

        match self.last.state.phase.as_str() {
            "victory" => {
                self.phase = GamePhase::Over;
                self.hash = Self::fold(self.hash, b"VICTORY\n");
            }
            "game_over" => {
                self.phase = GamePhase::Over;
            }
            _ => {}
        }

        Ok(())
    }

    fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        if seat != 0 {
            return;
        }
        let _ = self.write_view(out);
    }

    fn actions(&self, seat: u8, out: &mut ActionSet) {
        out.clear();
        if seat != 0 {
            return;
        }
        match self.phase {
            GamePhase::Over => {
                push_unique(out, ActionId::NewMatch, "new", "New match");
                push_unique(out, ActionId::Menu, "q", "Menu");
            }
            GamePhase::Active => {
                for action in &self.last.actions {
                    push_unique(out, ActionId::PlayMove, &action.id, &action.desc);
                }
                push_unique(out, ActionId::ShowHelp, "h", "Help");
                push_unique(out, ActionId::Menu, "q", "Menu");
            }
            GamePhase::Waiting => {
                push_unique(out, ActionId::ShowHelp, "h", "Help");
                push_unique(out, ActionId::Menu, "q", "Menu");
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
        if self.phase == GamePhase::Over && self.last.state.phase == "victory" {
            Some(0)
        } else {
            None
        }
    }

    /// Not supported: textcore state has no stable snapshot format.
    fn snapshot(&self, _out: &mut [u8]) -> Option<usize> {
        None
    }

    /// Not supported; see [`Game::snapshot`].
    fn restore(&mut self, _bytes: &[u8]) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active() -> TextcoreGame {
        let mut game = TextcoreGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut TextcoreGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 512];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &TextcoreGame) -> String {
        let mut buf = [0u8; 4096];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &TextcoreGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    fn tokens(game: &TextcoreGame) -> Vec<String> {
        actions(game, 0)
            .into_iter()
            .map(|(_, token, _)| token)
            .collect()
    }

    /// Drive the title → adventurer → name → fortune → confirm → dialog path.
    fn to_dialog(game: &mut TextcoreGame) {
        for line in ["confirm", "1", "1", "2", "1"] {
            assert_eq!(submit(game, 0, line).0, Ok(()), "{line}");
        }
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Dialog);
    }

    /// Drive all the way into the intro battle (four dialog beats).
    fn to_battle(game: &mut TextcoreGame) {
        to_dialog(game);
        for _ in 0..4 {
            assert_eq!(submit(game, 0, "1").0, Ok(()));
        }
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Battle);
    }

    /// Jump the core to a phase and re-render `last` for view tests.
    fn render_at(game: &mut TextcoreGame, phase: crate::textcore_sm::Phase) {
        game.game.phase = phase;
        game.last = game.game.start_output();
    }

    #[test]
    fn title_view_and_actions() {
        let game = active();
        let view = view(&game);
        // The friendly header plus the sidecar logo, not the old debug dump.
        assert!(view.contains("Lokarta: Crow's Curse"), "{view}");
        assert!(view.contains("/#/"), "{view}");
        assert!(view.contains("/_____/"), "{view}");
        assert!(!view.contains("PLAYER"), "{view}");
        assert!(!view.contains("HASH"), "{view}");
        assert!(!view.contains("LOC "), "{view}");
        assert!(!view.contains("textcore v2 slice"), "{view}");
        assert!(!view.contains("Title -> New Game"), "{view}");

        // Numbered player-facing menu; the raw action id is not shown.
        assert!(view.contains("Actions:"), "{view}");
        assert!(view.contains("1) Start / New Game"), "{view}");
        assert!(view.contains("2) Restart with a seed"), "{view}");
        assert!(!view.contains("start_seed"), "{view}");

        assert_eq!(
            actions(&game, 0),
            vec![
                (
                    ActionId::PlayMove,
                    "confirm".to_string(),
                    "Start / New Game".to_string()
                ),
                (
                    ActionId::PlayMove,
                    "start_seed".to_string(),
                    "Restart with seed (text/JSON cmd=start)".to_string()
                ),
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        // Only seat 0 exists.
        assert!(actions(&game, 1).is_empty());
    }

    #[test]
    fn onboarding_reaches_the_dialog() {
        let mut game = active();

        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));
        assert_eq!(
            game.core().phase,
            crate::textcore_sm::Phase::ChooseAdventurer
        );
        assert_eq!(
            tokens(&game),
            vec!["choose_guy", "choose_gal", "back", "h", "q"]
        );

        assert_eq!(submit(&mut game, 0, "choose_gal").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::NameSelect);
        assert_eq!(game.core().player.archetype, "Gal");
        assert!(tokens(&game).contains(&"name_1".to_string()));
        assert!(tokens(&game).contains(&"name_custom".to_string()));

        assert_eq!(submit(&mut game, 0, "name_3").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::FortuneSelect);
        assert_eq!(
            tokens(&game),
            vec!["fortune_1", "fortune_2", "fortune_3", "back", "h", "q"]
        );

        assert_eq!(submit(&mut game, 0, "fortune_1").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Confirm);
        assert_eq!(game.core().player.gold, 0);

        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Dialog);
        assert!(view(&game).contains("One day as you are walking home"));
    }

    #[test]
    fn custom_name_uses_text_input() {
        let mut game = active();
        for line in ["confirm", "1", "name_custom"] {
            assert_eq!(submit(&mut game, 0, line).0, Ok(()), "{line}");
        }
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::NameInput);
        assert_eq!(
            tokens(&game),
            vec!["text", "confirm", "backspace", "back", "h", "q"]
        );

        // Arbitrary lines become Input::Text while the core is in name_input.
        assert_eq!(submit(&mut game, 0, "Bard").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::NameInput);
        assert_eq!(game.core().name_input, "Bard");
        assert!(view(&game).contains("Current: Bard"), "{}", view(&game));

        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::FortuneSelect);
        assert_eq!(game.core().player.name, "Bard");
        assert!(
            view(&game).contains("Choose a fortune for Bard"),
            "{}",
            view(&game)
        );
    }

    #[test]
    fn action_tokens_and_labels_map_to_the_core() {
        let mut game = active();
        assert_eq!(submit(&mut game, 0, "CONFIRM").0, Ok(()));
        assert_eq!(
            game.core().phase,
            crate::textcore_sm::Phase::ChooseAdventurer
        );
        // The action label is the core's own description, not a duplicate.
        let list = actions(&game, 0);
        assert!(list.contains(&(
            ActionId::PlayMove,
            "choose_gal".to_string(),
            "Choose Gal".to_string()
        )));
        // Help/menu are unique even when the core offers many actions.
        assert_eq!(list.iter().filter(|(_, token, _)| token == "h").count(), 1);
        assert_eq!(list.iter().filter(|(_, token, _)| token == "q").count(), 1);
    }

    #[test]
    fn choose_adventurer_shows_players_side_by_side() {
        let mut game = active();
        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));
        let view = view(&game);
        let first = view.lines().next().expect("art label row");
        assert!(first.starts_with("[Guy]"), "{view}");
        assert!(first.contains("[Gal]"), "{view}");
        assert!(view.contains("Character creation"), "{view}");
        assert!(view.contains("1) Choose Guy"), "{view}");
        assert!(view.contains("2) Choose Gal"), "{view}");
        assert!(view.contains("3) Back to title"), "{view}");
        assert!(!view.contains("choose_guy"), "{view}");
        assert!(!view.contains("PLAYER"), "{view}");
    }

    #[test]
    fn town_forest_and_dialog_show_their_art() {
        let mut game = active();

        render_at(&mut game, crate::textcore_sm::Phase::Town);
        let town = view(&game);
        assert_eq!(town.matches("[House]").count(), 3, "{town}");
        assert!(
            town.contains("Arin  ·  HP 20/20  ·  MP 4/4  ·  Gold 20"),
            "{town}"
        );
        assert!(!town.contains("LOC "), "{town}");

        render_at(&mut game, crate::textcore_sm::Phase::Forest);
        let forest = view(&game);
        assert_eq!(forest.matches("[Tree]").count(), 5, "{forest}");

        render_at(&mut game, crate::textcore_sm::Phase::Dialog);
        let dialog = view(&game);
        assert!(dialog.contains("[Mushy]"), "{dialog}");
        assert!(
            dialog.contains("One day as you are walking home"),
            "{dialog}"
        );
        assert!(dialog.contains("  Story"), "{dialog}");
    }

    #[test]
    fn battle_picks_crow_repeats_and_hawk() {
        let mut game = active();
        to_battle(&mut game);
        let crow = view(&game);
        assert!(crow.contains("[Baby Crow]"), "{crow}");
        assert!(crow.contains("Stage 1: Baby Crow"), "{crow}");
        assert!(!crow.contains("[Hawk]"), "{crow}");

        {
            let battle = game.game.battle.as_mut().expect("battle");
            battle.stage = 3;
            battle.enemies = vec![crate::textcore_sm::Enemy::hawk()];
        }
        game.last = game.game.start_output();
        let hawk = view(&game);
        assert_eq!(hawk.matches("[Hawk]").count(), 1, "{hawk}");
        assert!(hawk.contains("Stage 3: Hawk Boss"), "{hawk}");
        assert!(!hawk.contains("[Baby Crow]"), "{hawk}");
    }

    #[test]
    fn log_shows_only_the_last_six_entries() {
        let mut game = active();
        render_at(&mut game, crate::textcore_sm::Phase::Town);
        game.last.log = (1..=9).map(|n| format!("event {n}")).collect();
        let view = view(&game);
        assert!(view.contains("-- Log --"), "{view}");
        assert!(view.contains("- event 9"), "{view}");
        assert!(view.contains("- event 4"), "{view}");
        assert!(!view.contains("- event 3"), "{view}");
        assert_eq!(view.matches("- event ").count(), 6, "{view}");
    }

    #[test]
    fn hash_is_deterministic_and_seed_sensitive() {
        let run = || {
            let mut game = active();
            for line in ["confirm", "1", "1", "2", "1", "1", "1"] {
                assert_eq!(submit(&mut game, 0, line).0, Ok(()), "{line}");
            }
            game
        };
        let a = run();
        let b = run();
        assert_eq!(a.hash(), b.hash());
        assert_eq!(view(&a), view(&b));

        let mut other = active();
        other.reset(43);
        assert_ne!(other.hash(), a.hash());
    }

    #[test]
    fn over_on_victory_maps_phase_and_winner() {
        let mut game = active();
        to_battle(&mut game);

        // Construct the final stage-3 victory without replaying a whole fight.
        let battle = game.game.battle.as_mut().expect("battle");
        battle.stage = 3;
        battle.finished = true;
        battle.victory = true;
        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));

        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Victory);
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert!(!game.can_submit(0));
        assert!(view(&game).contains("VICTORY"), "{}", view(&game));
        assert_eq!(
            actions(&game, 0),
            vec![
                (
                    ActionId::NewMatch,
                    "new".to_string(),
                    "New match".to_string()
                ),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        assert_eq!(submit(&mut game, 0, "confirm").0, Err(Reject::Over));
    }

    #[test]
    fn over_on_defeat_has_no_winner() {
        let mut game = active();
        to_battle(&mut game);

        let battle = game.game.battle.as_mut().expect("battle");
        battle.finished = true;
        battle.victory = false;
        assert_eq!(submit(&mut game, 0, "confirm").0, Ok(()));

        assert_eq!(game.core().phase, crate::textcore_sm::Phase::GameOver);
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), None);
        assert_eq!(submit(&mut game, 0, "confirm").0, Err(Reject::Over));
    }

    #[test]
    fn wrong_seat_and_bad_lines_are_rejected() {
        let mut game = active();
        let before = game.clone();
        assert_eq!(submit(&mut game, 1, "confirm").0, Err(Reject::WrongSeat));
        assert_eq!(game.hash(), before.hash());
        assert_eq!(submit(&mut game, 0, "").0, Err(Reject::BadLine));
        assert_eq!(submit(&mut game, 0, "   ").0, Err(Reject::BadLine));

        // Unknown key tokens are routed to the core and leave the phase alone.
        assert_eq!(submit(&mut game, 0, "zzz").0, Ok(()));
        assert_eq!(game.core().phase, crate::textcore_sm::Phase::Title);
        assert_ne!(game.hash(), before.hash());
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn contract_shape_and_fingerprint() {
        let contract = TextcoreGame::new().contract();
        assert_eq!(contract.game, "lokarta");
        assert_eq!(contract.variant, "crow-curse");
        assert_eq!(contract.version, 1);
        assert_eq!(contract.seats, 1);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
        assert_ne!(contract.fingerprint(), 0);

        let mut manifest = String::new();
        contract.write_manifest(&mut manifest).unwrap();
        assert!(manifest.contains("game|lokarta"));
        assert!(manifest.contains("variant|crow-curse"));
        assert!(manifest.contains("seats|1"));
        assert!(manifest.contains("action|1|choose|Choose||button"));
        assert!(manifest.contains(&format!("0x{:016x}", contract.fingerprint())));

        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
        }
    }

    #[test]
    fn snapshot_is_declared_unsupported() {
        // The ARM guest has no allocator of its own in native tests; textcore's
        // allocation behavior is exercised by the std test harness here and by
        // the bump allocator in `rust/game-guest` on the appliance.
        let mut game = active();
        let mut buf = [0u8; 256];
        assert!(game.snapshot(&mut buf).is_none());
        assert!(!game.restore(b"LOKARTA 1\n"));
    }
}
