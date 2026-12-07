//! Declared game shape, contract fingerprint, phases, and rejections.
//!
//! A contract is data, not code: the manifest text is the exact input to the
//! fingerprint, so two sides agree on shape (game, variant, version, seats,
//! turn mode, visibility) without sharing a build.

use umpire_core::Fnv1a64;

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
}

impl Contract {
    /// FNV-1a 64 over the exact manifest bytes.
    pub fn fingerprint(&self) -> u64 {
        let mut hash = Fnv1a64::new();
        hash.write(self.manifest.as_bytes());
        hash.finish()
    }

    /// The claimed fingerprint is this contract's shape.
    pub fn matches(&self, fingerprint: u64) -> bool {
        self.fingerprint() == fingerprint
    }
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
    };

    #[test]
    fn fingerprint_is_fnv_of_exact_manifest() {
        assert_eq!(
            TEST_CONTRACT.fingerprint(),
            umpire_core::hash::fnv1a64(TEST_MANIFEST.as_bytes())
        );
        assert!(TEST_CONTRACT.matches(TEST_CONTRACT.fingerprint()));
        assert!(!TEST_CONTRACT.matches(TEST_CONTRACT.fingerprint() ^ 1));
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
