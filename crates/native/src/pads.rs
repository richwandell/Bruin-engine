//! Gamepads, laid out as a browser's "standard" mapping.

use gilrs::{Axis, Button, Gilrs, MappingSource};
use rquickjs::{Array, Ctx, Function, Object, Result};
use std::cell::RefCell;

/// In the order of `Gamepad.buttons`.
const BUTTONS: [Button; 17] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::Mode,
];

/// `Gamepad.axes`, with whether each is upside down from a browser's.
const AXES: [(Axis, f32); 4] = [
    (Axis::LeftStickX, 1.0),
    (Axis::LeftStickY, -1.0),
    (Axis::RightStickX, 1.0),
    (Axis::RightStickY, -1.0),
];

fn read<'js>(ctx: &Ctx<'js>, gilrs: &mut Gilrs) -> Result<Array<'js>> {
    // The state only changes as events are taken.
    while gilrs.next_event().is_some() {}
    let pads = Array::new(ctx.clone())?;
    for (at, (id, pad)) in gilrs.gamepads().enumerate() {
        let object = Object::new(ctx.clone())?;
        object.set("index", usize::from(id))?;
        object.set("id", pad.name())?;
        object.set("standard", pad.mapping_source() != MappingSource::None)?;
        let buttons = BUTTONS.map(|button| {
            // How far for a trigger, and otherwise all or nothing.
            let analog = pad.button_data(button).map_or(0.0, |data| data.value());
            analog.max(f32::from(u8::from(pad.is_pressed(button))))
        });
        let analog_triggers = [6, 7].map(|i| {
            pad.button_data(BUTTONS[i])
                .map_or(buttons[i], |data| data.value())
        });
        let values = Array::new(ctx.clone())?;
        for (i, value) in buttons.into_iter().enumerate() {
            let value = match i {
                6 | 7 => analog_triggers[i - 6],
                _ => value,
            };
            values.set(i, value)?;
        }
        object.set("buttons", values)?;
        let axes = Array::new(ctx.clone())?;
        for (i, (axis, way)) in AXES.into_iter().enumerate() {
            axes.set(i, pad.value(axis) * way)?;
        }
        object.set("axes", axes)?;
        pads.set(at, object)?;
    }
    Ok(pads)
}

pub fn install<'js>(ctx: &Ctx<'js>, host: &Object<'js>) -> Result<()> {
    let gilrs = match Gilrs::new() {
        Ok(gilrs) => Some(gilrs),
        Err(error) => {
            eprintln!("warning: gamepads cannot be read: {error}");
            None
        }
    };
    let gilrs = RefCell::new(gilrs);
    host.set(
        "gamepads",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>| -> Result<Array<'js>> {
            match gilrs.borrow_mut().as_mut() {
                Some(gilrs) => read(&ctx, gilrs),
                None => Array::new(ctx),
            }
        })?,
    )
}
