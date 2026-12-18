//! Draws the model's [`Screen`] with Titanium, in three clear bands: a product header, a scrollable form body
//! (folder, options, components, notices, handoff), and a pinned action footer. It decides nothing; every word and
//! state comes from the screen.

pub mod raw;

use titanium::prelude::*;

use crate::app::SetupApp;
use crate::model::screen::{Action, Activity, Folder, Footer, Handoff, Notice, NoticeLine, Row, Screen, Tick, Tone};

impl Render for SetupApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.screen;
        let bundle = &self.model.snapshot().bundle;

        let mut content = vstack().gap(Space::S5).pad_x(Space::S6).pad_y(Space::S5).child(folder(&s.folder, cx));
        if let Some(choice) = &s.choice {
            content = content.child(option(choice, cx));
        }
        if let Some(label) = &s.rows_label {
            content = content.child(rows(label, &s.rows, cx));
        }
        content = content.children(s.notices.iter().enumerate().map(|(i, n)| notice(i, n)));
        if s.elevate {
            content = content.child(elevate(cx));
        }
        if let Some((label, checked)) = &s.cleanup {
            let me = cx.entity();
            content = content.child(
                Checkbox::new("cleanup", label.clone(), *checked)
                    .on_toggle(move |on, _, cx| me.update(cx, |this, cx| this.set_remove_data(on, cx))),
            );
        }
        if let Some(h) = &s.handoff {
            content = content.child(handoff(h, cx));
        }

        let shell = vstack()
            .child(
                panel(Surface::Card)
                    .pad_x(Space::S6)
                    .pad_y(Space::S5)
                    .child(header(s, bundle.icon.as_deref(), bundle.icon_name.as_deref(), cx)),
            )
            .child(divider())
            .child(content)
            .child(divider())
            .child(panel(Surface::Card).pad_x(Space::S6).pad_y(Space::S4).child(footer(&s.footer, cx)));

        panel(Surface::Base).fill().child(raw::fit_height(shell))
    }
}

fn tone_intent(tone: Tone) -> Option<Intent> {
    match tone {
        Tone::Muted => None,
        Tone::Accent => Some(Intent::Accent),
        Tone::Caution => Some(Intent::Caution),
        Tone::Danger => Some(Intent::Danger),
        Tone::Positive => Some(Intent::Positive),
    }
}

fn header(s: &Screen, icon: Option<&std::path::Path>, icon_name: Option<&str>, cx: &App) -> impl IntoElement {
    let mut words = vstack()
        .gap(Space::S1)
        .grow()
        .child(
            hstack()
                .gap(Space::S2)
                .align(Align::Center)
                .child(text(Text::Title, s.name.clone()))
                .child(Badge::new(s.version.clone()).intent(Intent::Accent)),
        )
        .child(text(Text::Body, s.summary.clone()).fg(Fg::Muted));
    if let Some(replaces) = &s.replaces {
        words = words.child(text(Text::Caption, replaces.clone()).fg(Fg::Subtle));
    }
    hstack().gap(Space::S4).align(Align::Center).child(raw::product_icon(icon, icon_name, cx)).child(words)
}

fn folder(f: &Folder, cx: &mut Context<SetupApp>) -> impl IntoElement {
    let path = f.path.clone().unwrap_or_else(|| "Not found".to_owned());
    let me = cx.entity();
    let mut change = Button::new("change-folder", "Change…")
        .kind(ButtonKind::Secondary)
        .on_click(move |_, _, cx| me.update(cx, |this, cx| this.change_folder(cx)));
    if !f.can_change {
        change = change.disabled("Wait for it to finish");
    }
    let field = panel(Surface::Card)
        .border(Border::Strong)
        .radius(Radius::Sm)
        .pad_x(Space::S2_5)
        .grow()
        .child(
            hstack()
                .min_height(ControlSize::Default)
                .align(Align::Center)
                .child(
                    text(Text::MonoSmall, path.clone())
                        .fg(if f.path.is_some() { Fg::Default } else { Fg::Subtle })
                        .truncate()
                        .tooltip(path),
                ),
        );
    let mut hint = hstack().gap(Space::S1_5).align(Align::Center);
    if let Some(intent) = tone_intent(f.hint_tone) {
        hint = hint.child(Glyph::new(Icon::Warning, Some(intent), ""));
    } else if f.path.is_some() && f.hint == "Mod Tools found" {
        hint = hint.child(Glyph::new(Icon::Check, Some(Intent::Positive), ""));
    }
    hint = hint.child(text(Text::Caption, f.hint.clone()).fg(Fg::Muted));
    vstack()
        .gap(Space::S1_5)
        .child(text(Text::BodyStrong, "Black Ops III folder"))
        .child(hstack().gap(Space::S2).align(Align::Center).child(field).child(change))
        .child(hint)
}

fn option(c: &crate::model::screen::Choice, cx: &mut Context<SetupApp>) -> impl IntoElement {
    let mut group = panel(Surface::Card).border(Border::Default).radius(Radius::Md);
    for (i, (value, title, caption)) in c.values.iter().enumerate() {
        if i > 0 {
            group = group.child(divider());
        }
        let chosen = i == c.selected;
        let mut radio = Radio::new(("option", i), title.clone(), chosen);
        if c.enabled {
            let me = cx.entity();
            let v = value.clone();
            radio = radio.on_pick(move |_, cx| me.update(cx, |this, cx| this.choose(&v, cx)));
        }
        let mut row = vstack().gap(Space::S0_5).pad_x(Space::S3).pad_y(Space::S2_5).child(radio);
        if !caption.is_empty() {
            row = row.child(raw::radio_caption(text(Text::Caption, caption.clone()).fg(Fg::Muted)));
        }
        group = group.child(row);
    }
    vstack().gap(Space::S1_5).child(text(Text::BodyStrong, c.label.clone())).child(group)
}

fn rows(label: &str, rows: &[Row], cx: &mut Context<SetupApp>) -> impl IntoElement {
    let mut inner = vstack();
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            inner = inner.child(divider());
        }
        inner = inner.child(row(i, r, cx));
    }
    let list = panel(Surface::Card)
        .border(Border::Default)
        .radius(Radius::Md)
        .child(vstack().max_height(ListHeight::Tall).scroll("setup-rows").child(inner));
    vstack().gap(Space::S2).child(text(Text::BodyStrong, label.to_owned())).child(list)
}

fn row(i: usize, r: &Row, cx: &mut Context<SetupApp>) -> impl IntoElement {
    let surface = if r.depth > 0 { Surface::Base } else { Surface::Card };
    let title_style = if r.depth > 0 { Text::Body } else { Text::BodyStrong };
    let (title_fg, caption_fg) = if r.dim { (Fg::Subtle, Fg::Subtle) } else { (Fg::Default, Fg::Muted) };
    let words = vstack()
        .gap(Space::S0_5)
        .grow()
        .child(text(title_style, r.title.clone()).fg(title_fg))
        .child(text(Text::Caption, r.caption.clone()).fg(caption_fg));
    let mut line = hstack().gap(Space::S3).align(Align::Start);
    if r.depth > 0 {
        line = line.child(vstack().width(Width::IconSlot));
    }
    if r.tick != Tick::None {
        let mut b = Checkbox::new(("tick", i), r.title.clone(), r.tick.is_on()).label_hidden();
        if r.tick.can_toggle() {
            let me = cx.entity();
            let key = r.key.clone();
            b = b.on_toggle(move |_, _, cx| me.update(cx, |this, cx| this.toggle(&key, cx)));
        } else {
            b = b.disabled(r.fixed_reason.clone().unwrap_or_else(|| "Can't be changed here".to_owned()));
        }
        line = line.child(b);
    }
    line = line.child(words).child(status(r));
    panel(surface).id(("row", i)).pad_x(Space::S3).pad_y(Space::S2_5).child(line)
}

fn status(r: &Row) -> AnyElement {
    if r.status.is_empty() {
        return vstack().into_any_element();
    }
    match (tone_intent(r.tone), r.activity) {
        (_, Activity::Done) => hstack()
            .gap(Space::S1)
            .align(Align::Center)
            .child(Glyph::new(Icon::Check, Some(Intent::Positive), ""))
            .child(text(Text::Caption, r.status.clone()).fg(Fg::Muted))
            .into_any_element(),
        (Some(intent), _) => Badge::new(r.status.clone()).intent(intent).into_any_element(),
        (None, _) => text(Text::Caption, r.status.clone()).fg(Fg::Muted).into_any_element(),
    }
}

fn notice(i: usize, n: &Notice) -> impl IntoElement {
    let (intent, icon) = match n.tone {
        Tone::Danger => (Intent::Danger, Icon::Error),
        Tone::Accent | Tone::Muted => (Intent::Accent, Icon::Info),
        Tone::Positive => (Intent::Positive, Icon::CircleCheck),
        Tone::Caution => (Intent::Caution, Icon::Warning),
    };
    let mut body = vstack().gap(Space::S1).pad_y(Space::S1);
    for (idx, line) in n.body.iter().enumerate() {
        let el: AnyElement = match line {
            NoticeLine::Text(t) if t.ends_with(':') => {
                let heading = text(Text::Caption, t.clone()).fg(Fg::Default);
                if idx > 0 {
                    vstack().pad_y(Space::S0_5).child(heading).into_any_element()
                } else {
                    heading.into_any_element()
                }
            }
            NoticeLine::Text(t) => text(Text::Caption, t.clone()).fg(Fg::Muted).into_any_element(),
            NoticeLine::Item(t) => hstack()
                .gap(Space::S2)
                .pad_x(Space::S1)
                .child(text(Text::Caption, "•").fg(Fg::Subtle))
                .child(vstack().grow().child(text(Text::Caption, t.clone()).fg(Fg::Muted)))
                .into_any_element(),
        };
        body = body.child(el);
    }
    Banner::new(("notice", i), intent, icon, n.title.clone()).rows(vec![body.into_any_element()], true)
}

fn elevate(cx: &mut Context<SetupApp>) -> impl IntoElement {
    let me = cx.entity();
    let restart = Button::new("restart-elevated", "Restart as administrator")
        .kind(ButtonKind::Secondary)
        .size(ControlSize::Compact)
        .on_click(move |_, _, cx| me.update(cx, |this, cx| this.restart_elevated(cx)));
    Banner::new("elevate", Intent::Caution, Icon::Warning, "This folder needs administrator rights.")
        .trailing(restart)
}

/// "Continue with Blackbird": an offer beside Install, so it's a secondary button in an accent banner.
fn handoff(h: &Handoff, cx: &mut Context<SetupApp>) -> impl IntoElement {
    let me = cx.entity();
    let go = button("continue-with-blackbird", &h.action, ButtonKind::Secondary)
        .size(ControlSize::Compact)
        .busy(h.action.label.ends_with('…'))
        .on_click(move |_, _, cx| me.update(cx, |this, cx| this.continue_with_blackbird(cx)));
    Banner::new("handoff", Intent::Accent, Icon::Info, h.title.clone())
        .message(h.body.clone())
        .rows(vec![hstack().pad_y(Space::S1).child(go).into_any_element()], true)
}

fn button(id: &'static str, a: &Action, kind: ButtonKind) -> Button {
    let b = Button::new(id, a.label.clone()).kind(kind);
    match &a.disabled {
        Some(reason) => b.disabled(reason.clone()),
        None => b,
    }
}

fn footer(f: &Footer, cx: &mut Context<SetupApp>) -> impl IntoElement {
    let mut status = hstack().gap(Space::S1_5).align(Align::Center).grow();
    let glyph = match (f.done, f.tone) {
        (true, _) => Some((Icon::Check, Intent::Positive)),
        (false, Tone::Caution) => Some((Icon::Warning, Intent::Caution)),
        (false, Tone::Danger) => Some((Icon::Error, Intent::Danger)),
        (false, Tone::Positive) => Some((Icon::CircleCheck, Intent::Positive)),
        _ => None,
    };
    if let Some((icon, intent)) = glyph {
        status = status.child(Glyph::new(icon, Some(intent), ""));
    }
    // In a growing stack (min width 0), so a long status wraps beside the buttons instead of running under them.
    status = status.child(vstack().grow().child(text(Text::Body, f.status.clone()).fg(if f.tone == Tone::Muted {
        Fg::Muted
    } else {
        Fg::Default
    })));
    let mut actions = hstack().gap(Space::S2).align(Align::Center);
    if let Some(a) = &f.secondary {
        let me = cx.entity();
        actions = actions.child(
            button("secondary", a, ButtonKind::Ghost)
                .on_click(move |_, _, cx| me.update(cx, |this, cx| this.secondary(cx))),
        );
    }
    let me = cx.entity();
    let kind = if f.primary.accent { ButtonKind::Primary } else { ButtonKind::Secondary };
    actions = actions.child(
        button("primary", &f.primary, kind)
            .busy(f.primary.label.ends_with('…'))
            .on_click(move |_, _, cx| me.update(cx, |this, cx| this.primary(cx))),
    );
    hstack().gap(Space::S3).align(Align::Center).child(status).child(actions)
}
