//! macOS only lets Apple-approved software create a virtual gamepad, so the controller
//! presses keyboard keys instead. No rumble.

use crate::{Error, Input};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

// macOS virtual key codes (independent of keyboard layout).
const BUTTONS: [Option<u32>; 15] = [
    Some(49), Some(7), Some(6), Some(8), // cross=Space circle=X square=Z triangle=C
    Some(12), Some(14), Some(48), Some(53), // L1=Q R1=E share=Tab options=Esc
    None, Some(9), Some(11), // home=none L3=V R3=B
    Some(126), Some(125), Some(123), Some(124), // d-pad=arrows
];
// (stick axis, sign, key): left stick WASD, right stick IJKL.
const STICKS: [(usize, i8, u32); 8] = [
    (0, -1, 0), (0, 1, 2), (1, -1, 13), (1, 1, 1),
    (2, -1, 38), (2, 1, 37), (3, -1, 34), (3, 1, 40),
];
const TRIGGERS: [u32; 2] = [56, 3]; // L2=Shift R2=F

pub struct Pad {
    enigo: Enigo,
    held: Vec<u32>,
}

impl Pad {
    pub fn new() -> Result<Self, Error> {
        let enigo = Enigo::new(&Settings::default()).map_err(|e| {
            format!("Cannot press keys ({e}). Allow PhonePad under System Settings, Privacy & Security, Accessibility.")
        })?;
        Ok(Self { enigo, held: Vec::new() })
    }

    pub fn apply(&mut self, input: &Input) -> Result<(), Error> {
        let buttons = BUTTONS.iter().enumerate().filter(|(i, _)| input.pressed(*i)).filter_map(|(_, k)| *k);
        let sticks = STICKS
            .iter()
            .filter(|(axis, sign, _)| i16::from(input.sticks[*axis]) * i16::from(*sign) > 50)
            .map(|s| s.2);
        let triggers = TRIGGERS.iter().zip(input.triggers).filter(|(_, v)| *v > 127).map(|(k, _)| *k);
        let want: Vec<u32> = buttons.chain(sticks).chain(triggers).collect();

        for &k in self.held.iter().filter(|k| !want.contains(k)) {
            self.enigo.key(Key::Other(k), Direction::Release)?;
        }
        for &k in want.iter().filter(|k| !self.held.contains(k)) {
            self.enigo.key(Key::Other(k), Direction::Press)?;
        }
        self.held = want;
        Ok(())
    }

    pub fn rumble(&mut self) -> Result<Option<(u8, u8)>, Error> {
        Ok(None)
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        for &k in &self.held {
            let _ = self.enigo.key(Key::Other(k), Direction::Release);
        }
    }
}
