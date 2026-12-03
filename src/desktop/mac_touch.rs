//! AppKit delivers direct display touches to gesture recognizers. Convert
//! recognized taps to the same input events egui-winit emits on Windows.
use super::egui;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSClickGestureRecognizer, NSTouchTypeMask, NSView};
use objc2_foundation::{MainThreadMarker, NSProcessInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::collections::VecDeque;

struct TapInput {
    ctx: egui::Context,
    pending: RefCell<VecDeque<egui::Pos2>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements. AppKit invokes the
    // action on the main thread with the recognizer passed to addGestureRecognizer.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "AshinaDisplayTapTarget"]
    #[ivars = TapInput]
    struct TapTarget;

    impl TapTarget {
        #[unsafe(method(receiveTap:))]
        fn receive_tap(&self, recognizer: &NSClickGestureRecognizer) {
            let Some(view) = recognizer.view() else {
                return;
            };
            let point = recognizer.locationInView(Some(&view));
            let bounds = view.bounds();
            let x = point.x - bounds.origin.x;
            let y = point.y - bounds.origin.y;
            if !(0. ..bounds.size.width).contains(&x) || !(0. ..bounds.size.height).contains(&y) {
                return;
            }
            let y = if view.isFlipped() { y } else { bounds.size.height - y };
            self.ivars().pending.borrow_mut().push_back(egui::pos2(x as f32, y as f32));
            self.ivars().ctx.request_repaint();
        }
    }
);

pub(super) struct TapBridge(Retained<TapTarget>);

impl TapBridge {
    pub(super) fn install(ctx: &egui::Context, window: &impl HasWindowHandle) -> Option<Self> {
        // Zero mouse-button mask is documented as touch-only on macOS 27.
        if NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion
            < 27
        {
            return None;
        }
        let mtm = MainThreadMarker::new()?;
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: the borrowed handle keeps the eframe view valid and this is
        // the main thread. The target responds to receiveTap: with the matching
        // signature. NSView retains the recognizer; we retain its weak target.
        unsafe {
            let view = &*handle.ns_view.as_ptr().cast::<NSView>();
            let target: Retained<TapTarget> = msg_send![
                super(TapTarget::alloc(mtm).set_ivars(TapInput {
                    ctx: ctx.clone(),
                    pending: RefCell::default(),
                })),
                init
            ];
            let tap = NSClickGestureRecognizer::initWithTarget_action(
                NSClickGestureRecognizer::alloc(mtm),
                Some(&target),
                Some(sel!(receiveTap:)),
            );
            tap.setButtonMask(0);
            tap.setAllowedTouchTypes(NSTouchTypeMask::Direct);
            view.addGestureRecognizer(&tap);
            Some(Self(target))
        }
    }

    pub(super) fn append_input(&self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let mut pending = self.0.ivars().pending.borrow_mut();
        if !input.focused || ctx.input(|i| i.pointer.any_down()) {
            pending.clear();
            return;
        }
        // egui hit-tests one pointer position per frame. Send queued taps one
        // at a time, after any real pointer input already delivered this frame.
        if input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::PointerButton { .. } | egui::Event::PointerMoved(_)
            )
        }) {
            if !pending.is_empty() {
                ctx.request_repaint();
            }
            return;
        }
        if let Some(point) = pending.pop_front() {
            // AppKit uses native points; egui applies its own UI zoom on top.
            let pos = egui::Pos2::ZERO + point.to_vec2() / ctx.zoom_factor();
            input.events.extend(tap_events(pos, input.modifiers));
            if !pending.is_empty() {
                ctx.request_repaint();
            }
        }
    }
}

pub(super) fn tap_events(pos: egui::Pos2, modifiers: egui::Modifiers) -> [egui::Event; 6] {
    let touch = |phase| egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase,
        pos,
        force: None,
    };
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    [
        touch(egui::TouchPhase::Start),
        egui::Event::PointerMoved(pos),
        button(true),
        touch(egui::TouchPhase::End),
        button(false),
        egui::Event::PointerGone,
    ]
}
