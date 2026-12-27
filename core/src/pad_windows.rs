//! Virtual Xbox 360 pad through the ViGEmBus driver.

use crate::{Error, Input};
use std::sync::mpsc::{Receiver, channel};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

// XInput flags, in the order of Input::buttons.
const FLAGS: [u16; 15] = [
    0x1000, 0x2000, 0x4000, 0x8000, // A B X Y
    0x0100, 0x0200, 0x0020, 0x0010, // LB RB back start
    0x0400, 0x0040, 0x0080, // guide L3 R3
    0x0001, 0x0002, 0x0004, 0x0008, // up down left right
];

pub struct Pad {
    target: Xbox360Wired<Client>,
    rumble: Receiver<(u8, u8)>,
}

impl Pad {
    pub fn new() -> Result<Self, Error> {
        let fail = |e: vigem_client::Error| format!("Cannot create a gamepad ({e}). Install the ViGEmBus driver, see README.");
        let client = Client::connect().map_err(fail)?;
        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        target.plugin().map_err(fail)?;
        target.wait_ready().map_err(fail)?;
        let (tx, rx) = channel();
        // The thread ends by itself when the pad is unplugged.
        target.request_notification().map_err(fail)?.spawn_thread(move |_, n| {
            let _ = tx.send((n.large_motor, n.small_motor));
        });
        Ok(Self { target, rumble: rx })
    }

    pub fn apply(&mut self, input: &Input) -> Result<(), Error> {
        let raw = FLAGS.iter().enumerate().filter(|(i, _)| input.pressed(*i)).fold(0, |a, (_, f)| a | f);
        let [lx, ly, rx, ry] = input.sticks.map(|v| v as i16 * 258);
        // XInput's Y axes point up.
        let pad = XGamepad {
            buttons: XButtons { raw },
            left_trigger: input.triggers[0],
            right_trigger: input.triggers[1],
            thumb_lx: lx,
            thumb_ly: -ly,
            thumb_rx: rx,
            thumb_ry: -ry,
        };
        self.target.update(&pad).map_err(|e| format!("Gamepad update failed: {e}").into())
    }

    pub fn rumble(&mut self) -> Result<Option<(u8, u8)>, Error> {
        Ok(self.rumble.try_iter().last())
    }
}
