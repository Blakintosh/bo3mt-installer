//! The Chase probe for debug builds (feature `chase`): `chase set story <name>` swaps in a story, and
//! `chase set theme <name>` switches the theme.

use titanium::prelude::*;

use crate::app::SetupApp;

pub fn start(window: gpui_kit::AnyWindowHandle, app: Entity<SetupApp>, cx: &mut App) {
    let host = chase::probe::Host {
        set: Box::new(move |key, value, _, cx| match key {
            "story" => {
                let model = crate::stories::story(value)
                    .ok_or_else(|| format!("no story {value}; try {}", crate::stories::NAMES.join(", ")))?;
                app.update(cx, |a, cx| a.set_model(model, cx));
                Ok(format!("story {value}"))
            }
            "theme" => {
                let id = ThemeId::from_name(value).ok_or_else(|| format!("no theme {value}"))?;
                Theme::set(id, cx);
                Ok(format!("theme {value}"))
            }
            _ => Err(format!("unknown setting {key}; try story or theme")),
        }),
    };
    // A probe that can't start leaves the app as it is; Chase reports it can't connect.
    drop(chase::probe::start(window, "app", host, cx));
}
