//! The rules window's editor: what the rule shown gives its program, a card
//! for each thing with its choices side by side.
use super::list::PRIORITIES;
use super::*;
use argus_core::rules::RuleStats;
use widgets::Tone;

/// The widest the cards get.
const WIDEST: f32 = 920.;

/// One of the choices of a card.
struct Choice {
    /// What tests know it by, after the card's name.
    key: String,
    name: String,
    on: bool,
    /// Leaves the matter as the program has it.
    keeps: bool,
    then: widgets::Handler,
}

impl Choice {
    fn new(
        key: impl Into<String>,
        name: String,
        on: bool,
        then: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            name,
            on,
            keeps: false,
            then: Rc::new(then),
        }
    }

    fn keep(
        on: bool,
        then: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) -> Self {
        Self {
            keeps: true,
            ..Self::new("keep", label("settings.rules.keep"), on, then)
        }
    }
}

/// The choices between `levels`, the lowest first, and to keep what the
/// program has.
fn level_choices<T: Copy + PartialEq + 'static>(
    levels: &'static [(T, &'static str)],
    now: Option<T>,
    id: &str,
    set: fn(&mut ProcessRule, Option<T>),
) -> Vec<Choice> {
    let choose = |to: Option<T>| {
        let id = id.to_owned();
        move |this: &mut Desktop, _: &mut Window, cx: &mut Context<Desktop>| {
            this.change_rule(&id, move |rule| set(rule, to), cx)
        }
    };
    let levels = levels.iter().rev().map(|(level, key)| {
        let name = key.rsplit('.').next().unwrap_or(key);
        Choice::new(name, label(key), now == Some(*level), choose(Some(*level)))
    });
    std::iter::once(Choice::keep(now.is_none(), choose(None)))
        .chain(levels)
        .collect()
}

impl Desktop {
    pub(super) fn rule_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(rule) = self.shown_rule().cloned() else {
            return div().into_any_element();
        };
        let p = self.nav.palette;
        // Applying the rule affects running instances immediately. A
        // standard Mac account cannot raise a lowered priority again.
        let caution = Some(self.rule_remark("WarningIcon", label("actions.priority.lower.body")));
        let toggles = [true, false].map(|on| {
            let id = rule.id.clone();
            let name = label(if on { "common.on" } else { "common.off" });
            let key = if on { "on" } else { "off" };
            Choice::new(
                key,
                name,
                rule.efficiency == Some(on),
                move |this, _, cx| {
                    this.change_rule(&id, move |rule| rule.efficiency = Some(on), cx)
                },
            )
        });
        let keep = {
            let id = rule.id.clone();
            Choice::keep(rule.efficiency.is_none(), move |this, _, cx| {
                this.change_rule(&id, |rule| rule.efficiency = None, cx)
            })
        };
        let cards = [
            self.rule_card(
                "priority",
                "GaugeIcon",
                label("settings.rules.cpu"),
                level_choices(&PRIORITIES, rule.priority, &rule.id, |rule, to| {
                    rule.priority = to
                }),
                caution,
                cx,
            ),
            self.rule_card(
                "efficiency",
                "LeafIcon",
                label("common.efficiencyMode"),
                std::iter::once(keep).chain(toggles).collect(),
                None,
                cx,
            ),
        ];
        let stretch = bounce::Stretch::inside();
        let scroll = self.rules.editor_scroll.clone();
        bounce::bouncing(
            "rules-editor-bounce",
            &scroll,
            div()
                .id("rules-editor")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .pl(px(12.))
                .pr(px(24.))
                .child(
                    div()
                        .w_full()
                        .max_w(px(WIDEST))
                        .pb(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(self.rule_header(&rule, window, cx))
                        .children(cards)
                        .child(
                            div()
                                .px(px(2.))
                                .text_size(theme::font(12.))
                                .text_color(p.muted)
                                .child(label("settings.rules.note")),
                        ),
                )
                .child(
                    scrollbar::scrollbar("rules-editor-bar", &scroll, p.dark)
                        .stretch(stretch.clone()),
                ),
            &stretch,
        )
        .into_any_element()
    }

    /// The program, what its rule has done, and its switch.
    fn rule_header(
        &self,
        rule: &ProcessRule,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.nav.palette;
        let processes = self.snapshot.as_deref().map(|s| s.processes.as_slice());
        let (_, process) = logic::running(processes.unwrap_or_default(), &rule.name);
        let stats = self.held.rule_stats.get();
        let stats = stats.and_then(|stats| stats.get(&rule.id));
        let id = rule.id.clone();
        let toggle = self.toggle(
            format!("rules-toggle-{id}"),
            tr!("settings.rules.toggle", name = rule.name.as_str()),
            rule.enabled,
            false,
            move |this, on, _, cx| this.change_rule(&id, move |rule| rule.enabled = on, cx),
            window,
            cx,
        );
        let id = rule.id.clone();
        let delete = self
            .btn("rules-delete", "", Some("TrashIcon"), Tone::Ghost)
            .accessibility_label(tr!("settings.rules.deleteLabel", name = rule.name.as_str()))
            .tooltip(|window, cx| widgets::tooltip(label("settings.rules.delete"), window, cx))
            .children(self.rules_anchor("delete"))
            .on_click(cx.listener(move |this, _, _, cx| this.remove_rule(&id, cx)));
        let shared =
            crate::frontend::dialogs::broad_rule(processes.unwrap_or_default(), &rule.name).then(
                || {
                    let text = tr!("settings.rules.shared", name = rule.name.as_str());
                    self.rule_remark("InfoIcon", text)
                },
            );
        div()
            .pb(px(4.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(self.process_icon(process, 32., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(theme::font(20.))
                                    .line_height(rems(1.75))
                                    .font_weight(theme::LABEL_WEIGHT)
                                    .child(rule.name.clone()),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .child(rule_done(rule, stats.copied().unwrap_or_default())),
                            ),
                    )
                    .child(toggle)
                    .child(delete),
            )
            .children(shared)
    }

    /// A line of a card that tells of a consequence.
    fn rule_remark(&self, glyph: &str, text: String) -> AnyElement {
        let p = self.nav.palette;
        let color = if glyph == "WarningIcon" {
            p.io
        } else {
            p.accent
        };
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .text_size(theme::font(12.))
            .child(icon(glyph, color).size(px(14.)).mt(px(2.)).flex_shrink_0())
            .child(div().flex_1().min_w_0().child(text))
            .into_any_element()
    }

    /// A card: what it is about, its choices, and what goes with the one
    /// made.
    fn rule_card(
        &self,
        key: &str,
        glyph: &str,
        title: String,
        choices: Vec<Choice>,
        more: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.nav.palette;
        let choices: Vec<_> = choices
            .into_iter()
            .map(|choice| self.rule_choice(key, choice, cx))
            .collect();
        div()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(7.))
            .border_1()
            .border_color(p.stroke)
            .bg(p.layer)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(glyph, p.muted).size(px(16.)).flex_shrink_0())
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_weight(theme::LABEL_WEIGHT)
                            .child(title.clone()),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("rules-{key}")))
                    .role(Role::RadioGroup)
                    .aria_label(title)
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(choices),
            )
            .children(more)
            .into_any_element()
    }

    fn rule_choice(&self, card: &str, choice: Choice, cx: &mut Context<Self>) -> AnyElement {
        let p = self.nav.palette;
        let Choice {
            key,
            name,
            on,
            keeps,
            then,
        } = choice;
        self.btn(format!("rules-{card}-{key}"), name, None, Tone::Plain)
            // Keeping things as they are sets nothing: it stands back from
            // the choices that do.
            .when(on && keeps, |choice| {
                choice.border_color(p.stroke_strong).bg(p.hover_strong)
            })
            .when(on && !keeps, |choice| {
                choice.border_color(p.accent).bg(p.accent.opacity(0.14))
            })
            .role(Role::RadioButton)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .children(self.rules_anchor(format!("{card}-{key}")))
            .on_click(cx.listener(move |this, _, window, cx| then(this, window, cx)))
            .into_any_element()
    }
}

/// What the rule has done so far, in a line.
fn rule_done(rule: &ProcessRule, stats: RuleStats) -> String {
    if rule.priority.is_none() && rule.efficiency.is_none() {
        return label("settings.rules.summary.noAction");
    }
    if !rule.enabled {
        return label("settings.rules.summary.disabled");
    }
    let parts: Vec<_> = [
        (stats.applied, "settings.rules.summary.applied"),
        (
            stats.efficiency_only,
            "settings.rules.summary.efficiencyOnly",
        ),
        (stats.priority_only, "settings.rules.summary.priorityOnly"),
        (stats.denied, "settings.rules.summary.denied"),
        (stats.failed, "settings.rules.summary.failed"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, key)| argus_core::i18n::format(key, &[("count", &count.to_string())]))
    .collect();
    if parts.is_empty() {
        return label("settings.rules.summary.notSeen");
    }
    tr!(
        "settings.rules.summary.sentence",
        parts = parts.join(&label("settings.rules.summary.separator"))
    )
}
