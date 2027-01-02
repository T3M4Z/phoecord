//! [`crate::FIXES_DISCORD`] against `docs/DISCORD-BUGS.md` and the `DISCORD-BUG:` comments, so
//! that the tag of the Plugins page and the two cannot drift apart.

use std::collections::BTreeSet;

/// Named by a row of the table, but made for something else: no tag.
const FOR_SOMETHING_ELSE: &[&str] = &[
    // Its purpose is your own names and pictures; one FAQ answer offers it against a bug.
    "edit_users",
    // Its purpose is hiding media; the workaround is only for how its stickers come and go.
    "hide_media",
];

const DOC: &str = include_str!("../../../docs/DISCORD-BUGS.md");

#[test]
fn every_plugin_of_a_bug_has_the_tag_and_no_other() {
    let manifests = crate::builtin();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bugs = BTreeSet::new();
    for m in manifests.iter().map(|p| p.manifest()) {
        let source = format!("phoecord-plugins/src/{}.rs", m.id);
        // A row names a plugin by its name in the first column, or its source in the second.
        let named = DOC.lines().filter(|l| l.starts_with('|')).any(|row| {
            let mut columns = row.split('|').skip(1);
            let workaround = columns.next().unwrap_or_default();
            let code = columns.next().unwrap_or_default();
            code.contains(&source)
                || workaround
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word == m.name)
        });
        let marked = std::fs::read_to_string(src.join(format!("{}.rs", m.id)))
            .is_ok_and(|text| text.contains("// DISCORD-BUG:"));
        if named || marked {
            bugs.insert(m.id.as_str());
        }
    }
    for id in FOR_SOMETHING_ELSE {
        assert!(bugs.remove(id), "{id} is named nowhere any more");
    }
    let tagged: BTreeSet<&str> = crate::FIXES_DISCORD.iter().copied().collect();
    assert_eq!(tagged, bugs);
}
