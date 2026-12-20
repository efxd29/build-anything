//! Translasi input Android -> `gpui::PlatformInput`.
//!
//! Sentuh jari/stylus dikirim sebagai `PlatformInput::Touch`: core GPUI
//! sendiri mengenali tap menjadi mouse down/up, pan menjadi scroll +
//! momentum, dan long-press (lihat `Window::dispatch_touch_event` di
//! gpui-fast). Mengemulasi mouse manual di backend akan merusak scroll
//! container. Mouse fisik tetap dikirim sebagai event mouse + scroll wheel.

use std::time::{Duration, Instant};

use android_activity::input::{
    Axis, Button, KeyAction, KeyMapChar, Keycode, MetaState, MotionAction, ToolType,
};
use android_activity::{InputStatus, MainEvent};
use gpui::{
    point, px, Capslock, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource, TouchEvent, TouchId, TouchPhase,
};

use crate::state::{dispatch_input, SharedRef};

fn modifiers_from_meta(meta: MetaState) -> Modifiers {
    Modifiers {
        control: meta.ctrl_on(),
        alt: meta.alt_on(),
        shift: meta.shift_on(),
        platform: meta.meta_on(),
        function: meta.function_on(),
    }
}

fn logical_position(shared: &SharedRef, x: f32, y: f32) -> Point<Pixels> {
    let scale = shared.borrow().scale_factor.max(0.1);
    point(px(x / scale), px(y / scale))
}

fn mouse_button(button: Button) -> Option<MouseButton> {
    match button {
        Button::Primary => Some(MouseButton::Left),
        Button::Secondary => Some(MouseButton::Right),
        Button::Tertiary => Some(MouseButton::Middle),
        Button::Back => Some(MouseButton::Navigate(NavigationDirection::Back)),
        Button::Forward => Some(MouseButton::Navigate(NavigationDirection::Forward)),
        _ => None,
    }
}

fn click_count(shared: &SharedRef, position: Point<Pixels>) -> usize {
    let mut state = shared.borrow_mut();
    let now = Instant::now();
    let count = match state.last_mouse_click {
        Some((at, last_position, count))
            if now.duration_since(at) < Duration::from_millis(400)
                && (last_position.x - position.x).abs() < px(6.)
                && (last_position.y - position.y).abs() < px(6.) =>
        {
            count + 1
        }
        _ => 1,
    };
    state.last_mouse_click = Some((now, position, count));
    count
}

fn handle_mouse_motion(
    shared: &SharedRef,
    event: &android_activity::input::MotionEvent,
) -> InputStatus {
    let pointer = event.pointer_at_index(event.pointer_index());
    let position = logical_position(shared, pointer.x(), pointer.y());
    let modifiers = modifiers_from_meta(event.meta_state());
    {
        let mut state = shared.borrow_mut();
        state.mouse_position = position;
        state.modifiers = modifiers;
    }
    let button_state = event.button_state();
    let pressed_button = if button_state.primary() {
        Some(MouseButton::Left)
    } else if button_state.secondary() {
        Some(MouseButton::Right)
    } else if button_state.teriary() {
        Some(MouseButton::Middle)
    } else {
        None
    };

    let input = match event.action() {
        MotionAction::Down | MotionAction::PointerDown | MotionAction::ButtonPress => {
            let button = mouse_button(event.action_button())
                .or(pressed_button)
                .unwrap_or(MouseButton::Left);
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count: click_count(shared, position),
                first_mouse: false,
            })
        }
        MotionAction::Up | MotionAction::PointerUp | MotionAction::ButtonRelease => {
            let button = mouse_button(event.action_button()).unwrap_or(MouseButton::Left);
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count: shared
                    .borrow()
                    .last_mouse_click
                    .map(|(_, _, count)| count)
                    .unwrap_or(1),
            })
        }
        MotionAction::Scroll => PlatformInput::Scroll(ScrollEvent {
            position,
            // Sumbu scroll Android dalam satuan baris; tanda positif =
            // scroll ke atas, sama konvensinya dengan ScrollDelta::Lines.
            delta: ScrollDelta::Lines(point(
                pointer.axis_value(Axis::Hscroll),
                pointer.axis_value(Axis::Vscroll),
            )),
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        }),
        MotionAction::Move
        | MotionAction::HoverMove
        | MotionAction::HoverEnter
        | MotionAction::HoverExit => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        }),
        _ => return InputStatus::Unhandled,
    };
    dispatch_input(shared, input);
    InputStatus::Handled
}

fn handle_touch_motion(
    shared: &SharedRef,
    event: &android_activity::input::MotionEvent,
) -> InputStatus {
    let action = event.action();
    // Kumpulkan dulu (pointer_id, posisi, tekanan) agar borrow state tidak
    // dipegang saat dispatch ke GPUI.
    let pointers: Vec<(i32, Point<Pixels>, f32)> = event
        .pointers()
        .map(|pointer| {
            (
                pointer.pointer_id(),
                logical_position(shared, pointer.x(), pointer.y()),
                pointer.pressure(),
            )
        })
        .collect();
    if pointers.is_empty() {
        return InputStatus::Unhandled;
    }
    {
        let mut state = shared.borrow_mut();
        state.mouse_position = pointers[0].1;
        state.modifiers = modifiers_from_meta(event.meta_state());
    }

    let action_index = event
        .pointer_index()
        .min(event.pointer_count().saturating_sub(1));
    let action_pointer_id = event.pointer_at_index(action_index).pointer_id();

    let mut events: Vec<TouchEvent> = Vec::new();
    match action {
        MotionAction::Down | MotionAction::PointerDown => {
            let (pointer_id, position, pressure) = pointers
                .iter()
                .find(|(id, _, _)| *id == action_pointer_id)
                .copied()
                .unwrap_or(pointers[0]);
            let touch_id = {
                let mut state = shared.borrow_mut();
                let touch_id = state.next_touch_id;
                state.next_touch_id += 1;
                state.active_touches.insert(pointer_id, touch_id);
                touch_id
            };
            events.push(TouchEvent {
                id: TouchId(touch_id),
                phase: TouchPhase::Started,
                position,
                predicted_position: None,
                force: (pressure > 0.0).then_some(pressure.clamp(0.0, 1.0)),
            });
        }
        MotionAction::Move => {
            let state = shared.borrow();
            for (pointer_id, position, pressure) in &pointers {
                if let Some(touch_id) = state.active_touches.get(pointer_id) {
                    events.push(TouchEvent {
                        id: TouchId(*touch_id),
                        phase: TouchPhase::Moved,
                        position: *position,
                        predicted_position: None,
                        force: (*pressure > 0.0).then_some(pressure.clamp(0.0, 1.0)),
                    });
                }
            }
        }
        MotionAction::Up | MotionAction::PointerUp | MotionAction::Cancel => {
            let phase = if action == MotionAction::Cancel {
                TouchPhase::Cancelled
            } else {
                TouchPhase::Ended
            };
            // Cancel membatalkan semua pointer; Up/PointerUp hanya pointer
            // yang terangkat.
            let ending: Vec<(i32, Point<Pixels>, f32)> = if action == MotionAction::Cancel {
                pointers.clone()
            } else {
                pointers
                    .iter()
                    .filter(|(id, _, _)| *id == action_pointer_id)
                    .copied()
                    .collect()
            };
            for (pointer_id, position, pressure) in ending {
                let touch_id = shared.borrow_mut().active_touches.remove(&pointer_id);
                if let Some(touch_id) = touch_id {
                    events.push(TouchEvent {
                        id: TouchId(touch_id),
                        phase,
                        position,
                        predicted_position: None,
                        force: (pressure > 0.0).then_some(pressure.clamp(0.0, 1.0)),
                    });
                }
            }
            if action == MotionAction::Cancel {
                shared.borrow_mut().active_touches.clear();
            }
        }
        _ => return InputStatus::Unhandled,
    }

    for event in events {
        dispatch_input(shared, PlatformInput::Touch(event));
    }
    InputStatus::Handled
}

/// Nama key GPUI untuk keycode Android yang bukan karakter cetak.
fn named_key(keycode: Keycode) -> Option<&'static str> {
    Some(match keycode {
        Keycode::Del => "backspace",
        Keycode::ForwardDel => "delete",
        Keycode::Escape => "escape",
        Keycode::Enter | Keycode::NumpadEnter => "enter",
        Keycode::Tab => "tab",
        Keycode::Space => "space",
        Keycode::DpadLeft => "left",
        Keycode::DpadRight => "right",
        Keycode::DpadUp => "up",
        Keycode::DpadDown => "down",
        Keycode::PageUp => "pageup",
        Keycode::PageDown => "pagedown",
        Keycode::MoveHome => "home",
        Keycode::MoveEnd => "end",
        Keycode::Insert => "insert",
        Keycode::ShiftLeft | Keycode::ShiftRight => "shift",
        Keycode::CtrlLeft | Keycode::CtrlRight => "control",
        Keycode::AltLeft | Keycode::AltRight => "alt",
        Keycode::MetaLeft | Keycode::MetaRight => "platform",
        Keycode::F1 => "f1",
        Keycode::F2 => "f2",
        Keycode::F3 => "f3",
        Keycode::F4 => "f4",
        Keycode::F5 => "f5",
        Keycode::F6 => "f6",
        Keycode::F7 => "f7",
        Keycode::F8 => "f8",
        Keycode::F9 => "f9",
        Keycode::F10 => "f10",
        Keycode::F11 => "f11",
        Keycode::F12 => "f12",
        _ => return None,
    })
}

fn is_modifier_key(keycode: Keycode) -> bool {
    matches!(
        keycode,
        Keycode::ShiftLeft
            | Keycode::ShiftRight
            | Keycode::CtrlLeft
            | Keycode::CtrlRight
            | Keycode::AltLeft
            | Keycode::AltRight
            | Keycode::MetaLeft
            | Keycode::MetaRight
            | Keycode::CapsLock
    )
}

fn handle_key(shared: &SharedRef, event: &android_activity::input::KeyEvent) -> InputStatus {
    let keycode = event.key_code();
    let action = event.action();
    let modifiers = modifiers_from_meta(event.meta_state());
    let capslock = Capslock {
        on: event.meta_state().caps_lock_on(),
    };
    {
        let mut state = shared.borrow_mut();
        state.modifiers = modifiers;
        state.capslock = capslock;
    }

    // Tombol Back: serahkan ke handler GPUI bila aplikasi menyatakan
    // menangani back (set_back_enabled). Bila tidak, Unhandled agar sistem
    // melakukan perilaku default (activity selesai).
    if keycode == Keycode::Back {
        if action == KeyAction::Down {
            let inner = shared.borrow().primary_window_inner();
            if let Some(inner) = inner {
                let (enabled, handler) = {
                    let mut window = inner.borrow_mut();
                    (window.back_enabled, window.back_handler.take())
                };
                if enabled {
                    if let Some(mut handler) = handler {
                        handler();
                        inner.borrow_mut().back_handler = Some(handler);
                        return InputStatus::Handled;
                    }
                } else if let Some(handler) = handler {
                    inner.borrow_mut().back_handler = Some(handler);
                }
            }
        }
        return InputStatus::Unhandled;
    }

    if is_modifier_key(keycode) {
        dispatch_input(
            shared,
            PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                modifiers,
                capslock,
            }),
        );
        return InputStatus::Handled;
    }

    // Karakter dari KeyCharacterMap perangkat (layout fisik/IME), fallback
    // nama key untuk tombol non-cetak.
    let key_char: Option<String> = {
        let app = shared.borrow().app.clone();
        app.device_key_character_map(event.device_id())
            .ok()
            .and_then(|map| map.get(keycode, event.meta_state()).ok())
            .and_then(|mapped| match mapped {
                KeyMapChar::Unicode(ch) if !ch.is_control() => Some(ch.to_string()),
                _ => None,
            })
    };
    let key = match (named_key(keycode), &key_char) {
        (Some(name), _) => name.to_string(),
        (None, Some(ch)) => ch.to_lowercase(),
        (None, None) => return InputStatus::Unhandled,
    };
    // key_char hanya untuk input teks: jangan kirim saat modifier perintah
    // ditekan, dan untuk enter/tab/space GPUI menurunkan sendiri.
    let key_char = if modifiers.control || modifiers.alt || modifiers.platform {
        None
    } else {
        key_char.filter(|ch| !matches!(ch.as_str(), "\n" | "\t" | " "))
    };
    let keystroke = Keystroke {
        modifiers,
        key,
        key_char,
    };

    match action {
        KeyAction::Down => {
            dispatch_input(
                shared,
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: event.repeat_count() > 0,
                    prefer_character_input: false,
                }),
            );
            InputStatus::Handled
        }
        KeyAction::Up => {
            dispatch_input(shared, PlatformInput::KeyUp(KeyUpEvent { keystroke }));
            InputStatus::Handled
        }
        _ => InputStatus::Unhandled,
    }
}

/// Proses semua input yang antre. Dipanggil saat `MainEvent::InputAvailable`.
pub fn process_input(shared: &SharedRef) {
    let app = shared.borrow().app.clone();
    let Ok(mut iter) = app.input_events_iter() else {
        return;
    };
    loop {
        let shared = shared.clone();
        let more = iter.next(|event| match event {
            android_activity::input::InputEvent::MotionEvent(motion) => {
                let tool = motion.pointer_at_index(motion.pointer_index()).tool_type();
                if tool == ToolType::Mouse {
                    handle_mouse_motion(&shared, motion)
                } else {
                    handle_touch_motion(&shared, motion)
                }
            }
            android_activity::input::InputEvent::KeyEvent(key) => handle_key(&shared, key),
            // TextEvent/TextAction hanya dari GameActivity; NativeActivity
            // mengirim teks IME sebagai key event.
            _ => InputStatus::Unhandled,
        });
        if !more {
            break;
        }
    }
}

/// Penanda agar `MainEvent` terpakai di modul ini (event loop yang memilah).
#[allow(dead_code)]
fn _main_event_marker(_: &MainEvent) {}
