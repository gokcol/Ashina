//! Keep AppKit's automatic title-bar dragging off over tabs. Only hand off a
//! gesture once the toolbar has established ownership of the initial press.
use block2::RcBlock;
use eframe::egui;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType, NSView, NSWindow};
use objc2_foundation::{MainThreadMarker, NSPoint};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, ptr::NonNull, rc::Rc, time::Duration};

#[derive(Default, PartialEq, Debug)]
enum Motion {
    #[default]
    Idle,
    Native(MouseDrag),
    Pointer,
}

#[derive(Debug, PartialEq)]
enum MouseDrag {
    Awaiting { origin: NSPoint, grab: NSPoint },
    System,
    Manual { grab: NSPoint },
}

impl MouseDrag {
    // Decide on the first actual movement. Do not wait on a timeout and
    // then apply the entire distance travelled while waiting in one frame.
    fn fallback(&mut self, origin: NSPoint, pointer: NSPoint) -> Option<NSPoint> {
        let grab = match *self {
            Self::System => return None,
            Self::Awaiting {
                origin: initial, ..
            } if initial != origin => {
                *self = Self::System;
                return None;
            }
            Self::Awaiting { grab, .. } | Self::Manual { grab } => grab,
        };
        let next = NSPoint::new(pointer.x - grab.x, pointer.y - grab.y);
        if next == origin {
            return None;
        }
        *self = Self::Manual { grab };
        Some(next)
    }
}

pub(in crate::desktop) struct MacDrag {
    window: Retained<NSWindow>,
    monitor: Option<Retained<AnyObject>>,
    down: Rc<Cell<Option<Retained<NSEvent>>>>,
    motion: Motion,
}

impl MacDrag {
    pub(in crate::desktop) fn install(handle: &impl HasWindowHandle) -> Option<Self> {
        let _main = MainThreadMarker::new()?;
        let handle = handle.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        // SAFETY: The borrowed AppKit handle keeps the NSView alive during this call.
        let window = unsafe { appkit.ns_view.cast::<NSView>().as_ref() }.window()?;
        // The benchmark has a real title bar above the document strip and
        // filters physical input from the canvas. Leave its title bar to AppKit.
        #[cfg(test)]
        if !window
            .styleMask()
            .contains(objc2_app_kit::NSWindowStyleMask::FullSizeContentView)
        {
            debug_assert!(window.isMovable());
            return None;
        }
        window.setMovable(false);
        window.setMovableByWindowBackground(false);

        // currentEvent at redraw time may be a mouseDragged or a timer event.
        // AppKit requires the original mouseDown. Observe only our own window's
        // left button and always forward the event unchanged to winit.
        let down = Rc::new(Cell::new(None));
        let pending = down.clone();
        let target = window.clone();
        let observe = RcBlock::new(move |raw: NonNull<NSEvent>| {
            // SAFETY: The local monitor runs on the main thread. AppKit owns
            // the event throughout this callback. Retain it across redraws.
            let event = unsafe { raw.as_ref() };
            if event.windowNumber() == target.windowNumber() {
                // A new press can arrive before the next repaint after mouseUp.
                if target.isMovable() {
                    target.setMovable(false);
                }
                pending.set(if event.r#type() == NSEventType::LeftMouseDown {
                    unsafe { Retained::retain(raw.as_ptr()) }
                } else {
                    None
                });
            }
            raw.as_ptr()
        });
        // SAFETY: The monitor returns its input event and is removed on drop.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp,
                &observe,
            )
        };
        Some(Self {
            window,
            monitor,
            down,
            motion: Motion::Idle,
        })
    }

    pub(in crate::desktop) fn update(&mut self, ctx: &egui::Context, requested: bool) {
        if self.motion == Motion::Idle && !requested {
            return;
        }
        let (enabled, held, touch) = ctx.input(|i| {
            (
                i.focused && !i.viewport().fullscreen.unwrap_or(false),
                i.pointer.primary_down(),
                i.any_touches(),
            )
        });
        if let Motion::Native(drag) = &mut self.motion {
            // performWindowDragWithEvent returns immediately and AppKit may
            // swallow mouseUp. egui's pointer was cleared at handoff, so use
            // the physical button state until the window server is finished.
            if enabled && self.window.isMovable() && NSEvent::pressedMouseButtons() & 1 != 0 {
                let delay = if *drag == MouseDrag::System {
                    32
                } else {
                    if let Some(next) =
                        drag.fallback(self.window.frame().origin, NSEvent::mouseLocation())
                    {
                        self.window.setFrameOrigin(next);
                    }
                    8
                };
                ctx.request_repaint_after(Duration::from_millis(delay));
                return;
            }
            self.window.setMovable(false);
            self.motion = Motion::Idle;
        }
        if !enabled || !held {
            self.motion = Motion::Idle;
            return;
        }
        if requested {
            if let Some(event) = self.down.take().filter(|_| !touch) {
                let origin = self.window.frame().origin;
                let press = self.window.convertPointToScreen(event.locationInWindow());
                self.motion = Motion::Native(MouseDrag::Awaiting {
                    origin,
                    grab: NSPoint::new(press.x - origin.x, press.y - origin.y),
                });
                self.window.setMovable(true);
                self.window.performWindowDragWithEvent(&event);
                super::finish_native_drag(ctx);
                return;
            }
            // Direct touch has no native mouseDown. The same path works if
            // the system could not install a local event monitor.
            self.motion = Motion::Pointer;
        }
        if self.motion == Motion::Pointer
            && let Some(offset) = pointer_offset(ctx)
        {
            let origin = self.window.frame().origin;
            self.window.setFrameOrigin(NSPoint::new(
                origin.x + f64::from(offset.x),
                origin.y - f64::from(offset.y),
            ));
        }
    }
}

// Positions are relative to the moving view. Applying a stale sample twice
// would move the window again even when the finger has stopped.
fn pointer_offset(ctx: &egui::Context) -> Option<egui::Vec2> {
    let zoom = ctx.zoom_factor();
    ctx.input(|i| {
        let origin = i.pointer.press_origin()?;
        let current = i.events.iter().rev().find_map(|event| match event {
            egui::Event::PointerMoved(pos) => Some(*pos),
            _ => None,
        })?;
        let delta = (current - origin) * zoom;
        (delta.is_finite() && delta != egui::Vec2::ZERO).then_some(delta)
    })
}

impl Drop for MacDrag {
    fn drop(&mut self) {
        if let Some(token) = self.monitor.take() {
            // SAFETY: Exactly the token returned by AppKit, removed once.
            unsafe { NSEvent::removeMonitor(&token) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_drag_owns_motion_even_after_returning_to_start() {
        let origin = NSPoint::new(-800., 100.);
        let grab = NSPoint::new(85., 510.);
        let mut drag = MouseDrag::Awaiting { origin, grab };
        assert_eq!(drag.fallback(origin, NSPoint::new(-715., 610.)), None);
        let pointer = NSPoint::new(-690., 630.);
        assert_eq!(drag.fallback(NSPoint::new(-775., 120.), pointer), None);
        assert_eq!(drag, MouseDrag::System);
        assert_eq!(drag.fallback(origin, pointer), None);
    }

    #[test]
    fn stationary_press_and_release_never_move_the_window() {
        let origin = NSPoint::new(15.5, 22.);
        let grab = NSPoint::new(140., 600.);
        let mut drag = MouseDrag::Awaiting { origin, grab };
        for _ in 0..25 {
            assert_eq!(drag.fallback(origin, NSPoint::new(155.5, 622.)), None);
            assert_eq!(drag, MouseDrag::Awaiting { origin, grab });
        }
    }

    #[test]
    fn first_pixel_and_later_steps_follow_the_same_grab_point_across_screens() {
        let origin = NSPoint::new(3., 90.);
        let grab = NSPoint::new(140., 600.);
        let mut drag = MouseDrag::Awaiting { origin, grab };
        let mut current = origin;
        for step in 1..=400 {
            let dx = f64::from(step) * 0.5;
            let pointer = NSPoint::new(143. - dx, 690. + dx);
            let moved = drag.fallback(current, pointer).unwrap();
            assert_eq!(moved.x - current.x, -0.5);
            assert_eq!(moved.y - current.y, 0.5);
            assert_eq!(drag.fallback(moved, pointer), None);
            current = moved;
        }
    }

    #[test]
    fn touch_offset_uses_only_fresh_samples_and_respects_zoom() {
        use egui::{Event, PointerButton, RawInput, pos2, vec2};
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.5);
        let frame = |events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |_| {},
            );
            pointer_offset(&ctx)
        };
        let start = pos2(120., 18.);
        let down = Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        };
        assert_eq!(frame(vec![Event::PointerMoved(start), down]), None);
        assert_eq!(
            frame(vec![
                Event::PointerMoved(start + vec2(4., 2.)),
                Event::PointerMoved(start + vec2(20., -12.))
            ]),
            Some(vec2(30., -18.))
        );
        assert_eq!(frame(vec![]), None);
        assert_eq!(frame(vec![Event::PointerMoved(start)]), None);
    }
}
