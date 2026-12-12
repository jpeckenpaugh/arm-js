//! Guest-side 3D workload selector.
//!
//! The ARM guest owns the *choice*: it prints a four-model menu, publishes the
//! ordinary `1`–`4`/`Q` action tokens, and on a choice emits a hidden
//! `_spin:<index>` host-control token carrying the model label. The pixels are
//! rendered by the host GLES wasm sidecar, not by this ELF; no model data or
//! framebuffer lives in the ARM image.
//!
//! Registry order is the sidecar's `gpu_run_spin` order:
//! `0 Gem`, `1 NPU`, `2 Human-in-the-Loop`, `3 Buddha`.

use game_core::{ActionId, ActionSet};

use crate::{
    clear_screen, emit_actions, first_token, print, print_frame, push_action, read_line,
    write_text, LINE_CAP,
};

const MODELS: [(&str, &str); 4] = [
    ("1", "Gem"),
    ("2", "NPU"),
    ("3", "Human-in-the-Loop"),
    ("4", "Buddha"),
];

/// Hidden host-control tokens in the sidecar's registry order. Fixed strings
/// keep the guest allocation-free.
const SPIN_TOKENS: [&str; 4] = ["_spin:0", "_spin:1", "_spin:2", "_spin:3"];

fn model_actions() -> ActionSet {
    let mut set = ActionSet::new();
    for (token, label) in MODELS {
        push_action(&mut set, ActionId::SelectGame, token, label);
    }
    push_action(&mut set, ActionId::Quit, "q", "Back");
    set
}

fn selection_actions(index: usize) -> ActionSet {
    let mut set = ActionSet::new();
    // The hidden token is what the browser watches for. Keep the ordinary menu
    // actions in the same manifest so the page's model buttons stay live.
    push_action(
        &mut set,
        ActionId::Frame,
        SPIN_TOKENS[index],
        MODELS[index].1,
    );
    for (token, label) in MODELS {
        push_action(&mut set, ActionId::SelectGame, token, label);
    }
    push_action(&mut set, ActionId::Quit, "q", "Back");
    set
}

fn print_model_menu(set: &ActionSet) {
    print_frame("3D Workloads — host GLES sidecar");
    write_text(
        "  The ARM guest selects a model; the host GLES sidecar renders it.\n  No model assets are loaded into the ARM ELF.\n\n",
    );
    for action in set.iter() {
        if action.token().starts_with('_') {
            continue;
        }
        print(format_args!("  {}) {}\n", action.token(), action.label()));
    }
    write_text("\n  Choose 1-4 or Q: ");
}

/// Print the model menu until the operator chooses Back. A model choice emits
/// `_spin:<index>` and returns to the same menu so another model can be chosen.
pub(crate) fn run_spin_demo() {
    let mut line = [0u8; LINE_CAP + 1];
    loop {
        let set = model_actions();
        clear_screen();
        emit_actions(&set);
        print_model_menu(&set);

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        let index = match command {
            b'1' => 0,
            b'2' => 1,
            b'3' => 2,
            b'4' => 3,
            _ => {
                write_text("\n  Please choose 1-4, or Q to go back.\n");
                continue;
            }
        };

        emit_actions(&selection_actions(index));
        print(format_args!(
            "\n  Selected: {} (model {}) — host GLES sidecar renders this workload.\n",
            MODELS[index].1, index
        ));
    }
}
