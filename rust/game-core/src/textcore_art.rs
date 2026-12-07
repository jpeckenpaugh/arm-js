//! Sidecar-art text blocks for Lokarta.
//!
//! Design source: `jpeckenpaugh.github.io/textcore/art/sidecar.json`, vendored
//! byte-for-byte at `rust/game-core/art/lokarta-sidecar.json`. **The JSON is the
//! design source of truth.** These tables are a hand-generated, allocation-free
//! snapshot of its `label` and `lines` fields; `color_mask`/`color_map` are
//! deliberately ignored because the appliance renders monochrome text.
//!
//! Rendering mirrors upstream `src/bin/play.rs` (`render_for_screen`,
//! `render_players_side_by_side`, `render_repeated`, `render_single`,
//! `render_logo`): players are separated by three spaces, repeats by two, and
//! all padding is measured in `char`s (not bytes) so labels line up.

use core::fmt;

/// One sidecar art piece: stable id, display label, and exact ASCII lines.
#[derive(Clone, Copy, Debug)]
pub struct Art {
    pub id: &'static str,
    pub label: &'static str,
    pub lines: &'static [&'static str],
}

/// All eight sidecar pieces reachable through the Lokarta screen hooks.
pub const ARTS: &[Art] = &[
    Art {
        id: r#"logo.lokarta"#,
        label: r#"Lokarta"#,
        lines: &[
            r#"    __          __              __       "#,
            r#"   /#/   ____  /#/______ ______/#/_____ _"#,
            r#"  /#/   /#__#\/#//_/#__#`/#___/#__/#__#`/"#,
            r#" /#/___/#/_/#/#,< /#/_/#/#/  /#/_/#/_/#/ "#,
            r#"/_____/\____/_/|_|\__,_/_/   \__/\__,_/  "#,
        ],
    },
    Art {
        id: r#"player.guy"#,
        label: r#"Guy"#,
        lines: &[
            r#"  /)))\"#,
            r#" ()' '))"#,
            r#" (( - ()"#,
            r#" ,-\./-."#,
            r#"|   :   |"#,
            r#"|_| : |_|"#,
            r#" \'==='/"#,
            r#"  |.|.|"#,
            r#"  |_|_|"#,
            r#" (__/__) "#,
        ],
    },
    Art {
        id: r#"player.gal"#,
        label: r#"Gal"#,
        lines: &[
            r#"  ///\\"#,
            r#" //. .|\"#,
            r#"//\_-_/\\"#,
            r#"\/`'-'`\/"#,
            r#"/_|   |_\"#,
            r#" \\___//"#,
            r#" /\) (/\"#,
            r#"/_______\"#,
            r#"  |_|_|"#,
            r#" (__/__)"#,
        ],
    },
    Art {
        id: r#"enemy.baby_crow"#,
        label: r#"Baby Crow"#,
        lines: &[
            r#"  _\|      __     |/_"#,
            r#"_-  \_   _/"->   _/  -_"#,
            r#"-_    `-'(   )`-'    _-"#,
            r#" `=.__.=-(   )-=.__.='"#,
            r#"         |/-\|"#,
            r#"         Y   Y"#,
        ],
    },
    Art {
        id: r#"enemy.hawk"#,
        label: r#"Hawk"#,
        lines: &[
            r#"/\\          /\"#,
            r#"\\\'\,      / //"#,
            r#" \\\//_  __/ //'"#,
            r#"  \_- \/' /  //<'"#,
            r#"    \ ///  <//'"#,
            r#"    /  >>   \\\`"#,
            r#"   /,)-^>>  _\`\"#,
            r#"   (/   \\ / \\/\"#,
            r#"         //  /\__\"#,
            r#"        ((`"#,
        ],
    },
    Art {
        id: r#"scene.house"#,
        label: r#"House"#,
        lines: &[
            r#"     [==]"#,
            r#"  /===================\"#,
            r#" / # # # # # # # # # # \"#,
            r#"/_#_#_#_#_#_#_#_#_#_#_#_\"#,
            r#"|   __    _____    __   |"#,
            r#"|  [##]  |     |  [##]  |"#,
            r#"|  [__]  |     |  [__]  |"#,
            r#"|        |o    |        |"#,
            r#"|        |     |        |"#,
            r#"|________=======________|"#,
        ],
    },
    Art {
        id: r#"scene.tree_large"#,
        label: r#"Tree"#,
        lines: &[
            r#"      /\"#,
            r#"     /##\"#,
            r#"    /####\"#,
            r#"   /######\"#,
            r#"  /########\"#,
            r#" /##########\"#,
            r#"/############\"#,
            r#"~~~~~/||\~~~~~"#,
        ],
    },
    Art {
        id: r#"npc.mushy"#,
        label: r#"Mushy"#,
        lines: &[r#"  __"#, r#".'__'."#, r#"'(..)'"#, r#"  )("#],
    },
];

/// Look up an art piece by its sidecar id.
pub fn lookup(id: &str) -> Option<&'static Art> {
    ARTS.iter().find(|art| art.id == id)
}

/// The composed art block a screen wants, already resolved to art tables.
#[derive(Clone, Copy, Debug)]
pub enum ScreenArt {
    Logo(&'static Art),
    Players(&'static Art, &'static Art),
    Single(&'static Art),
    Repeated(&'static Art, usize),
}

/// Resolve the art block for `screen`, using `text` for battle disambiguation.
///
/// This mirrors `sidecar.json`'s `hooks` map:
///
/// - `title` -> `logo.lokarta`
/// - `choose_adventurer` -> `player.guy` / `player.gal` side by side
/// - `town` -> `scene.house` x3
/// - `forest` -> `scene.tree_large` x5
/// - `dialog` -> `npc.mushy`
/// - `battle` -> `enemy.hawk` when the text mentions a Hawk, otherwise
///   `enemy.baby_crow` repeated once per living crow line (minimum 1)
///
/// Every other screen has no art.
pub fn art_for_screen(screen: &str, text: &str) -> Option<ScreenArt> {
    match screen {
        "title" => lookup("logo.lokarta").map(ScreenArt::Logo),
        "choose_adventurer" => Some(ScreenArt::Players(
            lookup("player.guy")?,
            lookup("player.gal")?,
        )),
        "town" => lookup("scene.house").map(|art| ScreenArt::Repeated(art, 3)),
        "forest" => lookup("scene.tree_large").map(|art| ScreenArt::Repeated(art, 5)),
        "dialog" => lookup("npc.mushy").map(ScreenArt::Single),
        "battle" => {
            if text.contains("Hawk") {
                lookup("enemy.hawk").map(ScreenArt::Single)
            } else {
                let count = crow_count(text);
                lookup("enemy.baby_crow").map(|art| ScreenArt::Repeated(art, count))
            }
        }
        _ => None,
    }
}

/// Number of living crow lines in a battle view, clamped to at least one.
fn crow_count(text: &str) -> usize {
    let count = text
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("- Baby Crow") || line.starts_with("- Crow")
        })
        .count();
    if count == 0 {
        1
    } else {
        count
    }
}

/// Render the screen's art block. `None` means the screen has no art (nothing
/// was written); `Some(Err)` is a writer failure from the caller's sink.
pub fn render_for_screen(
    screen: &str,
    text: &str,
    out: &mut impl fmt::Write,
) -> Option<fmt::Result> {
    let art = art_for_screen(screen, text)?;
    Some(match art {
        ScreenArt::Logo(art) => render_logo(art, out),
        ScreenArt::Players(left, right) => render_players(left, right, out),
        ScreenArt::Single(art) => render_single(art, out),
        ScreenArt::Repeated(art, count) => render_repeated(art, count, out),
    })
}

fn width(art: &Art) -> usize {
    art.lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0)
}

fn write_label(out: &mut impl fmt::Write, label: &str) -> fmt::Result {
    out.write_char('[')?;
    out.write_str(label)?;
    out.write_char(']')
}

fn pad_to(out: &mut impl fmt::Write, text: &str, width: usize) -> fmt::Result {
    out.write_str(text)?;
    for _ in text.chars().count()..width {
        out.write_char(' ')?;
    }
    Ok(())
}

fn pad_label(out: &mut impl fmt::Write, label: &str, width: usize) -> fmt::Result {
    write_label(out, label)?;
    let used = label.chars().count() + 2;
    for _ in used..width {
        out.write_char(' ')?;
    }
    Ok(())
}

fn line_at(art: &Art, index: usize) -> &'static str {
    art.lines.get(index).copied().unwrap_or("")
}

fn render_logo(art: &Art, out: &mut impl fmt::Write) -> fmt::Result {
    for line in art.lines {
        out.write_str(line)?;
        out.write_char('\n')?;
    }
    Ok(())
}

fn render_single(art: &Art, out: &mut impl fmt::Write) -> fmt::Result {
    write_label(out, art.label)?;
    out.write_char('\n')?;
    for line in art.lines {
        out.write_str(line)?;
        out.write_char('\n')?;
    }
    Ok(())
}

fn render_players(left: &Art, right: &Art, out: &mut impl fmt::Write) -> fmt::Result {
    let left_width = width(left);
    let gap = "   ";
    let rows = left.lines.len().max(right.lines.len());

    pad_label(out, left.label, left_width)?;
    out.write_str(gap)?;
    write_label(out, right.label)?;
    out.write_char('\n')?;

    for index in 0..rows {
        pad_to(out, line_at(left, index), left_width)?;
        out.write_str(gap)?;
        out.write_str(line_at(right, index))?;
        out.write_char('\n')?;
    }
    Ok(())
}

fn render_repeated(art: &Art, count: usize, out: &mut impl fmt::Write) -> fmt::Result {
    let count = if count == 0 { 1 } else { count };
    let width = width(art);
    let gap = "  ";

    for index in 0..count {
        if index > 0 {
            out.write_str(gap)?;
        }
        pad_label(out, art.label, width)?;
    }
    out.write_char('\n')?;

    for row in 0..art.lines.len() {
        for index in 0..count {
            if index > 0 {
                out.write_str(gap)?;
            }
            pad_to(out, line_at(art, row), width)?;
        }
        out.write_char('\n')?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn render(screen: &str, text: &str) -> String {
        let mut out = String::new();
        if let Some(result) = render_for_screen(screen, text, &mut out) {
            result.expect("fmt");
        } else {
            panic!("expected art for screen {screen}");
        }
        out
    }

    #[test]
    fn table_covers_the_eight_sidecar_pieces() {
        let mut ids: Vec<&str> = ARTS.iter().map(|art| art.id).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            vec![
                "enemy.baby_crow",
                "enemy.hawk",
                "logo.lokarta",
                "npc.mushy",
                "player.gal",
                "player.guy",
                "scene.house",
                "scene.tree_large",
            ]
        );
        assert!(ARTS.iter().all(|art| !art.lines.is_empty()));
        assert!(ARTS.iter().all(|art| !art.label.is_empty()));
    }

    #[test]
    fn title_renders_the_logo() {
        let block = render("title", "");
        assert!(block.contains("____"), "{block}");
        assert!(block.contains("/#/"), "{block}");
        assert_eq!(block.lines().count(), 5);
    }

    #[test]
    fn players_are_side_by_side_with_three_space_gap() {
        let block = render("choose_adventurer", "");
        let first = block.lines().next().expect("label row");
        assert!(first.starts_with("[Guy]"), "{first}");
        assert!(first.contains("[Gal]"), "{first}");
        assert!(first.contains("   [Gal]"), "{first}");
        let rows: Vec<&str> = block.lines().collect();
        assert_eq!(rows.len(), 11);
        assert!(rows[2].contains("()' '))"), "{block}");
        assert!(rows[2].contains("//. .|\\"), "{block}");
    }

    #[test]
    fn repeated_scenes_repeat_and_align() {
        let town = render("town", "");
        assert_eq!(town.matches("[House]").count(), 3, "{town}");
        assert_eq!(town.lines().count(), 11);

        let forest = render("forest", "");
        assert_eq!(forest.matches("[Tree]").count(), 5, "{forest}");
        assert_eq!(forest.lines().count(), 9);
    }

    #[test]
    fn dialog_and_battle_hooks() {
        let mushy = render("dialog", "Hey you!");
        assert!(mushy.starts_with("[Mushy]"), "{mushy}");
        assert!(mushy.contains("'(..)'"), "{mushy}");

        let crow = render(
            "battle",
            "  - Baby Crow  HP 10/10\n  - Baby Crow  HP 10/10\n",
        );
        assert_eq!(crow.matches("[Baby Crow]").count(), 2, "{crow}");

        let hawk = render("battle", "Stage 3: Hawk Boss");
        assert_eq!(hawk.matches("[Hawk]").count(), 1, "{hawk}");
        assert!(hawk.contains("/\\\\          /\\"), "{hawk}");
    }

    #[test]
    fn non_art_screens_render_nothing() {
        for screen in [
            "name_select",
            "name_input",
            "fortune_select",
            "confirm",
            "shop",
            "victory",
            "game_over",
        ] {
            let mut out = String::new();
            assert!(
                render_for_screen(screen, "", &mut out).is_none(),
                "{screen}"
            );
            assert!(out.is_empty(), "{screen}");
        }
    }

    #[test]
    fn labels_are_preserved() {
        assert_eq!(lookup("scene.house").map(|art| art.label), Some("House"));
        assert_eq!(
            lookup("enemy.baby_crow").map(|art| art.label),
            Some("Baby Crow")
        );
        assert_eq!(lookup("npc.mushy").map(|art| art.label), Some("Mushy"));
    }
}
