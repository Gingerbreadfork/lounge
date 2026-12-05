//! Keeps the guides honest: every Rust block in the tutorial and the recipes is code from this
//! crate, or from the file `lgp-tool new` writes.

use std::path::Path;

/// The lines of `text` that hold something, without their indentation.
fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// Each Rust block of the guide at `path`, with the line it opens on and where its code is
/// said to come from in the `<!-- from: … -->` comment above it.
fn blocks(path: &Path) -> Vec<(usize, Option<String>, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut found, mut from, mut open) = (Vec::new(), None, None::<(usize, String)>);
    for (at, line) in text.lines().enumerate() {
        match &mut open {
            Some((_, code)) if line.trim() != "```" => {
                code.push_str(line);
                code.push('\n');
            }
            Some(_) => {
                let (started, code) = open.take().unwrap();
                found.push((started, from.take(), code));
            }
            None if line.trim() == "```rust" => open = Some((at + 1, String::new())),
            None => {
                if let Some(named) = line.trim().strip_prefix("<!-- from: ").and_then(|rest| rest.strip_suffix(" -->")) {
                    from = Some(named.to_string());
                } else if !line.trim().is_empty() {
                    from = None;
                }
            }
        }
    }
    found
}

fn check(guide: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = here.join("../../docs").join(guide);
    let found = blocks(&path);
    assert!(!found.is_empty(), "{guide} shows no Rust at all");
    for (line, from, code) in found {
        let from = from.unwrap_or_else(|| panic!("{guide}:{line}: a Rust block with no `<!-- from: file -->` line above it"));
        // The file a new plugin starts with is kept in the tool, with places for its names.
        let (source, code) = if from == "lgp-tool new" {
            (here.join("../lgp-tool/src/author.rs"), code.replace("\"From Gallery\"", "@ROW_TITLE@").replace("\"Gallery\"", "@NAME@").replace("\"local.gallery\"", "@ID@"))
        } else {
            (here.join("src").join(&from), code)
        };
        let text = std::fs::read_to_string(&source).unwrap_or_else(|e| panic!("{guide}:{line}: {}: {e}", source.display()));
        // In the tool the file opens on the line that names it.
        let whole = lines(&text.replace("const LIB_RS: &str = r#\"", ""));
        let shown = lines(&code);
        assert!(!shown.is_empty(), "{guide}:{line}: an empty block");
        let there = whole.windows(shown.len()).any(|window| window == shown.as_slice());
        let first_missing = shown.iter().find(|l| !whole.contains(l)).cloned().unwrap_or_else(|| "every line is there, but not together and in this order".into());
        assert!(there, "{guide}:{line}: this block is not in {from} as shown. First difference: {first_missing}");
    }
}

#[test]
fn the_tutorial_shows_code_that_is_built_and_tested() {
    check("PLUGIN_TUTORIAL.md");
}

#[test]
fn the_recipes_show_code_that_is_built_and_tested() {
    check("PLUGIN_RECIPES.md");
}
