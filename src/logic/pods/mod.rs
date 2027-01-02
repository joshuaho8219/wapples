//! AirPods: which there are and what each can do, what they broadcast, how they are spoken to, and what is to
//! happen because of it. All of it is known from the documentation of LibrePods and from super-airpods.

pub mod aap;
pub mod around;
pub mod beacon;
pub mod care;
pub mod helper;
pub mod hush;
pub mod listen;
pub mod nod;
pub mod pictures;
pub mod state;
pub mod voice;
pub mod warn;
pub mod wear;

/// What a pair can do. What it can depends on the model, and on what it says by itself.
pub mod can {
    /// Noise Cancellation and Transparency.
    pub const MODES: u32 = 1;
    pub const ADAPTIVE: u32 = 1 << 1;
    /// Listening modes can be off, if that is allowed first.
    pub const ALLOW_OFF: u32 = 1 << 2;
    /// Turns the sound down when one speaks.
    pub const AWARE: u32 = 1 << 3;
    /// Fits the volume to the surroundings.
    pub const OWN_VOLUME: u32 = 1 << 4;
    /// Noise Cancellation with only one in an ear.
    pub const ONE: u32 = 1 << 5;
    /// Pressing and holding, and how fast and how long.
    pub const PRESS: u32 = 1 << 6;
    /// The stem can be swiped for the volume.
    pub const SWIPE: u32 = 1 << 7;
    /// Notices when one falls asleep.
    pub const SLEEP: u32 = 1 << 8;
    /// The case makes sounds of its own.
    pub const CASE_SOUNDS: u32 = 1 << 9;
    /// Can be a hearing aid.
    pub const HEARING: u32 = 1 << 10;
    pub const HEART: u32 = 1 << 11;
    /// Has an equalizer, and sends its microphone in good quality beside music.
    pub const H2: u32 = 1 << 12;
    /// A crown to turn in place of stems.
    pub const CROWN: u32 = 1 << 13;
    /// Two that go into ears, and a case for them.
    pub const BUDS: u32 = 1 << 14;
    /// Tells by itself whether it is worn.
    pub const WORN: u32 = 1 << 15;
}

#[derive(Debug, PartialEq)]
pub struct Model {
    pub name: &'static str,
    /// What its picture is of.
    pub look: Look,
    pub can: u32,
    /// How it is called on the air, and by Apple.
    ids: &'static [u16],
    numbers: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// Long stems and no tips.
    Classic,
    /// Short stems and no tips.
    Short,
    /// Short stems, and tips that seal.
    Pro,
    /// Over the ears.
    Max,
}

use can::*;
const PLAIN: u32 = BUDS | WORN;
const THIRD: u32 = PLAIN | PRESS;
const FOURTH: u32 = THIRD | OWN_VOLUME | SLEEP | H2;
const FOURTH_ANC: u32 = FOURTH | MODES | ADAPTIVE | AWARE | ONE | CASE_SOUNDS;
const PRO_2: u32 = FOURTH_ANC | ALLOW_OFF | SWIPE | HEARING;
const MAX: u32 = WORN | PRESS | MODES | CROWN;

const fn model(name: &'static str, look: Look, can: u32, ids: &'static [u16], numbers: &'static [&'static str]) -> Model {
    Model { name, look, can, ids, numbers }
}

pub static MODELS: &[Model] = &[
    // One that is newer than this program, which shows what it can by itself.
    model("AirPods", Look::Short, PLAIN, &[], &[]),
    model("AirPods (1st generation)", Look::Classic, PLAIN, &[0x2002], &["A1523", "A1722"]),
    model("AirPods (2nd generation)", Look::Classic, PLAIN, &[0x200F], &["A2032", "A2031"]),
    model("AirPods (3rd generation)", Look::Short, THIRD, &[0x2013], &["A2565", "A2564"]),
    model("AirPods 4", Look::Short, FOURTH, &[0x2019], &["A3053", "A3050", "A3054"]),
    model("AirPods 4 with Active Noise Cancellation", Look::Short, FOURTH_ANC, &[0x201B], &["A3056", "A3055", "A3057"]),
    model("AirPods 5", Look::Short, FOURTH_ANC, &[0x2030], &["A3531", "A3532", "A3533"]),
    model("AirPods 5 with Wireless Charging Case", Look::Short, FOURTH_ANC | SWIPE, &[0x2036], &["A3439", "A3440", "A3441"]),
    model("AirPods Pro", Look::Pro, THIRD | MODES | ONE, &[0x200E], &["A2084", "A2083"]),
    model("AirPods Pro 2", Look::Pro, PRO_2, &[0x2014, 0x2024], &["A2931", "A2699", "A2698", "A3047", "A3048", "A3049"]),
    model("AirPods Pro 3", Look::Pro, PRO_2 | HEART, &[0x2027], &["A3063", "A3064", "A3065"]),
    model("AirPods Max", Look::Max, MAX, &[0x200A, 0x201F], &["A2096", "A3184"]),
    model("AirPods Max 2", Look::Max, MAX | ADAPTIVE | AWARE | OWN_VOLUME | H2, &[], &["A3454"]),
];

pub fn unknown() -> &'static Model {
    &MODELS[0]
}

/// The model that broadcasts this number, or that Windows has read it from.
pub fn by_id(id: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.ids.contains(&id))
}

/// The model with one of Apple's numbers, such as "A3048".
pub fn by_number(number: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.numbers.iter().any(|n| n.eq_ignore_ascii_case(number.trim())))
}

pub fn by_name(name: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.name == name)
}

/// An address the way people write it.
pub fn spelled(address: u64) -> String {
    let b = address.to_be_bytes();
    b[2..].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// An address from its digits, however they are kept apart.
pub fn address(s: &str) -> Option<u64> {
    let digits: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    (digits.len() == 12).then(|| u64::from_str_radix(&digits, 16).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_found_by_either_number() {
        assert_eq!(by_id(0x2024).map(|m| m.name), Some("AirPods Pro 2"));
        assert_eq!(by_id(0x2014), by_number("a2931"));
        assert_eq!(by_id(0x1234), None);
        assert_eq!(by_number(" A3454 ").map(|m| m.look), Some(Look::Max));
        assert_eq!(by_number(""), None);
        let heart: Vec<_> = MODELS.iter().filter(|m| m.can & HEART != 0).map(|m| m.name).collect();
        assert_eq!(heart, ["AirPods Pro 3"]);
        let (mut ids, mut numbers): (Vec<u16>, Vec<&str>) =
            (MODELS.iter().flat_map(|m| m.ids.to_vec()).collect(), MODELS.iter().flat_map(|m| m.numbers.to_vec()).collect());
        let n = (ids.len(), numbers.len());
        ids.sort();
        ids.dedup();
        numbers.sort();
        numbers.dedup();
        assert_eq!((ids.len(), numbers.len()), n, "none stands for two models");
    }

    #[test]
    fn what_belongs_together() {
        for m in MODELS {
            assert!(m.can & ADAPTIVE == 0 || m.can & MODES != 0, "{}", m.name);
            assert_eq!(m.can & BUDS == 0, m.look == Look::Max, "{}", m.name);
            assert!(m.can & CROWN == 0 || m.look == Look::Max, "{}", m.name);
        }
    }

    #[test]
    fn addresses() {
        assert_eq!(spelled(0xA0B1_C2D3_E4F5), "A0:B1:C2:D3:E4:F5");
        assert_eq!(address("a0:b1:c2:d3:e4:f5"), Some(0xA0B1_C2D3_E4F5));
        assert_eq!(address("A0B1C2D3E4F5"), address("a0-b1-c2-d3-e4-f5"));
        assert_eq!(address("A0B1C2"), None);
    }
}
