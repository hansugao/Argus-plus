//! Memory performance view and physical/compressed composition breakdown.
use super::super::super::units::{ByteUnit, ByteUnitExt, GIGA, MEGA};
use super::super::super::*;
use super::{MAIN_MIN, gb, gb_symbol, missing};
use crate::frontend::widgets::{ButtonExt, Tone};
use charts::{ChartHeight, Line, Look, MetricFormat, Scale};

/// Memory parts that do not overlap; standby and the rest are unknown without the page lists.
fn memory_composition(
    sys: &argus_core::SystemStats,
) -> (f64, Option<f64>, Option<f64>, Option<f64>) {
    let total = (sys.mem_total as f64).max(0.);
    let Some(lists) = sys.memory_lists.as_ref() else {
        return ((sys.mem_used as f64).clamp(0., total), None, None, None);
    };
    let free = (lists.free as f64).clamp(0., total);
    let standby = (lists.standby as f64).clamp(0., total - free);
    let modified = (lists.modified as f64).clamp(0., total - free - standby);
    (
        total - free - standby - modified,
        Some(modified),
        Some(standby),
        Some(free),
    )
}

impl Desktop {
    fn save_auto_cleanup(
        &mut self,
        config: argus_app::memory_cleanup::AutoCleanup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            crate::app_command::AppCommand::SetMemoryCleanup { config },
            Some("settings"),
            crate::app_command::RequestMeta::default(),
            window,
            cx,
        );
    }

    fn memory_cleanup_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let anchors = self.nav.anchors.clone();
        self.btn(
            "memory-cleanup-open",
            label("performance.cleanup.title"),
            None,
            Tone::Plain,
        )
        .relative()
        .when(self.options.test, |b| {
            b.child(
                canvas(
                    move |bounds, _, _| {
                        anchors
                            .borrow_mut()
                            .insert("memory-cleanup-open".into(), bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
        })
        .tooltip(|window, cx| widgets::tooltip(label("performance.cleanup.hint"), window, cx))
        .on_click(cx.listener(|this, _, _, cx| {
            let open = this
                .data
                .get("memoryCleanupOpen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            this.data.insert("memoryCleanupOpen".into(), json!(!open));
            cx.notify();
        }))
        .into_any_element()
    }
    fn ask_memory_cleanup(
        &mut self,
        operation: argus_core::memory_cleanup::CleanupOperation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(
            label("performance.cleanup.title"),
            format!(
                "{}\n\n{}\n\n{}",
                label(match operation {
                    argus_core::memory_cleanup::CleanupOperation::LowPriorityStandby =>
                        "performance.cleanup.cacheHelp",
                    _ => "performance.cleanup.appsHelp",
                }),
                if operation == argus_core::memory_cleanup::CleanupOperation::Both {
                    label("performance.cleanup.cacheHelp")
                } else {
                    String::new()
                },
                label("performance.cleanup.warning")
            ),
            label("performance.cleanup.title"),
            true,
            move |this, window, cx| {
                this.data.remove("memoryCleanup");
                this.request(
                    crate::app_command::AppCommand::MemoryCleanup { operation },
                    Some("memoryCleanup"),
                    crate::app_command::RequestMeta::default(),
                    window,
                    cx,
                );
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn memory_cleanup_controls(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use argus_core::memory_cleanup::{CleanupOperation, CleanupReport, CleanupStatus};
        let busy = self
            .pending
            .values()
            .any(|p| p.cache.as_deref() == Some("memoryCleanup"));
        let mut controls = div()
            .flex_shrink_0()
            .mb(px(18.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(theme::font(12.));
        let config = serde_json::from_value::<argus_app::memory_cleanup::AutoCleanup>(
            self.data["settings"]["memoryCleanup"].clone(),
        )
        .unwrap_or_default();
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .children(
                [(config.operation, "performance.cleanup.run", "cleanup-run")]
                    .into_iter()
                    .map(|(operation, key, id)| {
                        let anchors = self.nav.anchors.clone();
                        self.btn(id, label(key), None, Tone::Plain)
                            .tooltip(move |window, cx| {
                                widgets::tooltip(
                                    match operation {
                                        CleanupOperation::Both => format!(
                                            "{}\n\n{}",
                                            label("performance.cleanup.appsHelp"),
                                            label("performance.cleanup.cacheHelp")
                                        ),
                                        CleanupOperation::LowPriorityStandby => {
                                            label("performance.cleanup.cacheHelp")
                                        }
                                        CleanupOperation::WorkingSets => {
                                            label("performance.cleanup.appsHelp")
                                        }
                                    },
                                    window,
                                    cx,
                                )
                            })
                            .relative()
                            .when(self.options.test, |button| {
                                button.child(
                                    canvas(
                                        move |bounds, _, _| {
                                            anchors.borrow_mut().insert(id.into(), bounds);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                            })
                            .inert(busy || !self.privileged())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.ask_memory_cleanup(operation, window, cx)
                            }))
                            .into_any_element()
                    }),
            );
        let config = serde_json::from_value::<argus_app::memory_cleanup::AutoCleanup>(
            self.data["settings"]["memoryCleanup"].clone(),
        )
        .unwrap_or_default();
        let saving = self
            .pending
            .values()
            .any(|p| p.cache.as_deref() == Some("settings"));
        let methods = [
            CleanupOperation::WorkingSets,
            CleanupOperation::LowPriorityStandby,
            CleanupOperation::Both,
        ];
        let method = self.select(
            "cleanup-method",
            label("performance.cleanup.method"),
            [
                "performance.cleanup.working",
                "performance.cleanup.low",
                "performance.cleanup.both",
            ]
            .iter()
            .map(|key| label(key))
            .collect(),
            methods
                .iter()
                .position(|operation| *operation == config.operation),
            busy || saving,
            move |this, index, window, cx| {
                this.save_auto_cleanup(
                    argus_app::memory_cleanup::AutoCleanup {
                        operation: methods[index],
                        ..config
                    },
                    window,
                    cx,
                )
            },
            cx,
        );
        controls = controls.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(label("performance.cleanup.methodLabel"))
                .child(method)
                .child(buttons),
        );
        let elevated = boolean(&self.data["info"], "elevated");
        let permission_key = if elevated {
            "performance.cleanup.permissionAdmin"
        } else if boolean(&self.data["privilege"], "incompatible") {
            "settings.privilege.incompatible"
        } else if self.privileged() {
            "performance.cleanup.permissionService"
        } else {
            "performance.cleanup.permissionMissing"
        };
        controls = controls.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(label(permission_key))
                .when(!self.privileged(), |d| {
                    d.child(
                        self.btn(
                            "cleanup-permissions",
                            label("performance.cleanup.permissions"),
                            None,
                            Tone::Plain,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_settings_section("privilege", window, cx)
                        })),
                    )
                }),
        );
        let toggle = self.toggle(
            "auto-memory-cleanup",
            label("performance.cleanup.auto"),
            config.enabled,
            saving || (!config.enabled && !self.privileged()),
            move |this, enabled, window, cx| {
                let next = argus_app::memory_cleanup::AutoCleanup { enabled, ..config };
                if enabled {
                    this.ask(
                        label("performance.cleanup.auto"),
                        label("performance.cleanup.autoHelp"),
                        label("performance.cleanup.auto"),
                        true,
                        move |this, window, cx| this.save_auto_cleanup(next, window, cx),
                        window,
                        cx,
                    );
                } else {
                    this.save_auto_cleanup(next, window, cx);
                }
            },
            window,
            cx,
        );
        let thresholds: Vec<u8> = (50..=99).collect();
        let threshold = self.select(
            "cleanup-threshold",
            label("performance.cleanup.threshold"),
            thresholds.iter().map(|n| format!("{n}%")).collect(),
            thresholds.iter().position(|n| *n == config.threshold),
            saving,
            move |this, index, window, cx| {
                this.save_auto_cleanup(
                    argus_app::memory_cleanup::AutoCleanup {
                        threshold: 50 + index as u8,
                        ..config
                    },
                    window,
                    cx,
                )
            },
            cx,
        );
        const MINUTES: [u32; 6] = [1, 2, 5, 10, 30, 60];
        let interval = self.select(
            "cleanup-interval",
            label("performance.cleanup.interval"),
            MINUTES
                .iter()
                .map(|n| tr!("performance.cleanup.minutes", count = *n))
                .collect(),
            MINUTES
                .iter()
                .position(|n| *n * 60 == config.cooldown_seconds),
            saving,
            move |this, index, window, cx| {
                this.save_auto_cleanup(
                    argus_app::memory_cleanup::AutoCleanup {
                        cooldown_seconds: MINUTES[index] * 60,
                        ..config
                    },
                    window,
                    cx,
                )
            },
            cx,
        );
        controls = controls
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(label("performance.cleanup.whenUsage"))
                            .child(threshold),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(label("performance.cleanup.andInterval"))
                            .child(interval),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(label("performance.cleanup.thenAuto"))
                            .child(toggle),
                    ),
            )
            .child(
                div().min_w_0().text_color(self.nav.palette.muted).child(
                    div()
                        .id("cleanup-auto-help")
                        .child(label("performance.cleanup.brief"))
                        .tooltip(|window, cx| {
                            widgets::tooltip(
                                format!(
                                    "{}\n\n{}",
                                    label("performance.cleanup.autoHelp"),
                                    label("performance.cleanup.note")
                                ),
                                window,
                                cx,
                            )
                        }),
                ),
            );
        if busy {
            controls = controls.child(label("performance.cleanup.busy"));
        }
        if let Some(report) = self
            .data
            .get("memoryCleanup")
            .and_then(|v| serde_json::from_value::<CleanupReport>(v.clone()).ok())
        {
            let key = match report.status {
                CleanupStatus::Succeeded => "performance.cleanup.succeeded",
                CleanupStatus::Busy => "performance.cleanup.busy",
                CleanupStatus::Cooldown => "performance.cleanup.cooldown",
                _ => "performance.cleanup.failed",
            };
            let code = match report.status {
                CleanupStatus::Win32Failure(code) => format!(" (Win32 {code})"),
                CleanupStatus::NativeFailure(code) => format!(" (NTSTATUS 0x{:08X})", code as u32),
                _ => String::new(),
            };
            let operation = label(match report.operation {
                CleanupOperation::LowPriorityStandby => "performance.cleanup.low",
                CleanupOperation::WorkingSets => "performance.cleanup.working",
                CleanupOperation::Both => "performance.cleanup.both",
            });
            controls = controls.child(format!(
                "{operation} · {}{code} · {}",
                label(key),
                tr!("performance.cleanup.duration", ms = report.elapsed_ms)
            ));
            for step in &report.steps {
                controls = controls.child(format!(
                    "{} · {}",
                    label(match step.operation {
                        CleanupOperation::WorkingSets => "performance.cleanup.working",
                        CleanupOperation::LowPriorityStandby => "performance.cleanup.low",
                        CleanupOperation::Both => "performance.cleanup.both",
                    }),
                    match &step.status {
                        CleanupStatus::Succeeded => label("performance.cleanup.succeeded"),
                        CleanupStatus::NativeFailure(code) => format!(
                            "{} (NTSTATUS 0x{:08X})",
                            label("performance.cleanup.failed"),
                            *code as u32
                        ),
                        CleanupStatus::Win32Failure(code) =>
                            format!("{} (Win32 {code})", label("performance.cleanup.failed")),
                        _ => label("performance.cleanup.failed"),
                    }
                ));
            }
            if let (Some(before), Some(after)) = (report.before, report.after) {
                let mut observations = div().flex().flex_wrap().gap_x(px(18.)).gap_y(px(4.));
                for (key, before, after) in [
                    (
                        "performance.memory.available",
                        Some(before.available_bytes),
                        Some(after.available_bytes),
                    ),
                    (
                        "performance.memory.committed",
                        Some(before.commit_bytes),
                        Some(after.commit_bytes),
                    ),
                    (
                        "performance.memory.legendStandby",
                        before.standby_bytes,
                        after.standby_bytes,
                    ),
                    (
                        "performance.memory.legendFree",
                        before.free_bytes,
                        after.free_bytes,
                    ),
                ] {
                    let value =
                        |v: Option<u64>| v.map(|v| theme::memory(v as f64)).unwrap_or_else(missing);
                    let name = match key {
                        "performance.memory.legendStandby" => {
                            tr!("performance.memory.legendStandby", value = "")
                        }
                        "performance.memory.legendFree" => {
                            tr!("performance.memory.legendFree", value = "")
                        }
                        _ => label(key),
                    };
                    observations = observations.child(div().whitespace_nowrap().child(format!(
                        "{name} {} → {}",
                        value(before),
                        value(after)
                    )));
                }
                controls = controls.child(observations);
            }
        }
        controls.into_any_element()
    }

    pub(super) fn memory_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = self.nav.palette;
        let Some(snapshot) = self.snapshot.as_deref() else {
            return Vec::new();
        };
        let sys = &snapshot.system;
        let memory = &snapshot.hardware.memory;
        let total = sys.mem_total as f64;
        let installed = memory.installed as f64;
        let model = format!(
            "{}{}",
            ByteUnit::current().figure(if installed > 0. { installed } else { total }, GIGA, 0),
            memory
                .kind
                .as_deref()
                .map(|kind| format!(" {kind}"))
                .unwrap_or_default()
        );
        let (used, modified, standby, free) = memory_composition(sys);
        let compression = sys
            .memory_compression
            .as_ref()
            .map(|c| (c.resident as f64, c.stored as f64));
        // Compressed memory is part of the memory in use: the in-use fill in
        // stripes, at its end next to the modified part. The pattern is laid
        // out in device pixels.
        let stripe = 2. * window.scale_factor();
        let hatch = gpui_kit::gpui::pattern_slash(p.memory.opacity(0.55), stripe, stripe * 1.5);
        let squeezed = compression.map_or(0., |(resident, _)| resident.clamp(0., used));
        let fraction = |bytes: f64| (bytes / total.max(1.)).clamp(0., 1.) as f32;
        let segment = |start: f64, length: f64, fill: gpui_kit::gpui::Background| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(fraction(start)))
                .w(relative(fraction(length)))
                .bg(fill)
        };
        let reading = |bytes: Option<f64>| bytes.map(theme::memory).unwrap_or_else(missing);
        let bar = div()
            .relative()
            .flex_shrink_0()
            .h(px(28.))
            .mt(px(14.))
            .overflow_hidden()
            .border_1()
            .border_color(p.memory.opacity(0.45))
            .rounded(px(4.))
            .child(segment(0., used - squeezed, p.memory.opacity(0.55).into()))
            .when(squeezed > 0., |d| {
                d.child(segment(used - squeezed, squeezed, hatch))
            })
            .child(segment(
                used,
                modified.unwrap_or(0.),
                p.memory.opacity(0.9).into(),
            ))
            .child(segment(
                used + modified.unwrap_or(0.),
                standby.unwrap_or(0.),
                p.memory.opacity(0.2).into(),
            ));
        let legend_item =
            |id: &'static str, swatch: Div, description: &'static str, text: String| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        swatch
                            .id(id)
                            .size(px(10.))
                            .rounded(px(2.))
                            .flex_shrink_0()
                            .tooltip(move |window, cx| {
                                widgets::tooltip(label(description), window, cx)
                            }),
                    )
                    .child(text)
            };
        let legend = div()
            .flex()
            .flex_wrap()
            .flex_shrink_0()
            .gap_x(px(18.))
            .mt(px(6.))
            .text_size(theme::font(12.))
            .text_color(p.muted)
            .child(legend_item(
                "memory-legend-used",
                div().bg(p.memory.opacity(0.55)),
                "performance.memory.inUseDescription",
                tr!(
                    "performance.memory.legendInUse",
                    value = theme::memory(used)
                ),
            ))
            .when_some(compression, |d, (resident, _)| {
                d.child(legend_item(
                    "memory-legend-compressed",
                    div().bg(hatch),
                    "performance.memory.compressedDescription",
                    tr!(
                        "performance.memory.legendCompressed",
                        value = theme::memory(resident)
                    ),
                ))
            })
            .child(legend_item(
                "memory-legend-modified",
                div().bg(p.memory.opacity(0.9)),
                "performance.memory.modifiedDescription",
                tr!(
                    "performance.memory.legendModified",
                    value = reading(modified)
                ),
            ))
            .child(legend_item(
                "memory-legend-standby",
                div().bg(p.memory.opacity(0.2)),
                "performance.memory.standbyDescription",
                tr!("performance.memory.legendStandby", value = reading(standby)),
            ))
            .child(legend_item(
                "memory-legend-free",
                div().border_1().border_color(p.stroke_strong),
                "performance.memory.freeDescription",
                tr!("performance.memory.legendFree", value = reading(free)),
            ));
        let units = ByteUnit::current();
        let gb_stat =
            |key: &str, bytes: f64| self.stat(label(key), gb(bytes), Some(gb_symbol()), None, cx);
        let in_use = if let Some((resident, stored)) = compression {
            // "39.5 GB (3.4 GB)", as Task Manager's "In use (Compressed)".
            let unit = |unit: String| {
                div()
                    .ml(px(2.))
                    .text_size(theme::font(13.))
                    .text_color(p.muted)
                    .child(unit)
            };
            let (part, part_unit) = if resident >= units.multiple(GIGA) {
                (gb(resident), units.symbol(GIGA))
            } else {
                (
                    format!("{}", (resident / units.multiple(MEGA)).round()),
                    units.symbol(MEGA),
                )
            };
            let value = div()
                .flex()
                .items_baseline()
                .child(gb(used))
                .child(unit(gb_symbol()))
                .child(div().ml(px(6.)).child(format!("({part}")))
                .child(unit(part_unit.into()))
                .child(")")
                .into_any_element();
            let hint = [
                tr!(
                    "performance.memory.legendInUse",
                    value = theme::memory(used)
                ),
                label("performance.memory.inUseDescription"),
                String::new(),
                tr!(
                    "performance.memory.legendCompressed",
                    value = theme::memory(resident)
                ),
                tr!(
                    "performance.memory.compressedSaving",
                    stored = theme::memory(stored),
                    saved = theme::memory((stored - resident).max(0.))
                ),
            ]
            .join("\n");
            self.hinted(
                "memory-stat-in-use",
                Some(hint),
                self.stat_element(label("performance.memory.inUseCompressed"), value, None, cx),
            )
        } else {
            gb_stat("performance.memory.inUse", used)
        };
        let stats = vec![
            in_use,
            gb_stat("performance.memory.available", sys.mem_available as f64),
            self.stat(
                label("performance.memory.committed"),
                format!(
                    "{} / {}",
                    gb(sys.commit_used as f64),
                    gb(sys.commit_limit as f64)
                ),
                Some(gb_symbol()),
                None,
                cx,
            ),
            gb_stat("performance.memory.cached", sys.cached as f64),
            self.stat_parts(
                label("performance.memory.pagedPool"),
                theme::memory(sys.kernel_paged as f64),
                cx,
            ),
            self.stat_parts(
                label("performance.memory.nonPagedPool"),
                theme::memory(sys.kernel_nonpaged as f64),
                cx,
            ),
        ];
        let plain = |value: String| div().child(value).into_any_element();
        let reserved = (installed - total).max(0.);
        let form_factor = memory.form_factor.as_deref();
        let mut rows = vec![
            (
                label("performance.memory.speed"),
                plain(
                    memory
                        .speed
                        .map(f64::from)
                        .filter(|v| *v > 0.)
                        .map(|v| format!("{v} MT/s"))
                        .unwrap_or_else(missing),
                ),
            ),
            (
                label("performance.memory.slotsUsed"),
                plain(if memory.slots_total > 0 {
                    format!("{} / {}", memory.slots_used, memory.slots_total)
                } else {
                    missing()
                }),
            ),
            (
                label("performance.memory.formFactor"),
                plain(match form_factor {
                    Some("onboard") => label("performance.memory.onboard"),
                    Some(value) => value.into(),
                    None => missing(),
                }),
            ),
            (
                label("performance.memory.type"),
                plain(memory.kind.clone().unwrap_or_else(missing)),
            ),
        ];
        if reserved > 0. {
            rows.push((
                label("performance.memory.reserved"),
                plain(units.figure(reserved, MEGA, 0)),
            ));
        }
        vec![
            self.perf_head(
                label("common.resource.memory"),
                Some(model),
                Some(self.memory_cleanup_button(cx)),
                cx,
            ),
            div()
                .when(
                    argus_core::memory_cleanup::commit_pressure(sys.commit_used, sys.commit_limit),
                    |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .mb(px(12.))
                                .text_size(theme::font(12.))
                                .text_color(p.danger)
                                .child(label("performance.cleanup.commitPressure")),
                        )
                    },
                )
                .into_any_element(),
            div()
                .when(
                    self.data
                        .get("memoryCleanupOpen")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    |d| d.child(self.memory_cleanup_controls(window, cx)),
                )
                .into_any_element(),
            self.chart_view(
                "memory-usage",
                &[Line::new("system.memUsed", p.memory)],
                Some(Scale::Fixed(total.max(1.))),
                ChartHeight::Fill,
                Look::boxed(label("performance.memory.usage"))
                    .top(format!("{} {}", gb(total), gb_symbol()))
                    .format(MetricFormat::Gigabytes)
                    .min_height(px(MAIN_MIN)),
                cx,
            ),
            bar.into_any_element(),
            legend.into_any_element(),
            self.perf_stats(stats, rows, false, window),
        ]
    }
}
