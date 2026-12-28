//! A tool's window of its own beside the main one: the rules window and the
//! monitors' editor open the same way.
use super::*;

/// The secondary window owns its own frame controls. In particular a
/// Close command here must never hide or quit the main application.
pub(super) fn frame(id: &'static str, grabbed: caption::Grab) -> Stateful<Div> {
    let root = div().id(id).when(theme::mac(), |root| {
        root.child(caption::window_mover(grabbed))
    });
    #[cfg(target_os = "macos")]
    let root = root
        .on_action(|_: &crate::platform::CloseWindow, window, _| window.remove_window())
        .on_action(|_: &crate::platform::MinimizeWindow, window, _| window.minimize_window())
        .on_action(|_: &crate::platform::ZoomWindow, window, _| window.zoom_window());
    root
}

/// What tells one tool's window from another as it opens.
pub(in crate::frontend) struct ToolWindow {
    /// Its size at first and the least it can be made, at an interface scale
    /// of 100 %.
    pub size: Size<f32>,
    pub least: Size<f32>,
    /// Over the main window; otherwise in the middle of the primary screen,
    /// as the main one hidden in the tray is nowhere to open beside.
    pub beside: bool,
    /// What the log calls a window that could not be made.
    pub creation: &'static str,
}

/// Bounds of `wanted` around `middle`, moved onto `screen`.
fn on_screen(
    wanted: Size<Pixels>,
    middle: Point<Pixels>,
    screen: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let mut bounds = Bounds::centered_at(middle, wanted);
    if let Some(screen) = screen {
        let last = screen.bottom_right() - point(bounds.size.width, bounds.size.height);
        bounds.origin = bounds.origin.min(&last).max(&screen.origin);
    }
    bounds
}

impl Desktop {
    /// Deliver a command's response to the main window even after closing
    /// the tool that sent it.
    pub(in crate::frontend) fn in_main(
        &self,
        act: impl FnOnce(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let main = self.main_window;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                let _ = owner.update(cx, |this, cx| act(this, window, cx));
            });
        });
    }

    /// Opens `tool`'s window. `opening` is where the desktop notes that it is
    /// on its way; `view` makes its view, and `opened` takes it up before the
    /// first frame.
    pub(in crate::frontend) fn open_tool_window<V: Render>(
        &mut self,
        tool: ToolWindow,
        opening: impl Fn(&mut Desktop) -> &mut bool + 'static,
        view: impl FnOnce(WeakEntity<Desktop>, FocusHandle) -> V + 'static,
        opened: impl FnOnce(&mut Desktop, &Entity<V>, &mut Window, &mut Context<Desktop>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let scale = self.nav.ui_scale as f32 / 100.;
        let screen = tool
            .beside
            .then(|| window.display(cx))
            .flatten()
            .or_else(|| cx.primary_display())
            .map(|display| display.visible_bounds());
        let within = |wanted: Size<f32>| {
            let wanted = size(px(wanted.width * scale), px(wanted.height * scale));
            screen.map_or(wanted, |screen| wanted.min(&screen.size))
        };
        let middle = match screen {
            Some(screen) if !tool.beside => screen.center(),
            _ => window.bounds().center(),
        };
        let bounds = on_screen(within(tool.size), middle, screen);
        // A test instance's windows stay beneath the desktop's.
        let test = self.options.test;
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus: !test,
            show: !test,
            app_id: Some(self.options.identifier.clone()),
            window_min_size: Some(within(tool.least)),
            window_background: if crate::platform::supports_backdrop() {
                WindowBackgroundAppearance::MicaBackdrop
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..TitleBar::window_options()
        };
        if theme::mac()
            && let Some(titlebar) = options.titlebar.as_mut()
        {
            titlebar.traffic_light_position = Some(point(px(13.), px(13.)));
        }
        let owner = cx.weak_entity();
        let made = gpui_kit::open_window(options, cx, move |window, cx| {
            let view = cx.new(|cx| {
                let focus = cx.focus_handle();
                // Removing a focused text field (e.g. leaving Add Program)
                // must not route the next window command to the main view.
                let fallback = focus.clone();
                cx.on_focus_lost(window, move |_, window, cx| fallback.focus(window, cx))
                    .detach();
                view(owner.clone(), focus)
            });
            let _ = owner.update(cx, |this, cx| opened(this, &view, window, cx));
            if test {
                window.bounds_changed(cx);
                window.refresh();
            }
            view
        });
        *opening(self) = true;
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, _| {
                *opening(this) = false;
                if let Err(error) = made {
                    argus_core::diagnostics::warn(
                        tool.creation,
                        argus_core::diagnostics::error_chain(error.as_ref()),
                    );
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::on_screen;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn a_window_over_one_at_the_edge_stays_on_the_screen() {
        let screen = Bounds::new(point(px(-1920.), px(0.)), size(px(1920.), px(1040.)));
        let wanted = size(px(980.), px(700.));
        let middle = screen.center();
        assert_eq!(on_screen(wanted, middle, Some(screen)).center(), middle);
        let corner = on_screen(wanted, screen.bottom_right(), Some(screen));
        assert_eq!(corner.bottom_right(), screen.bottom_right());
        let corner = on_screen(wanted, screen.origin, Some(screen));
        assert_eq!(corner.origin, screen.origin);
        // No screen known: around the main window all the same.
        assert_eq!(
            on_screen(wanted, screen.origin, None).center(),
            screen.origin
        );
    }
}
