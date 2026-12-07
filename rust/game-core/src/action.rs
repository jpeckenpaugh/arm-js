//! Action vocabulary shared by contracts, generated docs, and runtime UI.
//!
//! The static vocabulary ([`ActionId`], [`ActionSpec`], [`ControlKind`]) is
//! declared once per game. The runtime projection ([`ActionSet`]) is the set of
//! actions valid for a seat right now: same IDs, but with the concrete token
//! and label that a client should show (for example, one token per legal
//! Checkers hop).
//!
//! Nothing here allocates. Tokens and labels live in fixed byte buffers, and a
//! push that would overflow the set or a buffer is refused whole.

/// Maximum number of actions in one runtime projection.
pub const ACTION_CAP: usize = 32;

/// Maximum token length, in bytes.
pub const ACTION_TOKEN_CAP: usize = 16;

/// Maximum label length, in bytes.
pub const ACTION_LABEL_CAP: usize = 40;

/// Stable action identity. The numeric value is part of the contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ActionId {
    NewMatch = 0,
    PlayMove = 1,
    Reset = 2,
    ShowMoves = 3,
    ShowHelp = 4,
    Menu = 5,
    Quit = 6,
    SelectGame = 7,
    Autopilot = 8,
    AutoStep = 9,
    Manual = 10,
    Frame = 11,
}

impl ActionId {
    /// The stable numeric id.
    pub const fn as_u32(self) -> u32 {
        self as u32
    }
}

/// How a host should present an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// Push button.
    Button,
    /// Not exposed as a control (debug/escape hatch).
    Hidden,
}

impl ControlKind {
    /// Manifest spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            ControlKind::Button => "button",
            ControlKind::Hidden => "hidden",
        }
    }
}

/// One declared action in a game's vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionSpec {
    /// Stable identity.
    pub id: ActionId,
    /// Stable programmatic name.
    pub name: &'static str,
    /// Display label.
    pub label: &'static str,
    /// Optional host key binding.
    pub key: &'static str,
    /// How a host should present it.
    pub control: ControlKind,
}

/// One concrete action offered now, with the seat-facing token and label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionInstance {
    /// The declared action this instance specializes.
    pub id: ActionId,
    token: [u8; ACTION_TOKEN_CAP],
    token_len: u8,
    label: [u8; ACTION_LABEL_CAP],
    label_len: u8,
}

impl ActionInstance {
    /// An empty instance. Not a valid action on its own.
    pub const EMPTY: Self = Self {
        id: ActionId::NewMatch,
        token: [0u8; ACTION_TOKEN_CAP],
        token_len: 0,
        label: [0u8; ACTION_LABEL_CAP],
        label_len: 0,
    };

    /// The seat-facing token, e.g. `r` or `3`.
    pub fn token(&self) -> &str {
        core::str::from_utf8(&self.token[..usize::from(self.token_len)]).unwrap_or("")
    }

    /// The seat-facing label, e.g. `Rock` or `a3–b4`.
    pub fn label(&self) -> &str {
        core::str::from_utf8(&self.label[..usize::from(self.label_len)]).unwrap_or("")
    }

    /// The declared identity.
    pub const fn id(&self) -> ActionId {
        self.id
    }

    /// Fill the instance. Returns `false` (changing nothing) if either value is
    /// too long.
    fn set(&mut self, id: ActionId, token: &str, label: &str) -> bool {
        let token_bytes = token.as_bytes();
        let label_bytes = label.as_bytes();
        if token_bytes.len() > ACTION_TOKEN_CAP || label_bytes.len() > ACTION_LABEL_CAP {
            return false;
        }
        self.id = id;
        self.token[..token_bytes.len()].copy_from_slice(token_bytes);
        self.token_len = token_bytes.len() as u8;
        self.label[..label_bytes.len()].copy_from_slice(label_bytes);
        self.label_len = label_bytes.len() as u8;
        true
    }
}

impl Default for ActionInstance {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// A fixed-capacity, ordered set of currently valid actions.
#[derive(Clone, Copy, Debug)]
pub struct ActionSet {
    entries: [ActionInstance; ACTION_CAP],
    len: u8,
}

impl ActionSet {
    /// An empty set.
    pub const fn new() -> Self {
        Self {
            entries: [ActionInstance::EMPTY; ACTION_CAP],
            len: 0,
        }
    }

    /// Remove every entry.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Number of entries.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether the set is empty.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Entry at `i`, if any. Preserves insertion order.
    pub fn get(&self, i: usize) -> Option<&ActionInstance> {
        self.entries.get(i).filter(|_| i < self.len())
    }

    /// Append one action. Returns `false` (changing nothing) on overflow or if
    /// the token/label exceed their fixed capacity.
    pub fn push(&mut self, id: ActionId, token: &str, label: &str) -> bool {
        let index = usize::from(self.len);
        if index >= ACTION_CAP {
            return false;
        }
        let mut instance = ActionInstance::EMPTY;
        if !instance.set(id, token, label) {
            return false;
        }
        self.entries[index] = instance;
        self.len += 1;
        true
    }

    /// Iterate the entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &ActionInstance> {
        self.entries[..usize::from(self.len)].iter()
    }
}

impl Default for ActionSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_preserves_order_and_ids() {
        let mut set = ActionSet::new();
        assert!(set.is_empty());
        assert!(set.push(ActionId::PlayMove, "r", "Rock"));
        assert!(set.push(ActionId::ShowHelp, "h", "Help"));
        assert!(set.push(ActionId::Menu, "q", "Menu"));
        assert_eq!(set.len(), 3);
        assert_eq!(set.get(0).map(ActionInstance::token), Some("r"));
        assert_eq!(set.get(0).map(ActionInstance::label), Some("Rock"));
        assert_eq!(set.get(1).map(ActionInstance::id), Some(ActionId::ShowHelp));
        assert_eq!(set.get(2).map(ActionInstance::token), Some("q"));
        assert_eq!(set.get(3), None);
        let tokens: [&str; 3] = [
            set.iter().next().unwrap().token(),
            set.iter().nth(1).unwrap().token(),
            set.iter().nth(2).unwrap().token(),
        ];
        assert_eq!(tokens, ["r", "h", "q"]);
    }

    #[test]
    fn overflow_is_refused_without_change() {
        let mut set = ActionSet::new();
        for _ in 0..ACTION_CAP {
            assert!(set.push(ActionId::PlayMove, "x", "Move"));
        }
        assert_eq!(set.len(), ACTION_CAP);
        assert!(!set.push(ActionId::Menu, "q", "Menu"));
        assert_eq!(set.len(), ACTION_CAP);
        assert_eq!(
            set.get(ACTION_CAP - 1).map(ActionInstance::label),
            Some("Move")
        );
    }

    #[test]
    fn overlong_token_or_label_is_refused() {
        let mut set = ActionSet::new();
        assert!(!set.push(ActionId::Menu, "0123456789abcdefg", "Menu"));
        assert!(!set.push(
            ActionId::Menu,
            "q",
            "0123456789012345678901234567890123456789X"
        ));
        assert!(set.is_empty());
        assert!(set.push(
            ActionId::Menu,
            "0123456789abcdef",
            "0123456789012345678901234567890123456789"
        ));
        assert_eq!(set.len(), 1);
        assert_eq!(set.get(0).unwrap().token().len(), ACTION_TOKEN_CAP);
        assert_eq!(set.get(0).unwrap().label().len(), ACTION_LABEL_CAP);
    }

    #[test]
    fn clear_empties_the_set() {
        let mut set = ActionSet::new();
        assert!(set.push(ActionId::Menu, "q", "Menu"));
        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        assert_eq!(set.iter().count(), 0);
        assert!(set.push(ActionId::NewMatch, "n", "New match"));
        assert_eq!(set.get(0).map(ActionInstance::id), Some(ActionId::NewMatch));
    }

    #[test]
    fn action_ids_have_stable_values() {
        let ids = [
            ActionId::NewMatch,
            ActionId::PlayMove,
            ActionId::Reset,
            ActionId::ShowMoves,
            ActionId::ShowHelp,
            ActionId::Menu,
            ActionId::Quit,
            ActionId::SelectGame,
            ActionId::Autopilot,
            ActionId::AutoStep,
            ActionId::Manual,
        ];
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(id.as_u32(), index as u32);
        }
        for (index, id) in ids.iter().enumerate() {
            for other in ids.iter().skip(index + 1) {
                assert_ne!(id, other);
            }
        }
    }
}
