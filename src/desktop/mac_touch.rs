//! Feed direct display contacts into the same egui input path as winit touch.
use super::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSEvent, NSGestureRecognizer, NSGestureRecognizerDelegate, NSGestureRecognizerState, NSScreen,
    NSTouchPhase, NSTouchType, NSTouchTypeMask, NSView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSProcessInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::collections::VecDeque;

/// Ask the displays themselves, so a trackpad can't enable the touch UI.
pub(super) fn touchscreen_hardware() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let screens = NSScreen::screens(mtm);
    (0..screens.count()).any(|index| {
        let screen = screens.objectAtIndex(index);
        // The bindings predate macOS 27. NSScreenTouchCapabilities is an
        // NSUInteger mask and NSScreenTouchCapabilitiesMultiTouch is bit 0.
        if !screen.respondsToSelector(sel!(touchCapabilities)) {
            return false;
        }
        // SAFETY: The selector is present and AppKit is on the main thread.
        let capabilities: usize = unsafe { msg_send![&*screen, touchCapabilities] };
        capabilities & 1 != 0
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ContactId {
    device: egui::TouchDeviceId,
    finger: egui::TouchId,
}

fn object_hash(object: &AnyObject) -> u64 {
    // SAFETY: AppKit supplies NSObject-compatible touch identities and devices.
    let hash: usize = unsafe { msg_send![object, hash] };
    hash as u64
}

#[derive(Clone, Copy)]
struct Sample {
    id: ContactId,
    phase: egui::TouchPhase,
    pos: egui::Pos2,
}

#[derive(Default)]
struct Contacts {
    active: Vec<Sample>,
    batches: VecDeque<Vec<Sample>>,
    pending: Vec<Sample>,
    last_location: NSPoint,
}

impl Contacts {
    fn record(&mut self, sample: Sample) {
        let existing = self.active.iter().position(|touch| touch.id == sample.id);
        match (sample.phase, existing) {
            (egui::TouchPhase::Start, None) => self.active.push(sample),
            (egui::TouchPhase::Move, Some(index)) => self.active[index] = sample,
            (egui::TouchPhase::End | egui::TouchPhase::Cancel, Some(index)) => {
                self.active.swap_remove(index);
            }
            _ => return,
        }
        self.pending.push(sample);
    }

    fn finish_batch(&mut self) {
        if self.active.is_empty() && !self.pending.is_empty() {
            self.batches.push_back(std::mem::take(&mut self.pending));
        }
    }
}

struct Input {
    ctx: egui::Context,
    contacts: RefCell<Contacts>,
}

define_class!(
    // SAFETY: callbacks run on the main thread, call the superclass, and
    // transition to Ended or Cancelled when the native contact stream ends.
    #[unsafe(super = NSGestureRecognizer)]
    #[thread_kind = MainThreadOnly]
    #[name = "AshinaDisplayTouchRecognizer"]
    #[ivars = Input]
    struct DisplayTouchRecognizer;

    unsafe impl NSObjectProtocol for DisplayTouchRecognizer {}

    unsafe impl NSGestureRecognizerDelegate for DisplayTouchRecognizer {
        #[allow(non_snake_case)] // The generated AppKit trait uses the selector's spelling.
        #[unsafe(method(gestureRecognizer:shouldAttemptToRecognizeWithEvent:))]
        fn gestureRecognizer_shouldAttemptToRecognizeWithEvent(
            &self, _: &NSGestureRecognizer, _: &NSEvent,
        ) -> bool {
            // AppKit calls this delegate method only for pointer-based input.
            false
        }
    }

    impl DisplayTouchRecognizer {
        #[unsafe(method(touchesBeganWithEvent:))]
        fn touches_began(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesBeganWithEvent: event]; }
            self.record(event, NSTouchPhase::Began, egui::TouchPhase::Start);
        }

        #[unsafe(method(touchesMovedWithEvent:))]
        fn touches_moved(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesMovedWithEvent: event]; }
            self.record(event, NSTouchPhase::Moved, egui::TouchPhase::Move);
        }

        #[unsafe(method(touchesEndedWithEvent:))]
        fn touches_ended(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesEndedWithEvent: event]; }
            self.record(event, NSTouchPhase::Ended, egui::TouchPhase::End);
        }

        #[unsafe(method(touchesCancelledWithEvent:))]
        fn touches_cancelled(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesCancelledWithEvent: event]; }
            if self.cancel_contacts() {
                self.setState(NSGestureRecognizerState::Cancelled);
            }
        }

        #[unsafe(method(reset))]
        fn reset_tracking(&self) {
            unsafe { let _: () = msg_send![super(self), reset]; }
            if self.cancel_contacts() {
                self.ivars().ctx.request_repaint();
            }
        }

        #[unsafe(method(locationInView:))]
        fn location(&self, destination: Option<&NSView>) -> NSPoint {
            let point = self.ivars().contacts.borrow().last_location;
            self.view().map_or(point, |view| view.convertPoint_toView(point, destination))
        }

        #[unsafe(method(deliverTouches:))]
        fn deliver_touches(&self, _: &NSGestureRecognizer) {
            self.ivars().ctx.request_repaint();
        }
    }
);

impl DisplayTouchRecognizer {
    fn record(&self, event: &NSEvent, native_phase: NSTouchPhase, phase: egui::TouchPhase) {
        let Some(view) = self.view() else { return };
        let touches = event.touchesMatchingPhase_inView(native_phase, None);
        let bounds = view.bounds();
        let state = {
            let mut contacts = self.ivars().contacts.borrow_mut();
            let was_active = !contacts.active.is_empty();
            for touch in touches
                .iter()
                .filter(|touch| touch.r#type() == NSTouchType::Direct)
            {
                let point = touch.locationInView(Some(&view));
                let x = point.x - bounds.origin.x;
                let y = point.y - bounds.origin.y;
                let y = if view.isFlipped() {
                    y
                } else {
                    bounds.size.height - y
                };
                let pos = egui::pos2(x as f32, y as f32);
                if !pos.is_finite() {
                    continue;
                }
                contacts.last_location = point;
                contacts.record(Sample {
                    id: ContactId {
                        device: egui::TouchDeviceId(
                            touch.device().as_deref().map_or(0, object_hash),
                        ),
                        finger: egui::TouchId(object_hash(&touch.identity())),
                    },
                    phase,
                    pos,
                });
            }
            let active = !contacts.active.is_empty();
            contacts.finish_batch();
            match (was_active, active) {
                (false, false) => return,
                (false, true) => NSGestureRecognizerState::Began,
                (true, true) => NSGestureRecognizerState::Changed,
                (true, false) => NSGestureRecognizerState::Ended,
            }
        };
        self.setState(state);
    }

    fn cancel_contacts(&self) -> bool {
        let mut contacts = self.ivars().contacts.borrow_mut();
        let active = std::mem::take(&mut contacts.active);
        if active.is_empty() {
            return false;
        }
        contacts.pending.extend(active.into_iter().map(|mut touch| {
            touch.phase = egui::TouchPhase::Cancel;
            touch
        }));
        contacts.finish_batch();
        true
    }
}

pub(super) struct TouchBridge {
    recognizer: Retained<DisplayTouchRecognizer>,
    primary: Option<ContactId>,
}

impl TouchBridge {
    pub(super) fn install(ctx: &egui::Context, window: &impl HasWindowHandle) -> Option<Self> {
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
        // SAFETY: eframe keeps its NSView alive through the borrowed handle.
        // The recognizer implements the action selector and delegate protocol.
        unsafe {
            let view = &*handle.ns_view.as_ptr().cast::<NSView>();
            let recognizer: Retained<DisplayTouchRecognizer> = msg_send![
                super(DisplayTouchRecognizer::alloc(mtm).set_ivars(Input {
                    ctx: ctx.clone(),
                    contacts: RefCell::default(),
                })),
                initWithTarget: None::<&objc2::runtime::AnyObject>,
                action: Some(sel!(deliverTouches:)),
            ];
            recognizer.setTarget(Some(&recognizer));
            recognizer.setDelegate(Some(ProtocolObject::from_ref(&*recognizer)));
            recognizer.setAllowedTouchTypes(NSTouchTypeMask::Direct);
            view.addGestureRecognizer(&recognizer);
            Some(Self {
                recognizer,
                primary: None,
            })
        }
    }

    pub(super) fn append_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let mut contacts = self.recognizer.ivars().contacts.borrow_mut();
        // Complete each gesture before hit-testing the next tap, even when
        // AppKit delivers several discrete taps in a single render interval.
        let samples = contacts
            .batches
            .pop_front()
            .unwrap_or_else(|| std::mem::take(&mut contacts.pending));
        if !contacts.batches.is_empty() || !contacts.pending.is_empty() {
            ctx.request_repaint();
        }
        let cancelled = samples
            .iter()
            .any(|sample| sample.phase == egui::TouchPhase::Cancel);
        if cancelled && self.primary.take().is_some() {
            // PointerGone leaves a pressed button active in egui.
            ctx.input_mut(|state| state.pointer = Default::default());
            input.events.push(egui::Event::PointerGone);
        }
        for sample in samples {
            append_sample(
                input,
                &mut self.primary,
                sample,
                ctx.zoom_factor(),
                !cancelled,
            );
        }
    }
}

fn append_sample(
    input: &mut egui::RawInput,
    primary: &mut Option<ContactId>,
    sample: Sample,
    zoom: f32,
    emulate_pointer: bool,
) {
    let pos = egui::Pos2::ZERO + sample.pos.to_vec2() / zoom;
    input.events.push(egui::Event::Touch {
        device_id: sample.id.device,
        id: sample.id.finger,
        phase: sample.phase,
        pos,
        force: None,
    });
    if !emulate_pointer {
        return;
    }
    if sample.phase == egui::TouchPhase::Start && primary.is_none() {
        *primary = Some(sample.id);
    }
    if *primary != Some(sample.id) {
        return;
    }
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: input.modifiers,
    };
    match sample.phase {
        egui::TouchPhase::Start => input
            .events
            .extend([egui::Event::PointerMoved(pos), button(true)]),
        egui::TouchPhase::Move => input.events.push(egui::Event::PointerMoved(pos)),
        egui::TouchPhase::End => {
            *primary = None;
            input
                .events
                .extend([button(false), egui::Event::PointerGone]);
        }
        egui::TouchPhase::Cancel => unreachable!("cancelled batches do not emulate a pointer"),
    }
}

#[cfg(test)]
pub(super) fn tap_events(pos: egui::Pos2, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    let mut input = egui::RawInput {
        modifiers,
        ..Default::default()
    };
    let mut primary = None;
    let id = ContactId {
        device: egui::TouchDeviceId(0),
        finger: egui::TouchId(0),
    };
    for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
        append_sample(
            &mut input,
            &mut primary,
            Sample { id, phase, pos },
            1.,
            true,
        );
    }
    input.events
}
