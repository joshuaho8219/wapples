//! What is known of each pair at the moment, in a form that every process of ours can read, and what the user has
//! decided about it.

use super::aap::{self, set, yes, About, Equalizer, Mode, Part, Said};
use super::beacon::{Beacon, Level, Place};
use super::helper::Helper;
use super::{by_id, by_number, can, unknown, Model};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What holding one of the stems is for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Hold {
    #[default]
    Modes,
    Qwen,
}

/// What the user has decided about a pair. Much of this they do not keep themselves, and are told each time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Own {
    pub name: String,
    /// The model, by Apple's number for it.
    pub number: String,
    /// Music stops when one is taken out.
    pub worn: bool,
    pub allow_off: bool,
    pub microphone: u8,
    /// The modes that holding goes through, as `set::ROUND` counts them.
    pub round: u8,
    /// For the left and the right one.
    pub hold: [Hold; 2],
    /// Connects to this computer by itself, not only when it was the last one.
    pub join: bool,
    /// How much of the sound stays while one speaks, in percent.
    pub hush: u8,
    /// Their microphone in good quality, beside the music. It takes the place of the one that Windows makes of them.
    pub studio: bool,
    /// Leave out everything but voices.
    pub isolate: bool,
    /// Without that microphone: keep the sound full by not letting Windows use theirs at all.
    pub full: bool,
    /// Keep the connection awake, so that sounds start at once.
    pub awake: bool,
    pub heart: bool,
    /// Nodding and shaking the head are answers.
    pub nod: bool,
}

impl Default for Own {
    fn default() -> Self {
        Own {
            name: String::new(),
            number: String::new(),
            worn: true,
            allow_off: false,
            microphone: 0,
            round: Mode::Cancel.bit() | Mode::Transparent.bit(),
            hold: [Hold::Modes; 2],
            join: true,
            hush: 40,
            studio: true,
            isolate: false,
            full: false,
            awake: false,
            heart: false,
            nod: true,
        }
    }
}

impl Own {
    pub fn sanitize(&mut self) {
        self.hush = self.hush.clamp(10, 90);
        self.microphone = self.microphone.min(2);
        self.round &= 15;
        if self.round.count_ones() < 2 {
            self.round |= Mode::Cancel.bit() | Mode::Transparent.bit();
        }
    }

    /// The modes that holding goes through on a pair that can do this.
    pub fn round_for(&self, can: u32) -> u8 {
        let mut r = self.round;
        if can & can::ADAPTIVE == 0 {
            r &= !Mode::Adaptive.bit();
        }
        if can & can::ALLOW_OFF != 0 && !self.allow_off {
            r &= !Mode::Off.bit();
        }
        // Going around takes at least two.
        for m in [Mode::Cancel, Mode::Transparent] {
            if r.count_ones() < 2 {
                r |= m.bit();
            }
        }
        r
    }

    /// Everything that they have to be told each time.
    pub fn orders(&self, can: u32) -> Vec<(u8, [u8; 2])> {
        let mut v = vec![];
        if can & can::ALLOW_OFF != 0 {
            v.push((set::ALLOW_OFF, [yes(self.allow_off), 0]));
        }
        if can & can::MODES != 0 {
            v.push((set::ROUND, [self.round_for(can), 0]));
        }
        v.push((set::WORN, [yes(self.worn), 0]));
        v.push((set::JOIN, [yes(self.join), 0]));
        if can & can::BUDS != 0 {
            v.push((set::MICROPHONE, [self.microphone, 0]));
        }
        if can & can::PRESS != 0 {
            v.push((set::PRESSES, [self.presses(), 0]));
        }
        v
    }

    /// Which presses are left to this computer. They do not go through the listening modes by themselves then.
    pub fn presses(&self) -> u8 {
        if self.hold.contains(&Hold::Qwen) {
            8
        } else {
            0
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
pub enum Link {
    /// Out of reach, in their case, or silent.
    #[default]
    Away,
    /// They are here, but not connected to this computer.
    Near,
    Connecting,
    Connected,
}

/// How far control over them has come.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// Nobody here can reach their controls.
    #[default]
    None,
    /// Somebody is about to.
    Waiting,
    Ready,
    /// Another program holds the channel.
    Taken,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Pair {
    pub address: u64,
    pub name: String,
    /// The number that the model goes by on the air.
    pub id: u16,
    pub about: About,
    pub link: Link,
    pub reach: Reach,
    /// The sound of this computer goes there.
    pub output: bool,
    pub left: Option<Level>,
    pub right: Option<Level>,
    pub case: Option<Level>,
    pub whole: Option<Level>,
    /// Left and right.
    pub places: [Place; 2],
    /// The left one is in charge.
    pub leads: bool,
    pub lid: bool,
    /// What they say is set, by number.
    pub set: BTreeMap<u8, [u8; 2]>,
    pub equalizer: Option<Equalizer>,
    /// The record of Media Assist.
    pub assist: Vec<u8>,
    pub heart: Option<u8>,
    /// Their good microphone is there, and a program uses it.
    pub studio: bool,
    pub listens: bool,
    /// What went wrong last, in words.
    pub trouble: String,
    /// The listening mode that they were last told, and until when to believe that it will come.
    #[serde(skip)]
    told: Option<(u8, f64)>,
}

impl Pair {
    pub fn new(address: u64, name: &str, id: u16) -> Pair {
        Pair { address, name: name.into(), id, leads: true, ..Default::default() }
    }

    pub fn model(&self) -> &'static Model {
        by_number(&self.about.number).or_else(|| by_id(self.id)).unwrap_or(unknown())
    }

    /// What they can do: what is known of the model, and what they have spoken of.
    pub fn can(&self) -> u32 {
        let said = |n: u8| self.set.contains_key(&n);
        let more = [
            (said(set::MODE), can::MODES),
            (said(set::ADAPT), can::ADAPTIVE),
            (said(set::AWARE), can::AWARE),
            (said(set::OWN_VOLUME), can::OWN_VOLUME),
            (said(set::ONE), can::ONE),
            (said(set::SPEED) || said(set::HOLD), can::PRESS),
            (said(set::SWIPE), can::SWIPE),
            (said(set::SLEEP), can::SLEEP),
            (self.equalizer.is_some(), can::H2),
        ];
        let known = self.model() != unknown();
        more.iter().filter(|m| m.0 && !known).fold(self.model().can, |c, m| c | m.1)
    }

    pub fn able(&self, what: u32) -> bool {
        self.can() & what == what
    }

    /// Everything about them can be changed from here.
    pub fn ready(&self) -> bool {
        self.link == Link::Connected && self.reach == Reach::Ready
    }

    pub fn mode(&self) -> Option<Mode> {
        Mode::from(self.set.get(&set::MODE)?[0])
    }

    /// The modes there are to choose from.
    pub fn modes(&self, allow_off: bool) -> Vec<Mode> {
        let c = self.can();
        let can = |m: &Mode| match m {
            Mode::Off => c & can::ALLOW_OFF == 0 || allow_off,
            Mode::Adaptive => c & can::ADAPTIVE != 0,
            _ => true,
        };
        if c & can::MODES == 0 {
            return vec![];
        }
        Mode::ALL.into_iter().filter(can).collect()
    }

    /// A setting that is either on or off.
    pub fn on(&self, which: u8) -> Option<bool> {
        self.set.get(&which).map(|v| v[0] == 1)
    }

    pub fn value(&self, which: u8) -> Option<u8> {
        self.set.get(&which).map(|v| v[0])
    }

    /// They have been fitted to their owner's hearing with an iPhone, and could help with it.
    pub fn hearing_aid(&self) -> Option<bool> {
        let v = self.set.get(&set::HEARING_AID).filter(|v| v[0] == 1)?;
        Some(v[1] == 1 && self.on(set::HEARING) == Some(true))
    }

    /// Whether Media Assist is on for calls and for media.
    pub fn assists(&self) -> Option<(bool, bool)> {
        let on = self.on(set::HEARING) == Some(true);
        (self.assist.len() > 5 && self.hearing_aid().is_some()).then(|| (on && self.assist[4] == 1, on && self.assist[5] == 1))
    }

    pub fn worn(&self) -> u8 {
        self.places.iter().filter(|p| **p == Place::Ear).count() as u8
    }

    /// Whether anything is known of where they are.
    pub fn placed(&self) -> bool {
        self.places.iter().any(|p| *p != Place::Unknown)
    }

    /// The lowest of those that are worn, or of the whole.
    pub fn lowest(&self) -> Option<u8> {
        let here = |l: &Option<Level>, p: Place| l.filter(|l| !l.charging && p != Place::Case).map(|l| l.percent);
        if let Some(w) = self.whole {
            return Some(w.percent);
        }
        [here(&self.left, self.places[0]), here(&self.right, self.places[1])].into_iter().flatten().min()
    }

    /// How full everything is, in a few words.
    pub fn charge(&self) -> String {
        let one = |l: Option<Level>| l.map(|l| format!("{} %", l.percent));
        if let Some(w) = one(self.whole) {
            return w;
        }
        let parts = match (self.left, self.right) {
            (Some(l), Some(r)) if l.percent == r.percent => vec![("", one(Some(l)))],
            (l, r) => vec![("L ", one(l)), ("R ", one(r))],
        };
        let all = parts.into_iter().chain([("Case ", one(self.case))]);
        all.filter_map(|(n, v)| Some(format!("{n}{}", v?))).collect::<Vec<_>>().join("  ·  ")
    }

    /// How they are doing, in a line.
    pub fn words(&self) -> String {
        let link = match self.link {
            Link::Away => "not connected",
            Link::Near => "near by, but not connected",
            Link::Connecting => "connecting",
            Link::Connected => "connected",
        };
        let mode = self.mode().filter(|_| self.ready()).map(|m| m.name().to_string());
        let charge = Some(self.charge()).filter(|c| !c.is_empty());
        let all = [Some(link.to_string()), charge, mode];
        format!("{}: {}", self.name, all.into_iter().flatten().collect::<Vec<_>>().join(", "))
    }

    // ---- News ----

    /// Take in what they have said. Returns false if that is nothing new.
    pub fn take(&mut self, s: &Said, t: f64) -> bool {
        let before = self.clone();
        match s {
            Said::Levels(v) => {
                for (part, l) in v {
                    let at = match part {
                        Part::Left => &mut self.left,
                        Part::Right => &mut self.right,
                        Part::Case => &mut self.case,
                        Part::Whole => &mut self.whole,
                    };
                    // The case can only be asked while one of them is in it. What it said last is still about right.
                    if l.is_some() || *part != Part::Case {
                        *at = *l;
                    }
                }
            }
            Said::Places(v) => {
                let [first, second] = if self.leads { [0, 1] } else { [1, 0] };
                for (i, p) in [(first, v[0]), (second, v[1])] {
                    self.places[i] = p.unwrap_or(self.places[i]);
                }
            }
            Said::Leads(left) if *left != self.leads => {
                self.leads = *left;
                self.places.swap(0, 1);
            }
            Said::Set(set::MODE, v) => {
                let waits = self.told.filter(|w| w.1 > t && w.0 != v[0]);
                if waits.is_none() {
                    self.told = None;
                    self.set.insert(set::MODE, *v);
                }
            }
            Said::Set(n, v) => {
                self.set.insert(*n, *v);
            }
            Said::About(a) => {
                if !a.name.is_empty() {
                    self.name = a.name.clone();
                }
                self.about = a.clone();
            }
            Said::Equalizer(e) => self.equalizer = Some(*e),
            Said::Assist(r) => self.assist = r.to_vec(),
            Said::Heart(b) => self.heart = Some(*b),
            _ => {}
        }
        *self != before
    }

    /// They have been told this, and will do it.
    pub fn told(&mut self, which: u8, to: [u8; 2], t: f64) {
        if which == set::MODE {
            self.told = Some((to[0], t + 3.0));
        }
        self.set.insert(which, to);
    }

    /// Take in what they broadcast. While their channel is open, that knows better.
    pub fn hear(&mut self, b: &Beacon) -> bool {
        let before = self.clone();
        self.lid = b.lid;
        if b.id != 0 && self.about.number.is_empty() {
            self.id = b.id;
        }
        if self.reach == Reach::Ready {
            self.case = b.case.filter(|_| b.exact).or(self.case);
            return *self != before;
        }
        for (at, l) in [(&mut self.left, b.left), (&mut self.right, b.right), (&mut self.case, b.case), (&mut self.whole, b.whole)] {
            *at = l.or(*at);
        }
        for i in 0..2 {
            let other = b.worn[1 - i];
            self.places[i] = match (b.worn[i], b.inside) {
                (true, _) => Place::Ear,
                (_, (_, true)) => Place::Case,
                // One is in the case, and it is not the one that is worn.
                (_, (true, _)) if other => Place::Case,
                (_, (true, _)) => Place::Unknown,
                _ => Place::Out,
            };
        }
        *self != before
    }

    /// Nobody is connected any more: what was only true while they were does not count.
    pub fn leave(&mut self) {
        (self.link, self.reach, self.output) = (Link::Away, Reach::None, false);
        (self.studio, self.listens) = (false, false);
        (self.places, self.heart, self.told) = ([Place::Unknown; 2], None, None);
    }
}

/// All of it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Pods {
    pub pairs: Vec<Pair>,
    pub helper: Helper,
    /// Which version of it runs.
    pub version: String,
    /// Bluetooth is there and on.
    pub radio: bool,
}

impl Pods {
    pub fn pair(&self, address: u64) -> Option<&Pair> {
        self.pairs.iter().find(|p| p.address == address)
    }

    /// The pair to speak of if nobody says which: the one in use, or else whichever is here.
    pub fn first(&self) -> Option<&Pair> {
        self.pairs.iter().max_by_key(|p| (p.link as u8, p.output, std::cmp::Reverse(p.address)))
    }

    pub fn connected(&self) -> Option<&Pair> {
        self.first().filter(|p| p.link == Link::Connected)
    }
}

/// Something that a card should tell of.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    /// Their case has been opened, and they could be connected.
    Near(u64),
    /// That is over.
    Gone(u64),
    Connected(u64),
    Low(u64),
}

/// What can be asked for from another process.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Order {
    Connect(u64),
    Disconnect(u64),
    /// Change something that they keep themselves.
    Set(u64, u8, [u8; 2]),
    Mode(u64, Mode),
    Equalizer(u64, Equalizer),
    Rename(u64, String),
    HearingAid(u64, bool),
    /// For calls, and for music and video.
    Assist(u64, bool, bool),
    /// Get the program that reaches their controls, and take it away again.
    Install,
    Remove,
    /// It has given the adapter back to Windows, and should try once more.
    Again,
    /// Have another program let go of them.
    TakeOver,
    /// Somebody has asked them something, which they can answer with their head, or does not wait for it any more.
    Nod(bool),
    /// Look at everything again.
    Look,
}

/// A name that says which setting this is, for the log.
pub fn called(which: u8) -> &'static str {
    match which {
        set::MODE => "listening mode",
        set::AWARE => "conversation awareness",
        set::OWN_VOLUME => "personalized volume",
        set::ADAPT => "adaptive audio",
        set::TONES => "tone volume",
        set::SWIPE => "volume swipe",
        set::CALLS => "call controls",
        _ => "setting",
    }
}

/// What has to be said so that these come true together: the hearing aid, and Media Assist for calls and for media.
/// What they share has to be on before the last of them and off before the first.
pub fn hearing(p: &Pair, aid: bool, calls: bool, media: bool) -> Vec<Vec<u8>> {
    let mut v = vec![];
    if p.set.get(&set::HEARING_AID).is_some_and(|s| s[1] != yes(aid)) {
        v.push(aap::set(set::HEARING_AID, [1, yes(aid)]));
    }
    if p.assist.len() > 5 && (p.assist[4] != yes(calls) || p.assist[5] != yes(media)) {
        v.extend(aap::assist(&p.assist, calls, media));
    }
    let any = aid || calls || media;
    if p.on(set::HEARING) != Some(any) {
        v.insert(if any { v.len() } else { 0 }, aap::set(set::HEARING, [yes(any), 0]));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pro() -> Pair {
        let mut p = Pair::new(0xA0B1_C2D3_E4F5, "Jo’s AirPods", 0x2024);
        (p.link, p.reach) = (Link::Connected, Reach::Ready);
        p
    }

    fn level(percent: u8) -> Option<Level> {
        Some(Level { percent, charging: false })
    }

    #[test]
    fn places_go_by_who_is_in_charge() {
        let mut p = pro();
        p.take(&Said::Places([Some(Place::Ear), Some(Place::Case)]), 0.0);
        assert_eq!((p.places, p.worn()), ([Place::Ear, Place::Case], 1));
        assert!(p.take(&Said::Leads(false), 0.0));
        assert_eq!(p.places, [Place::Case, Place::Ear], "the same one is worn, under another name");
        p.take(&Said::Places([None, Some(Place::Out)]), 0.0);
        assert_eq!(p.places, [Place::Out, Place::Ear], "one that is just being moved stays where it was");
        assert!(!p.take(&Said::Places([None, None]), 0.0));
    }

    #[test]
    fn a_mode_that_was_asked_for_stays_until_they_agree() {
        let mut p = pro();
        p.take(&Said::Set(set::MODE, [2, 0]), 0.0);
        p.told(set::MODE, [3, 0], 1.0);
        p.told(set::MODE, [4, 0], 1.1);
        // The answer to the first comes after the second was asked for.
        p.take(&Said::Set(set::MODE, [3, 0]), 1.2);
        assert_eq!(p.mode(), Some(Mode::Adaptive));
        p.take(&Said::Set(set::MODE, [4, 0]), 1.3);
        p.take(&Said::Set(set::MODE, [2, 0]), 1.4);
        assert_eq!(p.mode(), Some(Mode::Cancel), "changed on the stem afterwards");
        p.told(set::MODE, [3, 0], 2.0);
        p.take(&Said::Set(set::MODE, [2, 0]), 5.5);
        assert_eq!(p.mode(), Some(Mode::Cancel), "they never agreed");
    }

    #[test]
    fn which_modes_there_are() {
        let p = pro();
        assert_eq!(p.modes(false), [Mode::Transparent, Mode::Adaptive, Mode::Cancel]);
        assert_eq!(p.modes(true).len(), 4);
        assert_eq!(Pair::new(1, "", 0x200E).modes(false), [Mode::Off, Mode::Transparent, Mode::Cancel], "these never ask");
        assert_eq!(Pair::new(1, "", 0x200F).modes(true), []);
        // One that is newer than this program.
        let mut new = Pair::new(1, "", 0x2099);
        assert!(!new.able(can::MODES));
        new.take(&Said::Set(set::MODE, [2, 0]), 0.0);
        new.take(&Said::Set(set::ADAPT, [50, 0]), 0.0);
        assert!(new.able(can::MODES | can::ADAPTIVE) && !new.able(can::HEARING));
    }

    #[test]
    fn how_full_they_are_in_words() {
        let mut p = pro();
        assert_eq!(p.charge(), "");
        (p.left, p.right, p.case) = (level(83), level(91), level(64));
        assert_eq!(p.charge(), "L 83 %  ·  R 91 %  ·  Case 64 %");
        p.right = level(83);
        assert_eq!(p.charge(), "83 %  ·  Case 64 %");
        (p.right, p.case) = (None, None);
        assert_eq!(p.charge(), "L 83 %");
        p.whole = level(72);
        assert_eq!(p.charge(), "72 %");
        // The case is not asked while nothing is in it, and has not become any emptier.
        let mut p = pro();
        p.take(&Said::Levels(vec![(Part::Left, level(50)), (Part::Case, level(64))]), 0.0);
        p.take(&Said::Levels(vec![(Part::Left, None), (Part::Case, None)]), 0.0);
        assert_eq!((p.left, p.case), (None, level(64)));
    }

    #[test]
    fn all_of_it_in_a_line() {
        let mut p = pro();
        (p.left, p.right) = (level(83), level(91));
        p.take(&Said::Set(set::MODE, [3, 0]), 0.0);
        assert_eq!(p.words(), "Jo’s AirPods: connected, L 83 %  ·  R 91 %, Transparency");
        p.leave();
        (p.left, p.right) = (None, None);
        assert_eq!(p.words(), "Jo’s AirPods: not connected");
    }

    #[test]
    fn broadcasts_count_for_less_than_what_they_say_to_us() {
        use super::super::beacon::{read, tests::*};
        let b = read(&sent(0x2024, 0x33, 0x98, 0x26, 0x31, [83, 0x80 | 91, 64]), None).unwrap();
        let mut p = Pair::new(1, "", 0x2024);
        assert!(p.hear(&b));
        assert_eq!((p.left, p.case, p.lid), (level(80), level(60), true));
        assert_eq!(p.places, [Place::Ear, Place::Case]);
        let mut p = pro();
        p.left = level(83);
        p.places = [Place::Out; 2];
        p.hear(&b);
        assert_eq!((p.left, p.places, p.case), (level(83), [Place::Out; 2], None));
        p.hear(&read(&sent(0x2024, 0x33, 0x98, 0x26, 0x31, [83, 0x80 | 91, 64]), Some(&KEYS)).unwrap());
        assert_eq!(p.case, level(64), "the case, which they do not always speak of");
    }

    #[test]
    fn what_they_are_told_each_time() {
        let mut o = Own::default();
        let p = pro();
        let v = o.orders(p.can());
        assert!(v.contains(&(set::ROUND, [6, 0])) && v.contains(&(set::ALLOW_OFF, [2, 0])) && v.contains(&(set::PRESSES, [0, 0])));
        o.hold[1] = Hold::Qwen;
        o.worn = false;
        let v = o.orders(p.can());
        assert!(v.contains(&(set::PRESSES, [8, 0])) && v.contains(&(set::WORN, [2, 0])));
        // The second generation knows nothing of modes or of holding.
        let v = o.orders(Pair::new(1, "", 0x200F).can());
        assert_eq!(v.iter().map(|v| v.0).collect::<Vec<_>>(), [set::WORN, set::JOIN, set::MICROPHONE]);
    }

    #[test]
    fn going_around_takes_two_modes() {
        let (pro2, pro1) = (pro().can(), Pair::new(1, "", 0x200E).can());
        let mut o = Own { round: 1 | 8, ..Default::default() };
        assert_eq!(o.round_for(pro2), 8 | 2, "off is not allowed there");
        o.allow_off = true;
        assert_eq!(o.round_for(pro2), 1 | 8);
        assert_eq!(o.round_for(pro1), 1 | 2, "there is no adaptive");
        o.round = 0;
        o.sanitize();
        assert_eq!(o.round, 6);
    }

    #[test]
    fn hearing_comes_in_the_right_order() {
        let mut p = pro();
        assert_eq!(p.hearing_aid(), None);
        p.set.insert(set::HEARING_AID, [1, 2]);
        p.set.insert(set::HEARING, [2, 0]);
        p.assist = [&[0x84, 0, 2, 1, 2, 2][..], &[0; 128]].concat();
        assert_eq!((p.hearing_aid(), p.assists()), (Some(false), Some((false, false))));
        let v = hearing(&p, true, false, false);
        assert_eq!(v, [aap::set(set::HEARING_AID, [1, 1]), aap::set(set::HEARING, [1, 0])]);
        p.set.insert(set::HEARING_AID, [1, 1]);
        p.set.insert(set::HEARING, [1, 0]);
        assert_eq!(p.hearing_aid(), Some(true));
        let v = hearing(&p, false, false, true);
        assert_eq!(v.len(), 2, "what both need stays on");
        assert_eq!(hearing(&p, false, false, false)[0], aap::set(set::HEARING, [2, 0]), "off comes first");
        assert!(hearing(&p, true, false, false).is_empty());
    }

    #[test]
    fn it_survives_the_way_to_another_process() {
        let mut all = Pods { pairs: vec![pro(), Pair::new(7, "Old", 0x200F)], helper: Helper::Ready, radio: true, ..Default::default() };
        all.pairs[0].set.insert(set::MODE, [3, 0]);
        all.pairs[0].left = level(50);
        let s = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Pods>(&s).unwrap(), all);
        assert_eq!(all.first().map(|p| p.address), Some(0xA0B1_C2D3_E4F5));
        all.pairs[0].leave();
        assert!(all.connected().is_none());
        let o = Order::Mode(5, Mode::Cancel);
        assert_eq!(serde_json::from_str::<Order>(&serde_json::to_string(&o).unwrap()).unwrap(), o);
    }
}
