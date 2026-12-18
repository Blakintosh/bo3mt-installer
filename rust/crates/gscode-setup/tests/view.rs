//! T2: the window reacts to input as the model says: a row's box toggles its row, a fixed box doesn't, Install
//! starts the job and locks the window, Uninstall opens the review. Each runs the real view in a headless window.

#![allow(clippy::expect_used)] // a failed setup should stop the test with its reason
#![allow(clippy::disallowed_methods)] // the headless window's size

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use gscode_setup::app::SetupApp;
use gscode_setup::fixture::Fixture;
use gscode_setup::model::screen::Tick;
use titanium::theme::ThemeId;

fn open(cx: &mut TestAppContext, f: Fixture) -> (AnyWindowHandle, Entity<SetupApp>) {
    use std::future::Future as _;
    use std::task::{Context, Poll, Waker};

    cx.update(|cx| titanium::init(ThemeId::Graphite, cx));
    let opening = cx.update(|cx| {
        let bounds = gpui_kit::Bounds {
            origin: gpui_kit::Point::default(),
            size: gpui_kit::size(gpui_kit::px(560.), gpui_kit::px(1200.)),
        };
        gpui_kit::open_window(
            gpui_kit::WindowOptions {
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| SetupApp::new(f.model(), None)),
        )
    });
    cx.run_until_parked();
    let mut opening = std::pin::pin!(opening);
    let opened = match opening.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(opened) => Some(opened),
        Poll::Pending => None,
    };
    opened.expect("the window is open once the loop has run").expect("open test window")
}

#[gpui_kit::test]
fn ticking_a_row_changes_the_plan(cx: &mut TestAppContext) {
    let (window, app) = open(cx, Fixture::shaders());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(("tick", 0usize)).label(), Some("Tessellation"));
        window.click(("tick", 0usize), cx);
        assert_eq!(app.read(cx).screen().rows[0].tick, Tick::Off);
        // Collision is fixed: its box says why and a click changes nothing.
        window.click(("tick", 1usize), cx);
        assert_eq!(app.read(cx).screen().rows[1].tick, Tick::FixedOff);
    })
    .expect("window");
}

#[gpui_kit::test]
fn install_locks_the_window_until_the_job_ends(cx: &mut TestAppContext) {
    let (window, app) = open(cx, Fixture::shaders());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("primary", cx);
        let screen = app.read(cx).screen().clone();
        assert!(!screen.can_close);
        assert_eq!(screen.rows_label.as_deref(), Some("Installing"));
        assert_eq!(screen.footer.primary.label, "Installing…");
    })
    .expect("window");
}

#[gpui_kit::test]
fn uninstall_opens_the_review_and_cancel_closes_it(cx: &mut TestAppContext) {
    let f = Fixture::shaders().installed(&["blak-tessellation", "blak-parallax", "blak-frosted-glass"]);
    let (window, app) = open(cx, f);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("secondary", cx);
        window.render_frame(cx);
        assert_eq!(window.find(("notice", 0usize)).label(), Some("Uninstall Blak Shaders?"));
        window.click("secondary", cx);
        assert!(app.read(cx).screen().notices.is_empty());
    })
    .expect("window");
}
