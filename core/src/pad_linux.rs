//! Virtual Xbox 360 pad through uinput: games and Steam recognise it without any mapping.

use crate::{Error, Input};
use evdev::uinput::VirtualDevice;
use evdev::{AbsInfo, AbsoluteAxisCode as Abs, AttributeSet, BusType, EventSummary, EventType};
use evdev::{FFEffectCode, FFEffectKind, InputEvent, InputId, KeyCode, UInputCode, UinputAbsSetup};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

// Order of the first 11 bits of Input::buttons. Codes follow the Linux xpad driver,
// where the left face button is 0x133 and the top one 0x134.
const KEYS: [KeyCode; 11] = [
    KeyCode::BTN_SOUTH, KeyCode::BTN_EAST, KeyCode::BTN_NORTH, KeyCode::BTN_WEST,
    KeyCode::BTN_TL, KeyCode::BTN_TR, KeyCode::BTN_SELECT, KeyCode::BTN_START,
    KeyCode::BTN_MODE, KeyCode::BTN_THUMBL, KeyCode::BTN_THUMBR,
];
const AXES: [Abs; 8] = [
    Abs::ABS_X, Abs::ABS_Y, Abs::ABS_RX, Abs::ABS_RY,
    Abs::ABS_Z, Abs::ABS_RZ, Abs::ABS_HAT0X, Abs::ABS_HAT0Y,
];

struct Effect {
    motors: (u8, u8),
    length: u16,
    /// None: stopped. Some(None): until stopped. Some(Some(t)): until t.
    playing: Option<Option<Instant>>,
}

pub struct Pad {
    dev: VirtualDevice,
    effects: HashMap<u16, Effect>,
    last_rumble: (u8, u8),
}

impl Pad {
    pub fn new() -> Result<Self, Error> {
        let build = || -> std::io::Result<VirtualDevice> {
            let mut b = VirtualDevice::builder()?
                .name("Microsoft X-Box 360 pad")
                .input_id(InputId::new(BusType::BUS_USB, 0x045e, 0x028e, 0x0110))
                .with_keys(&AttributeSet::from_iter(KEYS))?
                .with_ff(&AttributeSet::from_iter([FFEffectCode::FF_RUMBLE]))?
                .with_ff_effects_max(16);
            for (i, axis) in AXES.into_iter().enumerate() {
                let (min, max) = match i { 0..=3 => (-32768, 32767), 4..=5 => (0, 255), _ => (-1, 1) };
                b = b.with_absolute_axis(&UinputAbsSetup::new(axis, AbsInfo::new(0, min, max, 0, 0, 0)))?;
            }
            b.build()
        };
        let dev = build().map_err(|e| format!("Cannot create a gamepad through /dev/uinput ({e}). See README, Linux setup."))?;
        // SAFETY: the descriptor is owned by `dev` and stays open for both calls.
        unsafe {
            let fd = dev.as_raw_fd();
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(Self { dev, effects: HashMap::new(), last_rumble: (0, 0) })
    }

    pub fn apply(&mut self, input: &Input) -> Result<(), Error> {
        let dir = |plus, minus| input.pressed(plus) as i32 - input.pressed(minus) as i32;
        let [lx, ly, rx, ry] = input.sticks.map(|v| v as i32 * 258);
        let [l2, r2] = input.triggers.map(i32::from);
        let values = [lx, ly, rx, ry, l2, r2, dir(14, 13), dir(12, 11)];
        let events: Vec<InputEvent> = KEYS
            .iter()
            .enumerate()
            .map(|(i, k)| InputEvent::new(EventType::KEY.0, k.0, input.pressed(i) as i32))
            .chain(AXES.iter().zip(values).map(|(a, v)| InputEvent::new(EventType::ABSOLUTE.0, a.0, v)))
            .collect();
        Ok(self.dev.emit(&events)?) // the kernel drops unchanged values
    }

    /// Answers force-feedback requests from games. Returns the motor levels when they change.
    /// A game blocks while uploading an effect, so this has to be called often.
    pub fn rumble(&mut self) -> Result<Option<(u8, u8)>, Error> {
        let events: Vec<InputEvent> = match self.dev.fetch_events() {
            Ok(events) => events.collect(),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        for event in events {
            match event.destructure() {
                EventSummary::UInput(request, UInputCode::UI_FF_UPLOAD, _) => {
                    let mut upload = self.dev.process_ff_upload(request)?;
                    let data = upload.effect();
                    if let FFEffectKind::Rumble { strong_magnitude, weak_magnitude } = data.kind {
                        let id = upload.effect_id() as u16;
                        let playing = self.effects.get(&id).and_then(|e| e.playing);
                        let motors = ((strong_magnitude >> 8) as u8, (weak_magnitude >> 8) as u8);
                        self.effects.insert(id, Effect { motors, length: data.replay.length, playing });
                        upload.set_retval(0);
                    } else {
                        upload.set_retval(-libc::EINVAL);
                    }
                }
                EventSummary::UInput(request, UInputCode::UI_FF_ERASE, _) => {
                    let erase = self.dev.process_ff_erase(request)?;
                    self.effects.remove(&(erase.effect_id() as u16));
                }
                EventSummary::ForceFeedback(_, code, repeat) => {
                    if let Some(effect) = self.effects.get_mut(&code.0) {
                        effect.playing = (repeat > 0).then(|| {
                            // length 0 means "until stopped"
                            (effect.length > 0).then(|| {
                                Instant::now() + Duration::from_millis(effect.length as u64) * repeat.min(1000) as u32
                            })
                        });
                    }
                }
                _ => {}
            }
        }
        let now = Instant::now();
        let level = self
            .effects
            .values()
            .filter(|e| matches!(e.playing, Some(end) if end.is_none_or(|t| t > now)))
            .fold((0, 0), |a: (u8, u8), e| (a.0.max(e.motors.0), a.1.max(e.motors.1)));
        if level == self.last_rumble {
            return Ok(None);
        }
        self.last_rumble = level;
        Ok(Some(level))
    }
}
