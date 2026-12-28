//! The window of programs that get a priority or efficiency mode as they start.
//!
//! It lists the rules (`list`), edits the one shown (`editor`) and offers the
//! programs to make one for (`programs`). The window draws what the desktop
//! holds and is told of every sample; its commands go out with the main
//! window (`in_main`), which is there to take their answers however soon this
//! one closes.
use super::tool_window::ToolWindow;
use super::*;
use crate::frontend::backend::settings_edit::{self, SettingsEdit};
use argus_core::rules::ProcessRule;
use argus_view_logic::rules as logic;
use gpui_kit::component::ActiveTheme as _;

mod editor;
mod list;
mod programs;

/// The window's size at first, and the least it can be made.
const SIZE: Size<f32> = Size {
    width: 980.,
    height: 560.,
};
const LEAST: Size<f32> = Size {
    width: 720.,
    height: 460.,
};
/// How long a rule just deleted can be brought back.
const UNDO_FOR: Duration = Duration::from_secs(8);
/// How often what the rules have done is read.
const POLL: Duration = Duration::from_secs(1);

/// What to show as the window opens or comes to the front.
pub(in crate::frontend) enum Show {
    /// The rules as they were last shown.
    Rules,
    /// A rule, by its id.
    Rule(String),
}

/// The window, while it is open.
struct Open {
    handle: AnyWindowHandle,
    view: WeakEntity<RulesWindow>,
    /// The box that narrows the list of rules.
    filter: Entity<InputState>,
    /// The box that names the program to add.
    program: Entity<InputState>,
}

/// A rule just deleted, and where it was.
struct Removed {
    rule: ProcessRule,
    at: usize,
    when: Instant,
}

/// The rules window and what it shows.
#[derive(Default)]
pub(in crate::frontend) struct Rules {
    open: Option<Open>,
    grabbed: caption::Grab,
    opening: bool,
    /// The rule shown, by its id.
    shown: Option<String>,
    /// Whether the programs to add are shown in its place.
    adding: bool,
    /// The program picked with the arrow keys, by its name.
    picked: Option<String>,
    removed: Option<Removed>,
    /// Why the rules could not be saved.
    error: Option<String>,
    polled: Option<Instant>,
    list_scroll: ScrollHandle,
    editor_scroll: ScrollHandle,
    programs_scroll: UniformListScrollHandle,
}

impl Rules {
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.open.as_ref().map(|open| open.handle)
    }

    /// A text box of the window by the name tests know it by.
    pub fn text_box(&self, name: &str) -> Option<Entity<InputState>> {
        let open = self.open.as_ref()?;
        match name {
            "ruleFilter" => Some(open.filter.clone()),
            "ruleProgram" => Some(open.program.clone()),
            _ => None,
        }
    }
}

/// The window's view: it draws the desktop's rules.
pub(in crate::frontend) struct RulesWindow {
    desktop: WeakEntity<Desktop>,
    focus: FocusHandle,
}

impl Render for RulesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        self.desktop
            .update(cx, |desktop, cx| desktop.rules_view(&focus, window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

/// A rule for the program `name` that asks for nothing yet.
pub(in crate::frontend) fn new_rule(name: impl Into<String>) -> ProcessRule {
    ProcessRule {
        id: format!(
            "native-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ),
        name: name.into(),
        enabled: true,
        priority: None,
        efficiency: None,
    }
}

impl Desktop {
    /// Opens the rules window, or brings it to the front.
    pub(in crate::frontend) fn open_rules(
        &mut self,
        show: Show,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Show::Rule(id) = show {
            self.show_rule(id, cx);
        }
        if let Some(handle) = self.rules.window() {
            // A test instance's windows stay beneath the desktop's.
            if !self.options.test {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
            self.notify_rules(cx);
            return;
        }
        if self.rules.opening {
            return;
        }
        self.open_tool_window(
            ToolWindow {
                size: SIZE,
                least: LEAST,
                beside: true,
                creation: "rules window creation",
            },
            |this| &mut this.rules.opening,
            |desktop, focus| RulesWindow { desktop, focus },
            Self::rules_opened,
            window,
            cx,
        );
    }

    /// Takes up the window before its first frame.
    fn rules_opened(
        &mut self,
        view: &Entity<RulesWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter = cx.new(|cx| InputState::new(window, cx));
        let program = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&filter, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.notify_rules(cx);
            }
        })
        .detach();
        cx.subscribe_in(&program, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.rules.picked = None;
                this.rules
                    .programs_scroll
                    .scroll_to_item(0, ScrollStrategy::Top);
                this.notify_rules(cx);
            }
            InputEvent::PressEnter { .. } => this.add_picked_program(window, cx),
            _ => {}
        })
        .detach();
        cx.observe_release(view, |this, _, cx| this.rules_closed(cx))
            .detach();
        self.rules.open = Some(Open {
            handle: window.window_handle(),
            view: view.downgrade(),
            filter,
            program,
        });
        self.rules.polled = None;
        self.style_rules(window, cx);
        if self.adding_rule() {
            self.add_program(window, cx);
        } else {
            view.read(cx).focus.clone().focus(window, cx);
        }
    }

    /// Settings changes already went to the main window.
    fn rules_closed(&mut self, cx: &mut Context<Self>) {
        self.rules = Rules::default();
        cx.notify();
    }

    /// Gives the window the scale, the title and the frame of the main one.
    fn style_rules(&self, window: &mut Window, cx: &mut Context<Self>) {
        appearance::apply_scale(self.nav.ui_scale, window, cx);
        window.set_window_title(&label("settings.rules.window"));
        window.refresh();
    }

    /// The theme, the language or the scale changed.
    pub(in crate::frontend) fn restyle_rules(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.rules.window() else {
            return;
        };
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = owner.update(cx, |this, cx| this.style_rules(window, cx));
            });
        });
    }

    /// Draws the window again, and nothing of the main one.
    pub(in crate::frontend) fn notify_rules(&self, cx: &mut Context<Self>) {
        if let Some(open) = &self.rules.open {
            let _ = open.view.update(cx, |_, cx| cx.notify());
        }
    }

    /// Follows the main window and the clock: what the rules have done, and
    /// how long the last one deleted can be brought back.
    pub(in crate::frontend) fn tick_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = self.rules.window() else {
            return;
        };
        // Hidden in the tray, Argus leaves no window behind; the rules stay
        // open over a window that is only minimized.
        let main = self.host.get_window("main");
        if !self.options.test && main.is_some_and(|main| !main.is_visible().unwrap_or(true)) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
            return;
        }
        if self.options.fixture.is_none() && self.rules.polled.is_none_or(|at| at.elapsed() >= POLL)
        {
            self.rules.polled = Some(Instant::now());
            self.request(
                crate::app_command::AppCommand::RuleStats,
                Some(Answer::RuleStats),
                crate::app_command::RequestMeta::default(),
                window,
                cx,
            );
        }
        let removed = self.rules.removed.as_ref();
        if removed.is_some_and(|removed| removed.when.elapsed() >= UNDO_FOR) {
            self.rules.removed = None;
            self.notify_rules(cx);
        }
    }

    /// The rules could not be saved: the window shows them as they are.
    pub(in crate::frontend) fn rules_refused(&mut self, error: String, cx: &mut Context<Self>) {
        self.rules.error = Some(error);
        self.rules.removed = None;
        self.notify_rules(cx);
    }

    // ---- Rules ------------------------------------------------------------

    /// Shows the rule `id`.
    pub(in crate::frontend) fn show_rule(&mut self, id: String, cx: &mut Context<Self>) {
        self.rules.adding = false;
        if self.rules.shown.as_ref() != Some(&id) {
            self.rules.shown = Some(id);
            self.rules.editor_scroll.set_offset(Point::default());
        }
        self.notify_rules(cx);
    }

    /// Whether the programs to add are shown: asked for, or there being no
    /// rule to show, nor one on its way.
    fn adding_rule(&self) -> bool {
        let coming = self.rules.shown.is_some() && self.awaits(&Answer::Settings);
        self.rules.adding || (self.held.settings.rules.is_empty() && !coming)
    }

    /// The rule shown: the first where the one asked for is gone.
    fn shown_rule(&self) -> Option<&ProcessRule> {
        let rules = &self.held.settings.rules;
        let asked = self.rules.shown.as_ref();
        let found = rules.iter().find(|rule| Some(&rule.id) == asked);
        // One just made shows once it is saved.
        found.or_else(|| {
            let awaited = asked.is_some() && self.awaits(&Answer::Settings);
            rules.first().filter(|_| !awaited)
        })
    }

    fn edit_rules(&mut self, edit: SettingsEdit, cx: &mut Context<Self>) {
        self.rules.error = None;
        self.in_main(
            move |this, window, cx| this.edit_settings(edit, window, cx),
            cx,
        );
    }

    /// Adds `rule` and shows it, or the one its program has already.
    pub(in crate::frontend) fn add_rule(&mut self, rule: ProcessRule, cx: &mut Context<Self>) {
        self.show_rule(rule.id.clone(), cx);
        self.edit_rules(settings_edit::add_rule(rule), cx);
    }

    /// Saves the rules with `change` made to the rule `id`.
    fn change_rule(
        &mut self,
        id: &str,
        change: impl Fn(&mut ProcessRule) + 'static,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        let edit = settings_edit::rules(move |rules| {
            for rule in rules.iter_mut().filter(|rule| rule.id == id) {
                change(rule);
            }
        });
        self.edit_rules(edit, cx);
    }

    /// Deletes the rule `id`, which can be brought back for a while, and
    /// shows the one after it.
    fn remove_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let rules = &self.held.settings.rules;
        let Some(at) = rules.iter().position(|rule| rule.id == id) else {
            return;
        };
        let next = rules.get(at + 1).or_else(|| rules.get(at.checked_sub(1)?));
        let next = next.map(|rule| rule.id.clone());
        let rule = rules[at].clone();
        self.rules.removed = Some(Removed {
            rule,
            at,
            when: Instant::now(),
        });
        if let Some(next) = next {
            self.show_rule(next, cx);
        }
        let id = id.to_owned();
        let edit = settings_edit::rules(move |rules| rules.retain(|rule| rule.id != id));
        self.edit_rules(edit, cx);
        self.notify_rules(cx);
    }

    /// Brings the rule last deleted back to its place.
    fn restore_rule(&mut self, cx: &mut Context<Self>) {
        let Some(Removed { rule, at, .. }) = self.rules.removed.take() else {
            return;
        };
        self.show_rule(rule.id.clone(), cx);
        let edit = settings_edit::rules(move |rules| {
            // Unless its program was given another meanwhile.
            if settings_edit::rule_for(rules, &rule.name).is_none() {
                rules.insert(at.min(rules.len()), rule);
            }
        });
        self.edit_rules(edit, cx);
    }

    // ---- View -------------------------------------------------------------

    fn rules_view(
        &mut self,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.nav.palette;
        let adding = self.adding_rule();
        let list = self.rule_list(window, cx);
        let shown = if adding {
            self.rule_programs(window, cx)
        } else {
            self.rule_editor(window, cx)
        };
        let root = super::tool_window::frame("rules-window", self.rules.grabbed.clone());
        #[cfg(target_os = "macos")]
        let root = root.key_context("ProcessRules").on_action(cx.listener(
            |this, _: &crate::platform::NewProcessRule, window, cx| {
                this.add_program(window, cx);
            },
        ));
        root.size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.ink)
            .font_family(cx.theme().font_family.clone())
            .text_size(theme::font(13.))
            .line_height(theme::line_height())
            .track_focus(focus)
            .on_key_down(cx.listener(Self::rules_key))
            .child(self.rules_title(window))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(list)
                    .child(div().flex_1().min_w_0().h_full().child(shown)),
            )
            .into_any_element()
    }

    /// The window's title and its buttons.
    fn rules_title(&self, window: &Window) -> impl IntoElement {
        let p = self.nav.palette;
        let title = div()
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(caption::leading_inset(window)))
            .pr(px(16.))
            .window_control_area(WindowControlArea::Drag)
            .child(icon("RulesIcon", p.accent).size(px(16.)).flex_shrink_0())
            .child(
                div()
                    .truncate()
                    .text_size(theme::font(12.))
                    .child(label("settings.rules.window")),
            );
        div()
            .id("rules-title")
            .h(px(40.))
            .flex_shrink_0()
            .flex()
            .child(title)
    }

    fn rules_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let control = event.keystroke.modifiers == Modifiers::control();
        match event.keystroke.key.as_str() {
            "escape" if self.rules.adding => {
                self.rules.adding = false;
                self.notify_rules(cx);
            }
            "n" if !theme::mac() && control => self.add_program(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Where tests take hold of a control of the window.
    fn rules_anchor(&self, name: impl std::fmt::Display) -> Option<AnyElement> {
        self.options.test.then(|| {
            layout::anchor_probe(format!("rules-{name}"), self.nav.anchors.clone())
                .into_any_element()
        })
    }

    /// The window as tests check it.
    pub(in crate::frontend) fn rules_state(&self) -> Value {
        json!({
            "open": self.rules.open.is_some(),
            "adding": self.adding_rule(),
            "shown": self.shown_rule().map(|rule| rule.name.as_str()),
            "removed": self.rules.removed.as_ref().map(|removed| removed.rule.name.as_str()),
        })
    }
}
