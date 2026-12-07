//! Declared game shape, contract fingerprint, phases, and rejections.
//!
//! A contract is data, not code: the manifest text is the exact input to the
//! fingerprint, so two sides agree on shape (game, variant, version, seats,
//! turn mode, visibility) without sharing a build.

use core::fmt;

use umpire_core::Fnv1a64;

use crate::action::{ActionSpec, ControlKind};

/// Server ABI: the join/submit/view/snapshot envelope.
pub const SERVER_ABI: u32 = 1;

/// Contract ABI: the meaning of manifest lines.
pub const CONTRACT_ABI: u32 = 1;

/// How seats take turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnMode {
    /// Exactly one seat may submit until the turn advances.
    Alternating,
    /// Every seat may hold one pending intent per phase.
    Simultaneous,
}

impl TurnMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            TurnMode::Alternating => "alternating",
            TurnMode::Simultaneous => "simultaneous",
        }
    }
}

/// What a seat may see before resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// The current board/state is public.
    Open,
    /// Pending intents are private to their seat until resolved.
    Hidden,
}

impl Visibility {
    pub const fn as_str(self) -> &'static str {
        match self {
            Visibility::Open => "open",
            Visibility::Hidden => "hidden",
        }
    }
}

/// One game's declared shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contract {
    pub game: &'static str,
    pub variant: &'static str,
    pub version: u32,
    pub manifest: &'static str,
    pub seats: u8,
    pub turn_mode: TurnMode,
    pub visibility: Visibility,
    /// Declared action vocabulary. Order is part of the fingerprint.
    pub actions: &'static [ActionSpec],
}

impl Contract {
    /// FNV-1a 64 over the exact manifest bytes followed by every action
    /// declaration (id, name, label, key, control).
    pub fn fingerprint(&self) -> u64 {
        let mut hash = Fnv1a64::new();
        hash.write(self.manifest.as_bytes());
        for action in self.actions {
            hash.write(b"action|");
            write_u32(&mut hash, action.id.as_u32());
            hash.write(b"|");
            hash.write(action.name.as_bytes());
            hash.write(b"|");
            hash.write(action.label.as_bytes());
            hash.write(b"|");
            hash.write(action.key.as_bytes());
            hash.write(b"|");
            hash.write(action.control.as_str().as_bytes());
            hash.write(b"\n");
        }
        hash.finish()
    }

    /// The claimed fingerprint is this contract's shape.
    pub fn matches(&self, fingerprint: u64) -> bool {
        self.fingerprint() == fingerprint
    }

    /// Write the machine-readable contract manifest: shape lines plus one
    /// `action|…` line per declared action.
    pub fn write_manifest(&self, out: &mut impl fmt::Write) -> fmt::Result {
        writeln!(out, "schema|contract|1")?;
        writeln!(out, "abi|{}", CONTRACT_ABI)?;
        writeln!(out, "game|{}", self.game)?;
        writeln!(out, "variant|{}", self.variant)?;
        writeln!(out, "version|{}", self.version)?;
        writeln!(out, "seats|{}", self.seats)?;
        writeln!(out, "turn_mode|{}", self.turn_mode.as_str())?;
        writeln!(out, "visibility|{}", self.visibility.as_str())?;
        for action in self.actions {
            writeln!(
                out,
                "action|{}|{}|{}|{}|{}",
                action.id.as_u32(),
                action.name,
                action.label,
                action.key,
                action.control.as_str()
            )?;
        }
        writeln!(out, "fingerprint|0x{:016x}", self.fingerprint())
    }

    /// Write the short player-facing help text.
    pub fn write_help(&self, out: &mut impl fmt::Write) -> fmt::Result {
        writeln!(out, "# {} — {}", self.game, self.variant)?;
        writeln!(out)?;
        writeln!(out, "ABI: {}", CONTRACT_ABI)?;
        writeln!(out, "Contract fingerprint: 0x{:016x}", self.fingerprint())?;
        writeln!(out)?;
        writeln!(out, "Actions:")?;
        for action in self.actions {
            write!(out, "  {}", action.label)?;
            if !action.key.is_empty() {
                write!(out, " [{}]", action.key)?;
            }
            writeln!(out, " — `{}`", action.name)?;
            if action.control == ControlKind::Hidden {
                writeln!(out, "      (hidden)")?;
            }
        }
        Ok(())
    }

    /// Write the self-describing game manual: rules note, action table, shape,
    /// and replay/hash note.
    pub fn write_manual(&self, out: &mut impl fmt::Write) -> fmt::Result {
        writeln!(out, "# {} — game manual", self.game)?;
        writeln!(out)?;
        writeln!(out, "Variant: {}", self.variant)?;
        writeln!(out, "ABI: {}", CONTRACT_ABI)?;
        writeln!(out, "Contract fingerprint: 0x{:016x}", self.fingerprint())?;
        writeln!(out)?;
        writeln!(out, "## Rules")?;
        writeln!(out)?;
        writeln!(
            out,
            "The guest is the rules authority. Submit only the declared player intents;"
        )?;
        writeln!(out, "the referee rejects unknown or out-of-turn intents.")?;
        writeln!(out)?;
        writeln!(out, "## Actions")?;
        writeln!(out)?;
        writeln!(out, "| id | name | label | key | control |")?;
        writeln!(out, "|---:|---|---|---|---|")?;
        for action in self.actions {
            writeln!(
                out,
                "| {} | `{}` | {} | {} | {} |",
                action.id.as_u32(),
                action.name,
                action.label,
                if action.key.is_empty() {
                    "—"
                } else {
                    action.key
                },
                action.control.as_str()
            )?;
        }
        writeln!(out)?;
        writeln!(out, "## Shape")?;
        writeln!(out)?;
        writeln!(out, "- Seats: {}", self.seats)?;
        writeln!(out, "- Turn mode: {}", self.turn_mode.as_str())?;
        writeln!(out, "- Visibility: {}", self.visibility.as_str())?;
        writeln!(out)?;
        writeln!(out, "## Replay")?;
        writeln!(out)?;
        writeln!(
            out,
            "Replay the same intents with the same seed to reproduce the transcript hash."
        )?;
        writeln!(
            out,
            "The match hash covers the seed and the accepted intents."
        )?;
        Ok(())
    }
}

/// Fold a decimal `u32` into the hash without allocating.
fn write_u32(hash: &mut Fnv1a64, mut value: u32) {
    let mut buf = [0u8; 10];
    let mut index = buf.len();
    loop {
        index -= 1;
        buf[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    hash.write(&buf[index..]);
}

/// Coarse game phase exposed by a [`crate::game::Game`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamePhase {
    /// No match has started (or the game is between matches).
    Waiting,
    /// The game accepts intents.
    Active,
    /// The game is decided.
    Over,
}

impl GamePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            GamePhase::Waiting => "waiting",
            GamePhase::Active => "active",
            GamePhase::Over => "over",
        }
    }
}

/// Transport-neutral rejection reason. `as_str` is the wire token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    ContractMismatch,
    SeatsFull,
    NotActive,
    WrongSeat,
    NotYourTurn,
    Invalid,
    Over,
    BadLine,
    Overflow,
    NotReady,
}

impl Reject {
    pub const fn as_str(self) -> &'static str {
        match self {
            Reject::ContractMismatch => "contract_mismatch",
            Reject::SeatsFull => "seats_full",
            Reject::NotActive => "not_active",
            Reject::WrongSeat => "wrong_seat",
            Reject::NotYourTurn => "not_your_turn",
            Reject::Invalid => "invalid",
            Reject::Over => "over",
            Reject::BadLine => "bad_line",
            Reject::Overflow => "overflow",
            Reject::NotReady => "not_ready",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MANIFEST: &str = "abi test 1\ngame test\nseats 2\n";

    const TEST_CONTRACT: Contract = Contract {
        game: "test",
        variant: "pvp",
        version: 1,
        manifest: TEST_MANIFEST,
        seats: 2,
        turn_mode: TurnMode::Alternating,
        visibility: Visibility::Open,
        actions: &[],
    };

    const TEST_ACTIONS: &[ActionSpec] = &[ActionSpec {
        id: crate::action::ActionId::Menu,
        name: "menu",
        label: "Menu",
        key: "q",
        control: ControlKind::Button,
    }];

    const TEST_CONTRACT_WITH_ACTIONS: Contract = Contract {
        game: "test",
        variant: "pvp",
        version: 1,
        manifest: TEST_MANIFEST,
        seats: 2,
        turn_mode: TurnMode::Alternating,
        visibility: Visibility::Open,
        actions: TEST_ACTIONS,
    };

    /// A local copy with one changed action label, for fingerprint deltas.
    const TEST_CONTRACT_RELABELED: Contract = Contract {
        game: "test",
        variant: "pvp",
        version: 1,
        manifest: TEST_MANIFEST,
        seats: 2,
        turn_mode: TurnMode::Alternating,
        visibility: Visibility::Open,
        actions: &[ActionSpec {
            id: crate::action::ActionId::Menu,
            name: "menu",
            label: "Back",
            key: "q",
            control: ControlKind::Button,
        }],
    };

    /// A local copy with one changed action name, for fingerprint deltas.
    const TEST_CONTRACT_RENAMED: Contract = Contract {
        game: "test",
        variant: "pvp",
        version: 1,
        manifest: TEST_MANIFEST,
        seats: 2,
        turn_mode: TurnMode::Alternating,
        visibility: Visibility::Open,
        actions: &[ActionSpec {
            id: crate::action::ActionId::Menu,
            name: "back",
            label: "Menu",
            key: "q",
            control: ControlKind::Button,
        }],
    };

    #[test]
    fn fingerprint_is_fnv_of_exact_manifest_when_actions_are_empty() {
        assert_eq!(
            TEST_CONTRACT.fingerprint(),
            umpire_core::hash::fnv1a64(TEST_MANIFEST.as_bytes())
        );
        assert!(TEST_CONTRACT.matches(TEST_CONTRACT.fingerprint()));
        assert!(!TEST_CONTRACT.matches(TEST_CONTRACT.fingerprint() ^ 1));
    }

    #[test]
    fn fingerprint_includes_the_action_table() {
        assert_eq!(
            TEST_CONTRACT_WITH_ACTIONS.fingerprint(),
            TEST_CONTRACT_WITH_ACTIONS.fingerprint()
        );
        assert_ne!(
            TEST_CONTRACT_WITH_ACTIONS.fingerprint(),
            TEST_CONTRACT.fingerprint()
        );
    }

    #[test]
    fn fingerprint_changes_when_an_action_label_or_name_changes() {
        let base = TEST_CONTRACT_WITH_ACTIONS.fingerprint();
        assert_ne!(TEST_CONTRACT_RELABELED.fingerprint(), base);
        assert_ne!(TEST_CONTRACT_RENAMED.fingerprint(), base);
        assert_ne!(
            TEST_CONTRACT_RELABELED.fingerprint(),
            TEST_CONTRACT_RENAMED.fingerprint()
        );
    }

    #[test]
    fn generated_help_and_manual_include_actions_and_fingerprint() {
        let mut help = String::new();
        TEST_CONTRACT_WITH_ACTIONS.write_help(&mut help).unwrap();
        assert!(help.contains("Menu"));
        assert!(help.contains("`menu`"));
        assert!(help.contains("[q]"));
        assert!(help.contains(&format!(
            "0x{:016x}",
            TEST_CONTRACT_WITH_ACTIONS.fingerprint()
        )));

        let mut manual = String::new();
        TEST_CONTRACT_WITH_ACTIONS
            .write_manual(&mut manual)
            .unwrap();
        assert!(manual.contains("| 5 | `menu` | Menu | q | button |"));
        assert!(manual.contains("Seats: 2"));
        assert!(manual.contains("Turn mode: alternating"));
        assert!(manual.contains("Visibility: open"));
        assert!(manual.contains(&format!(
            "0x{:016x}",
            TEST_CONTRACT_WITH_ACTIONS.fingerprint()
        )));

        let mut manifest = String::new();
        TEST_CONTRACT_WITH_ACTIONS
            .write_manifest(&mut manifest)
            .unwrap();
        assert!(manifest.starts_with("schema|contract|1\nabi|1\ngame|test\n"));
        assert!(manifest.contains("action|5|menu|Menu|q|button\n"));
        assert!(manifest.contains("turn_mode|alternating\n"));
        assert!(manifest.contains("fingerprint|0x"));
    }

    #[test]
    fn reject_tokens_are_stable() {
        assert_eq!(Reject::ContractMismatch.as_str(), "contract_mismatch");
        assert_eq!(Reject::SeatsFull.as_str(), "seats_full");
        assert_eq!(Reject::NotActive.as_str(), "not_active");
        assert_eq!(Reject::WrongSeat.as_str(), "wrong_seat");
        assert_eq!(Reject::NotYourTurn.as_str(), "not_your_turn");
        assert_eq!(Reject::Invalid.as_str(), "invalid");
        assert_eq!(Reject::Over.as_str(), "over");
        assert_eq!(Reject::BadLine.as_str(), "bad_line");
        assert_eq!(Reject::Overflow.as_str(), "overflow");
        assert_eq!(Reject::NotReady.as_str(), "not_ready");
    }

    #[test]
    fn abi_versions_are_one() {
        assert_eq!(SERVER_ABI, 1);
        assert_eq!(CONTRACT_ABI, 1);
    }
}
