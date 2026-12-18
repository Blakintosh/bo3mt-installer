//! Every story opens: one per mockup state and one per C# setup state (`chase set story <name>`).

#![allow(clippy::panic)]

use gscode_setup::stories::{NAMES, story};

#[test]
fn every_story_builds_a_screen() {
    for name in NAMES {
        let Some(m) = story(name) else { panic!("no story {name}") };
        assert!(!m.screen().footer.primary.label.is_empty(), "{name}");
    }
    assert!(story("nope").is_none());
}
