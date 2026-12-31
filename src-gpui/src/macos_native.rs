//! AppKit bindings for the parts of the macOS host GPUI does not expose:
//! the menu bar item, the window level, hiding and restoring the main
//! window and the Dock icon, the window frame and the system's Reduce Motion
//! setting.
//!
//! This is a leaf module: it knows nothing about the shell or the host, so
//! the shell, the platform and the runtime may all reach it without making a
//! module cycle. Everything here runs on the application's main thread; the
//! cached window state is atomic so the sampling thread and background
//! workers can read it as well.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::macos_runner;
use gpui_kit::gpui::Window;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSApplicationActivationPolicy, NSAttributedStringNSStringDrawing,
    NSCellImagePosition, NSColor, NSColorSpace, NSCompositingOperation, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSFont, NSFontAttributeName,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSImage, NSMenu,
    NSMenuItem, NSMutableParagraphStyle, NSNormalWindowLevel, NSParagraphStyleAttributeName,
    NSScreen, NSStatusBar, NSStatusBarButton, NSStatusItem, NSSystemColorsDidChangeNotification,
    NSTextAlignment, NSView, NSWindow, NSWindowStyleMask, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, NSWorkspaceDidWakeNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSData, NSDate, NSMutableAttributedString, NSNotificationCenter,
    NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize,
    NSString, NSTimer,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

static JUST_WOKE: AtomicBool = AtomicBool::new(false);

pub(crate) fn take_wake() -> bool {
    JUST_WOKE.swap(false, Ordering::Relaxed)
}

thread_local! {
    /// The main window, kept for its level, hiding it and its frame. GPUI
    /// retains it for as long as the window exists; this handle only lives
    /// for the application's lifetime and never outlives it.
    static MAIN_WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static STATUS_ITEM: RefCell<Option<StatusItem>> = const { RefCell::new(None) };
    static RUNNER_FRAMES: RefCell<Option<RunnerFrames>> = const { RefCell::new(None) };
}

/// What the main window last reported, for readers that are not on the
/// application's main thread. `is_visible` and `is_minimized` ask AppKit
/// directly when they can.
static MAIN_VISIBLE: AtomicBool = AtomicBool::new(false);
static MAIN_MINIMIZED: AtomicBool = AtomicBool::new(false);

struct StatusItem {
    item: Retained<NSStatusItem>,
    // AppKit stores targets weakly; the item must not outlive its target.
    target: Retained<StatusTarget>,
    frames: Vec<Retained<NSImage>>,
    frame: usize,
    timer: Option<(Duration, Retained<NSTimer>)>,
    last_step: Option<Instant>,
}

struct RunnerFrames {
    level: u8,
    dark: bool,
    images: Vec<Retained<NSImage>>,
}

struct StatusTargetIvars {
    clicked: Box<dyn Fn()>,
    /// The menu of a secondary click, asked for anew each time.
    menu: Box<dyn Fn() -> Vec<StatusMenuItem>>,
}

/// An entry of the menu bar item's menu; None stands for a separator.
pub(crate) type StatusMenuItem = Option<(String, fn())>;

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `StatusTarget`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = StatusTargetIvars]
    struct StatusTarget;

    unsafe impl NSObjectProtocol for StatusTarget {}

    impl StatusTarget {
        #[unsafe(method(advanceRunner:))]
        fn advance_runner(&self, _timer: &NSTimer) {
            STATUS_ITEM.with_borrow_mut(|slot| {
                if let Some(status) = slot {
                    status.advance();
                }
            });
        }

        #[unsafe(method(statusItemClicked:))]
        fn status_item_clicked(&self, _sender: &NSStatusBarButton) {
            if secondary_click() {
                show_status_menu((self.ivars().menu)());
            } else {
                (self.ivars().clicked)();
            }
        }

        /// The entry's tag is its place in the menu shown last.
        #[unsafe(method(statusMenuChosen:))]
        fn status_menu_chosen(&self, item: &NSMenuItem) {
            let chosen = usize::try_from(item.tag())
                .ok()
                .and_then(|index| STATUS_MENU.with(|menu| menu.borrow().get(index).copied()));
            if let Some(act) = chosen {
                act();
            }
        }

        #[unsafe(method(systemColorsChanged:))]
        fn system_colors_changed(&self, _notification: &NSObject) {
            COLORS_CHANGED.with(|changed| {
                if let Some(changed) = changed.borrow().as_ref() {
                    changed();
                }
            });
        }

        #[unsafe(method(workspaceSleeping:))]
        fn workspace_sleeping(&self, _notification: &NSObject) {
            log::info!("workspace will sleep");
        }

        #[unsafe(method(workspaceWoke:))]
        fn workspace_woke(&self, _notification: &NSObject) {
            JUST_WOKE.store(true, Ordering::Relaxed);
        }
    }
);

thread_local! {
    /// What the entries of the menu shown last do.
    static STATUS_MENU: RefCell<Vec<fn()>> = const { RefCell::new(Vec::new()) };
    static COLORS_CHANGED: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    /// Observes the system's colours for as long as Argus runs.
    static COLORS_OBSERVER: RefCell<Option<Retained<StatusTarget>>> = const { RefCell::new(None) };
}

/// Whether the click being handled is one with the right button, or with
/// Control held, which macOS takes for the same.
fn secondary_click() -> bool {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return false;
    };
    NSApplication::sharedApplication(marker)
        .currentEvent()
        .is_some_and(|event| {
            let kind = event.r#type();
            kind == NSEventType::RightMouseUp
                || (kind == NSEventType::LeftMouseUp
                    && event
                        .modifierFlags()
                        .contains(NSEventModifierFlags::Control))
        })
}

/// Opens the menu under the menu bar item. AppKit tracks it there, and has
/// the item look pressed meanwhile, only while the item has the menu.
fn show_status_menu(entries: Vec<StatusMenuItem>) {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    let Some((item, target)) = STATUS_ITEM.with(|slot| {
        let slot = slot.borrow();
        let status = slot.as_ref()?;
        Some((status.item.clone(), status.target.clone()))
    }) else {
        return;
    };
    let menu = NSMenu::new(marker);
    let mut actions = Vec::new();
    for entry in entries {
        let Some((title, act)) = entry else {
            menu.addItem(&NSMenuItem::separatorItem(marker));
            continue;
        };
        let item = NSMenuItem::new(marker);
        item.setTitle(&NSString::from_str(&title));
        item.setTag(actions.len() as isize);
        // SAFETY: the target implements the action, and outlives the menu.
        unsafe {
            item.setTarget(Some(&target));
            item.setAction(Some(sel!(statusMenuChosen:)));
        }
        menu.addItem(&item);
        actions.push(act);
    }
    STATUS_MENU.with(|slot| *slot.borrow_mut() = actions);
    item.setMenu(Some(&menu));
    if let Some(button) = item.button(marker) {
        // SAFETY: a button may be clicked without a sender.
        unsafe { button.performClick(None) };
    }
    item.setMenu(None);
}

/// The colour chosen in System Settings to highlight with, red, green and blue
/// from 0 to 1.
pub(crate) fn accent_color() -> Option<[f64; 3]> {
    objc2::MainThreadMarker::new()?;
    let color =
        NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some([
        color.redComponent(),
        color.greenComponent(),
        color.blueComponent(),
    ])
}

/// Calls `changed` on the main thread after the system's colours did.
pub(crate) fn on_system_colors(changed: Box<dyn Fn()>) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    COLORS_CHANGED.with(|slot| *slot.borrow_mut() = Some(changed));
    COLORS_OBSERVER.with(|slot| {
        slot.borrow_mut().get_or_insert_with(|| {
            let observer = StatusTarget::new(Box::new(|| {}), Box::new(Vec::new));
            // SAFETY: the observer implements the method, and is never freed.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &observer,
                    sel!(systemColorsChanged:),
                    Some(NSSystemColorsDidChangeNotification),
                    None,
                );
                let center = NSWorkspace::sharedWorkspace().notificationCenter();
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(systemColorsChanged:),
                    Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                    None,
                );
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(workspaceSleeping:),
                    Some(NSWorkspaceWillSleepNotification),
                    None,
                );
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(workspaceWoke:),
                    Some(NSWorkspaceDidWakeNotification),
                    None,
                );
            }
            observer
        });
    });
}

impl StatusTarget {
    fn new(clicked: Box<dyn Fn()>, menu: Box<dyn Fn() -> Vec<StatusMenuItem>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(StatusTargetIvars { clicked, menu });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Remembers the main window so the shell can change its level, hide it or
/// read its frame without a GPUI window handle.
pub(crate) fn remember_main_window(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI gives a live NSView whose window is the main window.
    let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
    if let Some(native) = view.window() {
        MAIN_VISIBLE.store(native.isVisible(), Ordering::Release);
        MAIN_MINIMIZED.store(native.isMiniaturized(), Ordering::Release);
        MAIN_WINDOW.with(|slot| *slot.borrow_mut() = Some(native));
    }
}

/// Reads the window's visibility and minimized state from AppKit when
/// called on the main thread; other threads see the last reported state.
pub(crate) fn main_window_state() -> (bool, bool) {
    refresh_main_window();
    (
        MAIN_VISIBLE.load(Ordering::Acquire),
        MAIN_MINIMIZED.load(Ordering::Acquire),
    )
}

/// Updates the cached state from the live window; a no-op off the main
/// thread.
pub(crate) fn refresh_main_window() {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    MAIN_WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref() {
            MAIN_VISIBLE.store(window.isVisible(), Ordering::Release);
            MAIN_MINIMIZED.store(window.isMiniaturized(), Ordering::Release);
        }
    });
}

/// `x`, `y`, width and height.
fn parts(frame: NSRect) -> [f64; 4] {
    [
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    ]
}

/// The main window's frame in Cocoa screen coordinates (`x`, `y`, width,
/// height; y grows upward), as saved between runs. None in full screen, where
/// the frame is the display's and not one the window returns to.
pub(crate) fn main_window_frame() -> Option<[f64; 4]> {
    objc2::MainThreadMarker::new()?;
    MAIN_WINDOW.with(|slot| {
        let slot = slot.borrow();
        let window = slot.as_ref()?;
        (!window.styleMask().contains(NSWindowStyleMask::FullScreen)).then(|| parts(window.frame()))
    })
}

/// What the menu bar and the Dock leave of each display, the primary one
/// first, in the same coordinates.
pub(crate) fn work_areas() -> Vec<[f64; 4]> {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return Vec::new();
    };
    NSScreen::screens(marker)
        .iter()
        .map(|screen| parts(screen.visibleFrame()))
        .collect()
}

/// Moves and resizes the main window to a saved frame; returns whether
/// there was a window to place.
pub(crate) fn set_main_window_frame(frame: [f64; 4]) -> bool {
    if objc2::MainThreadMarker::new().is_none() {
        return false;
    }
    MAIN_WINDOW.with(|slot| {
        let slot = slot.borrow();
        let Some(window) = slot.as_ref() else {
            return false;
        };
        let [x, y, width, height] = frame;
        window.setFrame_display(
            NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)),
            true,
        );
        true
    })
}

/// Whether the main window is zoomed (the green button's maximized state).
pub(crate) fn main_window_zoomed() -> bool {
    if objc2::MainThreadMarker::new().is_none() {
        return false;
    }
    MAIN_WINDOW.with(|slot| slot.borrow().as_ref().is_some_and(|w| w.isZoomed()))
}

/// Zooms the main window, as the green button does; only from a window that
/// is not zoomed yet.
pub(crate) fn zoom_main_window() {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    MAIN_WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref()
            && !window.isZoomed()
        {
            window.zoom(None);
        }
    });
}

/// Sets the main window above other windows, or back to the normal level.
pub(crate) fn set_keep_on_top(on: bool) {
    MAIN_WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref() {
            window.setLevel(if on {
                NSFloatingWindowLevel
            } else {
                NSNormalWindowLevel
            });
        }
    });
}

/// Orders the main window out without closing it; shown again through the
/// menu bar item or the Dock icon.
pub(crate) fn hide_main_window() {
    MAIN_WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref() {
            window.orderOut(None);
            MAIN_VISIBLE.store(false, Ordering::Release);
        }
    });
}

/// Takes Argus out of the Dock and the ⌘Tab switcher while its window is in
/// the menu bar, as an application of the menu bar alone (`Accessory`).
/// Such an application shows no menus, so an active one gives the keyboard
/// back to the program used before it. Showing the main window puts it back
/// (`show_main_window`).
pub(crate) fn leave_dock() {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    // If AppKit couldn't create the menu bar button, keep a way back.
    if !STATUS_ITEM.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.item.isVisible())) {
        return;
    }
    let app = NSApplication::sharedApplication(marker);
    if app.activationPolicy() == NSApplicationActivationPolicy::Accessory {
        return;
    }
    if app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) && app.isActive() {
        app.hide(None);
    }
}

/// Unhides the application, restores the main window from the Dock and
/// brings it to the front. GPUI's `activate_window` covers the ordinary
/// case; this also handles a hidden application and a miniaturized window.
/// Argus comes back to the Dock first (`leave_dock`); the caller activates
/// it afterwards, which brings its menus back too.
pub(crate) fn show_main_window() {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(marker);
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
    app.unhide(None);
    MAIN_WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref() {
            if window.isMiniaturized() {
                window.deminiaturize(None);
            }
            window.makeKeyAndOrderFront(None);
        }
    });
    MAIN_VISIBLE.store(true, Ordering::Release);
    MAIN_MINIMIZED.store(false, Ordering::Release);
}

/// Gives the keyboard back to the program used before this one. Windows that
/// stay when their program hides (`NSWindow.canHide`) stay.
pub(crate) fn yield_active() {
    if let Some(marker) = objc2::MainThreadMarker::new() {
        NSApplication::sharedApplication(marker).hide(None);
    }
}

/// Whether this application is the active one.
pub(crate) fn app_active() -> bool {
    objc2::MainThreadMarker::new()
        .is_some_and(|marker| NSApplication::sharedApplication(marker).isActive())
}

/// Tells the main window that no modifier key is held. A window that lost the
/// keyboard is not told when one is let go, and GPUI passes on only what
/// differs from the last it heard: after ⌘Tab the next press of ⌘ would be
/// taken for the one it still knows.
///
/// GPUI handles the event at once, so this is not for inside an update.
pub(crate) fn release_modifiers() {
    let Some(window) = MAIN_WINDOW.with(|slot| slot.borrow().clone()) else {
        return;
    };
    // Caps Lock is a state rather than a key held.
    let flags = NSEvent::modifierFlags_class() & NSEventModifierFlags::CapsLock;
    let none = NSString::new();
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::FlagsChanged,
        NSPoint::ZERO,
        flags,
        0.,
        window.windowNumber(),
        None,
        &none,
        &none,
        false,
        0,
    );
    if let (Some(event), Some(view)) = (event, window.firstResponder()) {
        view.flagsChanged(&event);
    }
}

/// Names the menu AppKit lists the windows in, in the menu bar just set.
pub(crate) fn name_windows_menu(title: &str) {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(marker);
    let (Some(bar), Some(menu)) = (app.mainMenu(), app.windowsMenu()) else {
        return;
    };
    let title = NSString::from_str(title);
    menu.setTitle(&title);
    if let Some(item) = bar.itemAtIndex(bar.indexOfItemWithSubmenu(Some(&menu))) {
        item.setTitle(&title);
    }
}

/// The native-width rate items: 70 pt for one direction and 60 pt for two,
/// with a little room to grow when a reading is wider than usual.
const RATE_ONE_LINE_LENGTH: f64 = 70.0;
const RATE_TWO_LINES_LENGTH: f64 = 60.0;

fn as_object(object: &NSObject) -> &AnyObject {
    <NSObject as objc2::ClassType>::as_super(object)
}

fn attributed_title(text: &str, font: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    let title = NSString::from_str(text);
    let attributed =
        NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &title);
    let range = NSRange::new(0, attributed.length());
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setLineSpacing(0.0);
    paragraph.setAlignment(NSTextAlignment::Center);
    // SAFETY: each value has the type its attribute name requires.
    unsafe {
        attributed.addAttribute_value_range(NSFontAttributeName, as_object(font), range);
        attributed.addAttribute_value_range(
            NSParagraphStyleAttributeName,
            as_object(&paragraph),
            range,
        );
        attributed.addAttribute_value_range(
            NSForegroundColorAttributeName,
            as_object(color),
            range,
        );
    }
    attributed.into_super()
}

/// Draws a title into an image of the menu bar's height: two centred lines
/// at 9 pt semibold for a pair of rates, or one line at 12 pt for a single
/// rate and at the menu bar font for other readings.
#[allow(deprecated)] // The synchronous drawing context keeps lines pixel-aligned.
fn text_image(
    title: &str,
    rate: bool,
    color: &NSColor,
    template: bool,
) -> (f64, Retained<NSImage>) {
    let height = NSStatusBar::systemStatusBar().thickness();
    if rate && let Some((top, bottom)) = title.split_once('\n') {
        // SAFETY: semibold is a constant weight defined by AppKit.
        let weight = unsafe { NSFontWeightSemibold };
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(9.0, weight);
        let top = attributed_title(top, &font, color);
        let bottom = attributed_title(bottom, &font, color);
        let (top_size, bottom_size) = (top.size(), bottom.size());
        let width = RATE_TWO_LINES_LENGTH.max(top_size.width.max(bottom_size.width) + 3.0);
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
        image.lockFocus();
        top.drawAtPoint(NSPoint::new(
            (width - top_size.width) / 2.0,
            height - top_size.height,
        ));
        bottom.drawAtPoint(NSPoint::new((width - bottom_size.width) / 2.0, 0.0));
        image.unlockFocus();
        image.setTemplate(template);
        return (width, image);
    }
    let size = if rate {
        12.0
    } else {
        NSFont::menuBarFontOfSize(0.).pointSize()
    };
    // SAFETY: regular is a constant weight defined by AppKit.
    let weight = unsafe { NSFontWeightRegular };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, weight);
    let text = attributed_title(title, &font, color);
    let text_size = text.size();
    let width = if rate {
        RATE_ONE_LINE_LENGTH.max(text_size.width + 1.0)
    } else {
        (text_size.width + 10.0).max(24.0)
    };
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
    image.lockFocus();
    text.drawAtPoint(NSPoint::new(
        (width - text_size.width) / 2.0,
        (height - text_size.height) / 2.0,
    ));
    image.unlockFocus();
    image.setTemplate(template);
    (width, image)
}

/// A menu bar may have a different appearance from the main window.
fn status_dark(button: &NSStatusBarButton) -> bool {
    // SAFETY: both constants are provided by AppKit on all supported versions.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    button
        .effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]))
        .as_deref()
        == Some(dark)
}

/// Image-only buttons have no implicit accessibility title. Update the
/// reading once per sample, independently of the animated image.
fn describe_status(button: &NSStatusBarButton, reading: &str, tooltip: &str) {
    let label = NSString::from_str(reading);
    button.setAccessibilityTitle(Some(&label));
    button.setAccessibilityLabel(Some(&label));
    button.setToolTip(Some(&NSString::from_str(tooltip)));
}

/// The status item's width around the cat image: 24 pt of cat and 2 pt on
/// either side before AppKit's own two-point slop.
const RUNNER_ITEM_LENGTH: f64 = 28.0;

fn runner_frames(level: u8, dark: bool) -> Option<()> {
    let cached = RUNNER_FRAMES.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|frames| frames.level == level && frames.dark == dark)
    });
    if cached {
        return Some(());
    }
    let warning = macos_runner::warning_color(level, dark);
    let template = warning.is_none();
    let color = warning.unwrap_or(macos_runner::INK);
    let mut images = Vec::with_capacity(macos_runner::FRAMES);
    for frame in 0..macos_runner::FRAMES as u8 {
        let bytes = macos_runner::frame_png(frame, color)?;
        let data = NSData::with_bytes(&bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        image.setSize(NSSize::new(
            macos_runner::POINT_WIDTH,
            macos_runner::POINT_HEIGHT,
        ));
        image.setTemplate(template);
        images.push(image);
    }
    RUNNER_FRAMES.with(|slot| {
        *slot.borrow_mut() = Some(RunnerFrames {
            level,
            dark,
            images,
        });
    });
    Some(())
}

const MIXED_ITEM_GAP: f64 = 2.0;

/// Composes the cat at each frame beside the current reading's image. The
/// cat keeps its threshold colour while the text adapts to the menu bar.
#[allow(deprecated)] // The synchronous drawing context aligns the two images.
fn mixed_frame_images(
    title: &str,
    rate: bool,
    level: u8,
    dark: bool,
) -> Option<(f64, Vec<Retained<NSImage>>)> {
    let template = macos_runner::warning_color(level, dark).is_none();
    let color = if template {
        NSColor::labelColor()
    } else if dark {
        NSColor::whiteColor()
    } else {
        NSColor::blackColor()
    };
    let (text_width, text) = text_image(title, rate, &color, template);
    runner_frames(level, dark)?;
    let cat_width = macos_runner::POINT_WIDTH;
    let height = NSStatusBar::systemStatusBar().thickness();
    let width = cat_width + MIXED_ITEM_GAP + text_width;
    let mut frames = Vec::with_capacity(macos_runner::FRAMES);
    for frame in 0..macos_runner::FRAMES {
        let cat = RUNNER_FRAMES.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|frames| frames.images[frame].clone())
        })?;
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
        image.lockFocus();
        cat.drawAtPoint_fromRect_operation_fraction(
            NSPoint::new(0.0, 0.0),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(cat_width, height)),
            NSCompositingOperation::SourceOver,
            1.0,
        );
        text.drawAtPoint_fromRect_operation_fraction(
            NSPoint::new(cat_width + MIXED_ITEM_GAP, 0.0),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(text_width, height)),
            NSCompositingOperation::SourceOver,
            1.0,
        );
        image.unlockFocus();
        image.setTemplate(template);
        frames.push(image);
    }
    Some((width, frames))
}

impl StatusItem {
    /// A repeating run-loop timer skips missed firings when AppKit is busy.
    /// No background thread or queue of old frames survives a pause.
    fn schedule(&mut self, interval: Option<Duration>) {
        if self.timer.as_ref().map(|(period, _)| *period) == interval {
            return;
        }
        if let Some((_, timer)) = self.timer.take() {
            timer.invalidate();
        }
        let Some(interval) = interval else {
            self.last_step = None;
            return;
        };
        // Preserve time already spent on this frame when the load changes.
        let elapsed = self.last_step.get_or_insert_with(Instant::now).elapsed();
        let remaining = interval.saturating_sub(elapsed);
        // SAFETY: StatusTarget implements advanceRunner: with one NSTimer
        // parameter. Creation, delivery and invalidation are on the main loop.
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                interval.as_secs_f64(),
                as_object(&self.target),
                sel!(advanceRunner:),
                None,
                true,
            );
            timer.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(
                remaining.as_secs_f64(),
            ));
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        self.timer = Some((interval, timer));
    }

    fn advance(&mut self) {
        let Some(marker) = objc2::MainThreadMarker::new() else {
            return;
        };
        if self.timer.is_some()
            && let Some(button) = self.item.button(marker)
        {
            self.frame = macos_runner::next_frame(self.frame);
            self.last_step = Some(Instant::now());
            button.setImage(Some(&self.frames[self.frame]));
        }
    }
}

/// The same timer and five-frame cycle serve both runner styles.
pub(crate) fn update_status_runner(
    title: Option<&str>,
    tooltip: &str,
    rate: bool,
    level: u8,
    interval: Option<Duration>,
) {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    STATUS_ITEM.with_borrow_mut(|slot| {
        let Some(status) = slot else { return };
        let Some(button) = status.item.button(marker) else {
            return;
        };
        let dark = status_dark(&button);
        let images = if let Some(title) = title {
            mixed_frame_images(title, rate, level, dark)
        } else {
            runner_frames(level, dark).and_then(|()| {
                RUNNER_FRAMES.with_borrow(|cached| {
                    cached
                        .as_ref()
                        .map(|f| (RUNNER_ITEM_LENGTH, f.images.clone()))
                })
            })
        };
        let Some((width, frames)) = images else {
            status.schedule(None);
            return;
        };
        status.frames = frames;
        button.setTitle(&NSString::from_str(""));
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        button.setImage(Some(&status.frames[status.frame]));
        describe_status(&button, title.unwrap_or(tooltip), tooltip);
        status.item.setLength(width);
        status.schedule(interval);
    });
}

/// Creates the menu bar item. `clicked` and `menu`, which tells what a
/// secondary click offers, run on the main thread.
pub(crate) fn install_status_item(
    clicked: Box<dyn Fn()>,
    menu: Box<dyn Fn() -> Vec<StatusMenuItem>>,
) -> anyhow::Result<()> {
    if STATUS_ITEM.with(|slot| slot.borrow().is_some()) {
        return Ok(());
    }
    anyhow::ensure!(
        objc2::MainThreadMarker::new().is_some(),
        "the menu bar item is created on the main thread"
    );
    let marker = objc2::MainThreadMarker::new().expect("checked above");
    let bar = NSStatusBar::systemStatusBar();
    let item = bar.statusItemWithLength(-1.0);
    let button = item
        .button(marker)
        .ok_or_else(|| anyhow::anyhow!("the menu bar item has no button"))?;
    // SAFETY: the standard weight is available on all supported versions.
    let weight = unsafe { NSFontWeightRegular };
    button.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        NSFont::menuBarFontOfSize(0.).pointSize(),
        weight,
    )));
    let target = StatusTarget::new(clicked, menu);
    // The class's superclass chain ends at `AnyObject`; AppKit stores the
    // target weakly and the item keeps it alive beside this.
    let target_object = target.clone().into_super().into_super();
    // SAFETY: AppKit's target and action are the documented way to receive
    // the button's clicks; the item keeps the target alive (below).
    unsafe {
        button.setTarget(Some(&target_object));
        button.setAction(Some(sel!(statusItemClicked:)));
    }
    button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    STATUS_ITEM.with(|slot| {
        *slot.borrow_mut() = Some(StatusItem {
            item,
            target,
            frames: Vec::new(),
            frame: 0,
            timer: None,
            last_step: None,
        })
    });
    Ok(())
}

/// Replaces the menu bar item's text and tooltip; called on the main thread.
pub(crate) fn update_status_item(title: &str, tooltip: &str, rate: bool) {
    let Some(marker) = objc2::MainThreadMarker::new() else {
        return;
    };
    STATUS_ITEM.with_borrow_mut(|slot| {
        let Some(status) = slot else { return };
        status.schedule(None);
        status.frame = 0;
        status.frames.clear();
        if let Some(button) = status.item.button(marker) {
            if rate {
                let (width, image) = text_image(title, true, &NSColor::labelColor(), true);
                button.setTitle(&NSString::from_str(""));
                button.setImagePosition(NSCellImagePosition::ImageOnly);
                button.setImage(Some(&image));
                status.item.setLength(width);
            } else {
                // Keep ordinary percentage readings as native menu bar text.
                button.setImage(None);
                button.setImagePosition(NSCellImagePosition::NoImage);
                button.setTitle(&NSString::from_str(title));
                status.item.setLength(-1.);
            }
            describe_status(&button, title, tooltip);
        }
    });
}

/// Removes the menu bar item when the application quits.
pub(crate) fn remove_status_item() {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    STATUS_ITEM.with(|slot| {
        if let Some(mut status) = slot.borrow_mut().take() {
            status.schedule(None);
            RUNNER_FRAMES.with(|frames| *frames.borrow_mut() = None);
            NSStatusBar::systemStatusBar().removeStatusItem(&status.item);
        }
    });
}

/// Whether the system asks applications to reduce motion.
pub(crate) fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
