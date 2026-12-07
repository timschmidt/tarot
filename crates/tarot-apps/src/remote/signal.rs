//! Infrared signals: what a button means, and the flashes that say it.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Protocol {
    #[serde(rename = "NEC")]
    Nec,
    /// NEC whose second address and command bytes are free.
    #[serde(rename = "NECext")]
    NecFree,
    #[serde(rename = "NEC42")]
    Nec42,
    #[serde(rename = "NEC42ext")]
    Nec42Free,
    Samsung32,
    #[serde(rename = "RC5")]
    Rc5,
    #[serde(rename = "RC5X")]
    Rc5x,
    #[serde(rename = "RC6")]
    Rc6,
    #[serde(rename = "SIRC")]
    Sirc12,
    #[serde(rename = "SIRC15")]
    Sirc15,
    #[serde(rename = "SIRC20")]
    Sirc20,
    Kaseikyo,
    #[serde(rename = "RCA")]
    Rca,
    Pioneer,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Signal {
    Coded {
        protocol: Protocol,
        address: u32,
        command: u32,
    },
    /// Flashes and pauses in microseconds, from a flash to a flash.
    Recorded { carrier: u32, times: Vec<u32> },
}

/// Flashes to send in one go, and the pause after them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    pub times: Vec<u32>,
    pub pause: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Flashes {
    pub carrier: u32,
    pub frames: Vec<Frame>,
}

/// The kernel takes this much at a time.
const MOST_TIMES: usize = 1023;
const LONGEST: u32 = 450_000;

impl Protocol {
    pub fn named(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }
}

/// Bits that differ in the length of a flash or of a pause, the lowest first.
struct Lengths {
    start: &'static [u32],
    zero: (u32, u32),
    one: (u32, u32),
    /// The end of the last bit, for those that differ in the pause.
    stop: Option<u32>,
    /// From the start of one frame to the start of the next.
    period: u32,
}

impl Lengths {
    fn frame(&self, value: u64, bits: u32) -> Frame {
        let mut times = self.start.to_vec();
        for bit in 0..bits {
            let (flash, pause) = if value >> bit & 1 == 1 {
                self.one
            } else {
                self.zero
            };
            times.extend([flash, pause]);
        }
        match self.stop {
            Some(stop) => times.push(stop),
            None => {
                times.pop();
            }
        }
        let pause = self.period.saturating_sub(times.iter().sum()).max(8000);
        Frame { times, pause }
    }
}

const NEC: Lengths = Lengths {
    start: &[9000, 4500],
    zero: (560, 560),
    one: (560, 1690),
    stop: Some(560),
    period: 110_000,
};
const SAMSUNG: Lengths = Lengths {
    start: &[4500, 4500],
    ..NEC
};
const SONY: Lengths = Lengths {
    start: &[2400, 600],
    zero: (600, 600),
    one: (1200, 600),
    stop: None,
    period: 45_000,
};
const KASEIKYO: Lengths = Lengths {
    start: &[3456, 1728],
    zero: (432, 432),
    one: (432, 1296),
    stop: Some(432),
    period: 130_000,
};
const RCA: Lengths = Lengths {
    start: &[4000, 4000],
    zero: (500, 1000),
    one: (500, 2000),
    stop: Some(500),
    period: 64_000,
};
const PIONEER: Lengths = Lengths {
    start: &[8500, 4225],
    zero: (500, 500),
    one: (500, 1500),
    stop: Some(500),
    period: 90_000,
};

/// Halves of bits, on or off, as flashes and pauses.
fn halves(levels: &[bool], unit: u32) -> Vec<u32> {
    let mut times: Vec<u32> = Vec::new();
    let mut last = false;
    for level in levels {
        if times.is_empty() && !level {
            continue;
        }
        match times.last_mut() {
            Some(time) if last == *level => *time += unit,
            _ => times.push(unit),
        }
        last = *level;
    }
    if times.len() % 2 == 0 {
        times.pop();
    }
    times
}

fn low(value: u32) -> u64 {
    u64::from(value & 0xff)
}

impl Signal {
    /// `press` counts presses: some protocols tell a new one from a held button.
    pub fn flashes(&self, press: u32) -> Flashes {
        let (protocol, address, command) = match self {
            Self::Coded {
                protocol,
                address,
                command,
            } => (*protocol, *address, *command),
            Self::Recorded { carrier, times } => {
                return Flashes {
                    carrier: *carrier,
                    frames: split(times),
                };
            }
        };
        let toggle = press % 2 == 1;
        let inverted = |value: u32| value ^ 0xff;
        let (carrier, frame, times) = match protocol {
            Protocol::Nec | Protocol::Samsung32 | Protocol::Pioneer => {
                let second = if protocol == Protocol::Samsung32 {
                    address
                } else {
                    inverted(address)
                };
                let value = low(address)
                    | low(second) << 8
                    | low(command) << 16
                    | low(inverted(command)) << 24;
                match protocol {
                    Protocol::Samsung32 => (38_000, SAMSUNG.frame(value, 32), 1),
                    Protocol::Pioneer => (40_000, PIONEER.frame(value, 32), 2),
                    _ => (38_000, NEC.frame(value, 32), 1),
                }
            }
            Protocol::NecFree => {
                let value = u64::from(address & 0xffff) | u64::from(command & 0xffff) << 16;
                (38_000, NEC.frame(value, 32), 1)
            }
            Protocol::Nec42 => {
                let address = u64::from(address & 0x1fff);
                let value = address
                    | (address ^ 0x1fff) << 13
                    | low(command) << 26
                    | low(inverted(command)) << 34;
                (38_000, NEC.frame(value, 42), 1)
            }
            Protocol::Nec42Free => {
                let value = u64::from(address & 0x3ff_ffff) | u64::from(command & 0xffff) << 26;
                (38_000, NEC.frame(value, 42), 1)
            }
            Protocol::Sirc12 | Protocol::Sirc15 | Protocol::Sirc20 => {
                let bits = match protocol {
                    Protocol::Sirc12 => 5,
                    Protocol::Sirc15 => 8,
                    _ => 13,
                };
                let address = u64::from(address) & ((1 << bits) - 1);
                // Sony devices want to see it three times.
                (
                    40_000,
                    SONY.frame(u64::from(command & 0x7f) | address << 7, 7 + bits),
                    3,
                )
            }
            Protocol::Kaseikyo => (37_000, KASEIKYO.frame(kaseikyo(address, command), 48), 1),
            Protocol::Rca => {
                let (address, command) = (u64::from(address & 0xf), low(command));
                let value = address | command << 4 | (address ^ 0xf) << 12 | (command ^ 0xff) << 16;
                (38_000, RCA.frame(value, 24), 1)
            }
            Protocol::Rc5 | Protocol::Rc5x => (36_000, rc5(protocol, address, command, toggle), 1),
            Protocol::Rc6 => (36_000, rc6(address, command, toggle), 1),
        };
        Flashes {
            carrier,
            frames: vec![frame; times],
        }
    }

    /// Protocol, address and command as hexadecimal numbers.
    pub fn coded(protocol: &str, address: &str, command: &str) -> Option<Self> {
        Some(Self::Coded {
            protocol: Protocol::named(protocol)?,
            address: u32::from_str_radix(address, 16).ok()?,
            command: u32::from_str_radix(command, 16).ok()?,
        })
    }

    pub fn recorded(carrier: u32, mut times: Vec<u32>) -> Option<Self> {
        if times.len() % 2 == 0 {
            times.pop();
        }
        let sane = (20_000..=60_000).contains(&carrier)
            && (3..=4000).contains(&times.len())
            && times.iter().all(|time| (1..=500_000).contains(time));
        sane.then_some(Self::Recorded { carrier, times })
    }

    /// The hexadecimal "Pronto" form that remote forums use.
    pub fn pronto(text: &str) -> Result<Self> {
        let words: Vec<u32> = text
            .split_whitespace()
            .map(|word| u32::from_str_radix(word, 16).context("This is not a Pronto code"))
            .collect::<Result<_>>()?;
        let [0, unit, once, repeat, rest @ ..] = &words[..] else {
            bail!("Only learned Pronto codes are supported, which begin with 0000");
        };
        ensure!(*unit > 0, "The Pronto code has no carrier");
        let (once, repeat) = (*once as usize * 2, *repeat as usize * 2);
        ensure!(
            rest.len() == once + repeat && !rest.is_empty(),
            "The Pronto code is cut off"
        );
        let period = f64::from(*unit) * 0.241_246;
        let pulses = if once > 0 { &rest[..once] } else { rest };
        let times = pulses
            .iter()
            .map(|count| (f64::from(*count) * period).round() as u32)
            .collect();
        Self::recorded((1e6 / period) as u32, times).context("The Pronto code is damaged")
    }
}

/// Panasonic's 48 bits, with a check of the maker and one of the rest.
fn kaseikyo(address: u32, command: u32) -> u64 {
    let byte = |value: u32| value & 0xff;
    let vendor = address >> 8 & 0xffff;
    let check = byte(vendor) ^ byte(vendor >> 8);
    let check = (check ^ check >> 4) & 0xf;
    let mut data = [
        byte(vendor),
        byte(vendor >> 8),
        check | (address >> 4 & 0xf) << 4,
        address & 0xf | (command & 0xf) << 4,
        (address >> 24 & 3) << 6 | command >> 4 & 0x3f,
        0,
    ];
    data[5] = data[2] ^ data[3] ^ data[4];
    data.iter()
        .rev()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn rc5(protocol: Protocol, address: u32, command: u32, toggle: bool) -> Frame {
    // The second start bit is the seventh bit of the command, upside down.
    let second = u32::from(protocol == Protocol::Rc5 && command & 0x40 == 0);
    let value =
        1 << 13 | second << 12 | u32::from(toggle) << 11 | (address & 0x1f) << 6 | command & 0x3f;
    let levels: Vec<bool> = (0..14)
        .rev()
        .flat_map(|bit| {
            let one = value >> bit & 1 == 1;
            [!one, one]
        })
        .collect();
    let times = halves(&levels, 889);
    let pause = 113_778 - times.iter().sum::<u32>();
    Frame { times, pause }
}

fn rc6(address: u32, command: u32, toggle: bool) -> Frame {
    let mut levels = vec![true; 6];
    levels.extend([false; 2]);
    let mut bit = |one: bool, width: usize| {
        levels.extend(std::iter::repeat_n(one, width));
        levels.extend(std::iter::repeat_n(!one, width));
    };
    bit(true, 1);
    for _ in 0..3 {
        bit(false, 1);
    }
    bit(toggle, 2);
    let value = (address & 0xff) << 8 | command & 0xff;
    for at in (0..16).rev() {
        bit(value >> at & 1 == 1, 1);
    }
    let times = halves(&levels, 444);
    let pause = 106_667 - times.iter().sum::<u32>();
    Frame { times, pause }
}

/// Cut a long recording at its longest pauses.
fn split(times: &[u32]) -> Vec<Frame> {
    let mut frames = Vec::new();
    let mut rest = times;
    while !rest.is_empty() {
        let mut length = 0;
        let mut total = 0;
        while length < rest.len().min(MOST_TIMES) && total + rest[length] <= LONGEST {
            total += rest[length];
            length += 1;
        }
        if length == rest.len() {
            frames.push(Frame {
                times: rest.to_vec(),
                pause: 40_000,
            });
            break;
        }
        // Flashes have even places; a pause follows each.
        let pauses = (1..=length.min(rest.len() - 1)).step_by(2);
        let Some(cut) = pauses.max_by_key(|at| rest[*at]) else {
            break;
        };
        frames.push(Frame {
            times: rest[..cut].to_vec(),
            pause: rest[cut],
        });
        rest = &rest[cut + 1..];
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coded(protocol: &str, address: &str, command: &str) -> Flashes {
        Signal::coded(protocol, address, command)
            .unwrap()
            .flashes(0)
    }

    /// Reads bits back from the lengths of pauses, or of flashes.
    fn bits(times: &[u32], flashes: bool, limit: u32) -> u64 {
        let first = if flashes { 2 } else { 3 };
        let ones = times[first..].iter().step_by(2).enumerate();
        ones.fold(0, |value, (at, time)| {
            value | u64::from(*time > limit) << at
        })
    }

    #[test]
    fn nec_and_its_relatives_have_their_published_form() {
        let nec = coded("NEC", "4", "8");
        assert_eq!(nec.carrier, 38_000);
        let frame = &nec.frames[0];
        assert_eq!(frame.times.len(), 2 + 64 + 1);
        assert_eq!(frame.times[..4], [9000, 4500, 560, 560]);
        assert_eq!(frame.times.iter().sum::<u32>() + frame.pause, 110_000);
        // LG's power button, as every list has it: 0x20DF10EF, highest bit first.
        assert_eq!(
            (bits(&frame.times, false, 1000) as u32).reverse_bits(),
            0x20DF_10EF
        );
        // Anker Nebula Capsule II's Home, as its bootloader's irkey reads it: 0xf30cf708.
        let home = coded("NEC", "8", "c");
        assert_eq!(bits(&home.frames[0].times, false, 1000), 0xf30c_f708);
        let free = coded("NECext", "7201", "e11e");
        assert_eq!(bits(&free.frames[0].times, false, 1000), 0xe11e_7201);
        // Samsung's power button: 0xE0E040BF.
        let samsung = coded("Samsung32", "7", "2");
        assert_eq!(samsung.frames[0].times[..2], [4500, 4500]);
        assert_eq!(
            (bits(&samsung.frames[0].times, false, 1000) as u32).reverse_bits(),
            0xE0E0_40BF
        );
        assert_eq!(coded("NEC42", "1", "2").frames[0].times.len(), 2 + 84 + 1);
    }

    #[test]
    fn sony_panasonic_and_rca_have_their_published_form() {
        // Sony's power button is 0xA90, highest bit first, sent three times.
        let sony = coded("SIRC", "1", "15");
        assert_eq!((sony.carrier, sony.frames.len()), (40_000, 3));
        let frame = &sony.frames[0];
        assert_eq!(frame.times.len(), 2 + 23);
        assert_eq!(
            (bits(&frame.times, true, 900) as u32).reverse_bits() >> 20,
            0xA90
        );
        assert_eq!(frame.times.iter().sum::<u32>() + frame.pause, 45_000);
        // Panasonic's power button: 40 04 01 00 BC BD, highest bit of each byte first.
        let panasonic = coded("Kaseikyo", "200280", "3d0");
        let value = bits(&panasonic.frames[0].times, false, 800);
        let bytes: Vec<u8> = value.to_le_bytes()[..6]
            .iter()
            .map(|byte| byte.reverse_bits())
            .collect();
        assert_eq!(bytes, [0x40, 0x04, 0x01, 0x00, 0xBC, 0xBD]);
        let rca = coded("RCA", "f", "54");
        assert_eq!(bits(&rca.frames[0].times, false, 1500), 0xAB_054F);
    }

    #[test]
    fn philips_bits_are_halves_and_new_presses_differ() {
        // Address 0, command 12 is the standby button: 11000000001100.
        let rc5 = Signal::coded("RC5", "0", "c").unwrap();
        let first = rc5.flashes(0).frames.remove(0);
        assert_eq!(first.times.iter().sum::<u32>() % 889, 0);
        assert_eq!(
            first
                .times
                .iter()
                .map(|time| time / 889)
                .collect::<Vec<_>>(),
            [
                1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 2, 1, 1
            ]
        );
        assert_ne!(first, rc5.flashes(1).frames[0]);
        assert_ne!(first, coded("RC5X", "0", "c").frames[0]);
        let rc6 = Signal::coded("RC6", "0", "c").unwrap();
        let frame = rc6.flashes(0).frames.remove(0);
        assert_eq!(frame.times[..4], [2664, 888, 444, 888]);
        assert!(frame.times.len() % 2 == 1);
        assert_ne!(frame, rc6.flashes(1).frames[0]);
    }

    #[test]
    fn long_recordings_are_cut_at_pauses() {
        let mut times = Vec::new();
        for _ in 0..4 {
            times.extend([600; 399]);
            times.push(40_000);
        }
        times.push(600);
        let flashes = Signal::recorded(38_000, times.clone()).unwrap().flashes(0);
        assert!(flashes.frames.len() > 1);
        let mut joined = Vec::new();
        for frame in &flashes.frames {
            assert!(frame.times.len() <= MOST_TIMES && frame.times.len() % 2 == 1);
            assert!(frame.times.iter().sum::<u32>() <= LONGEST);
            joined.extend(&frame.times);
            joined.push(frame.pause);
        }
        joined.pop();
        assert_eq!(joined, times);
        assert!(Signal::recorded(38_000, vec![500, 0, 500]).is_none());
        assert!(Signal::recorded(5, vec![500; 5]).is_none());
    }

    #[test]
    fn pronto_codes_are_read() {
        let Signal::Recorded { carrier, times } =
            Signal::pronto("0000 006D 0002 0000 0156 00AC 0016 0500").unwrap()
        else {
            panic!()
        };
        assert!((37_900..38_200).contains(&carrier), "{carrier}");
        assert_eq!(times, [8993, 4523, 579]);
        for bad in [
            "",
            "5000 006D 0001 0000 1 1",
            "0000 006D 0002 0000 1 1",
            "zz",
        ] {
            assert!(Signal::pronto(bad).is_err(), "{bad}");
        }
    }
}
