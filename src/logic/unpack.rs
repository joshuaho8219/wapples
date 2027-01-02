//! Opens archives ending in .tar.bz2. Windows can open those too, but only its newer versions.

/// Reads one bit after another, the highest first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u64,
    have: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.have < n {
            self.held = self.held << 8 | *self.data.get(self.at)? as u64;
            self.at += 1;
            self.have += 8;
        }
        self.have -= n;
        let v = (self.held >> self.have) as u32 & ((1u64 << n) - 1) as u32;
        self.held &= (1 << self.have) - 1;
        Some(v)
    }
    fn bit(&mut self) -> Option<bool> {
        self.take(1).map(|b| b == 1)
    }
}

/// A code in which common symbols are short.
struct Code {
    /// By length: the last code, and what to take off to get to the symbol.
    last: [i32; 22],
    less: [i32; 22],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Code {
        let mut symbols = vec![];
        let (mut last, mut less) = ([-1; 22], [0; 22]);
        let mut code = 0i32;
        for n in 1..=20u8 {
            less[n as usize] = code - symbols.len() as i32;
            for (s, _) in lengths.iter().enumerate().filter(|l| *l.1 == n) {
                symbols.push(s as u16);
                code += 1;
            }
            last[n as usize] = code - 1;
            code <<= 1;
        }
        Code { last, less, symbols }
    }
    fn read(&self, b: &mut Bits) -> Option<u16> {
        let mut code = 0i32;
        for n in 1..=20 {
            code = code << 1 | b.take(1)? as i32;
            if code <= self.last[n] {
                return self.symbols.get((code - self.less[n]) as usize).copied();
            }
        }
        None
    }
}

/// Undo bzip2. `None` if it is damaged, or would become longer than `most`.
pub fn bunzip(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let mut out = vec![];
    let mut b = Bits { data, at: 0, held: 0, have: 0 };
    // Several of them can follow one another.
    while b.at < data.len() {
        if b.take(24)? != 0x425a68 {
            return None;
        }
        let size = (b.take(8)?.checked_sub(0x30)? as usize).clamp(1, 9) * 100_000;
        loop {
            match (b.take(24)?, b.take(24)?) {
                (0x314159, 0x265359) => {
                    let want = b.take(32)?;
                    let from = out.len();
                    block(&mut b, size, &mut out, most)?;
                    if sum(&out[from..]) != want {
                        return None;
                    }
                }
                (0x177245, 0x385090) => {
                    b.take(32)?;
                    b.take(b.have % 8)?;
                    break;
                }
                _ => return None,
            }
        }
    }
    Some(out)
}

fn block(b: &mut Bits, size: usize, out: &mut Vec<u8>, most: usize) -> Option<()> {
    if b.bit()? {
        // Only very old ones are scrambled.
        return None;
    }
    let origin = b.take(24)? as usize;
    // Which bytes there are at all.
    let groups = b.take(16)?;
    let mut used = vec![];
    for g in (0..16).filter(|g| groups & 0x8000 >> g != 0) {
        let m = b.take(16)?;
        used.extend((0..16).filter(|i| m & 0x8000 >> i != 0).map(|i| (g * 16 + i) as u8));
    }
    let alphabet = used.len() + 2;
    let (codes, picks) = (b.take(3)? as usize, b.take(15)? as usize);
    if used.is_empty() || !(2..=6).contains(&codes) || picks == 0 {
        return None;
    }
    // Which code is used for each fifty symbols.
    let mut order: Vec<u8> = (0..codes as u8).collect();
    let mut chosen = Vec::with_capacity(picks);
    for _ in 0..picks {
        let mut j = 0;
        while b.bit()? {
            j += 1;
            if j >= codes {
                return None;
            }
        }
        let c = order.remove(j);
        order.insert(0, c);
        chosen.push(c);
    }
    let mut tables = vec![];
    for _ in 0..codes {
        let mut n = b.take(5)? as i32;
        let mut lengths = vec![];
        for _ in 0..alphabet {
            while b.bit()? {
                n += if b.bit()? { -1 } else { 1 };
            }
            if !(1..=20).contains(&n) {
                return None;
            }
            lengths.push(n as u8);
        }
        tables.push(Code::new(&lengths));
    }
    // The symbols: bytes by how recently they were used, with runs of the most recent one as numbers.
    let mut recent = used;
    let (mut row, mut counts) = (Vec::<u32>::with_capacity(size), [0u32; 256]);
    let (mut run, mut weight) = (0usize, 1usize);
    let (mut n, mut left, mut table) = (0, 0, &tables[0]);
    loop {
        if left == 0 {
            table = tables.get(*chosen.get(n)? as usize)?;
            (n, left) = (n + 1, 50);
        }
        left -= 1;
        let s = table.read(b)? as usize;
        if s < 2 {
            run += weight << s;
            weight <<= 1;
            if run > size {
                return None;
            }
            continue;
        }
        if run > 0 {
            let c = recent[0];
            if row.len() + run > size {
                return None;
            }
            counts[c as usize] += run as u32;
            row.extend(std::iter::repeat_n(c as u32, run));
            (run, weight) = (0, 1);
        }
        if s == alphabet - 1 {
            break;
        }
        let c = recent.remove(s - 1);
        recent.insert(0, c);
        if row.len() >= size {
            return None;
        }
        counts[c as usize] += 1;
        row.push(c as u32);
    }
    if origin >= row.len() {
        return None;
    }
    // Put the bytes back into their order, each of which leads to the next.
    let mut starts = [0u32; 256];
    let mut all = 0;
    for (s, c) in starts.iter_mut().zip(counts) {
        *s = all;
        all += c;
    }
    for i in 0..row.len() {
        let c = (row[i] & 0xff) as usize;
        row[starts[c] as usize] |= (i as u32) << 8;
        starts[c] += 1;
    }
    let mut at = row[origin] >> 8;
    // Four of the same are followed by how many more there are.
    let (mut same, mut before) = (0, None);
    for _ in 0..row.len() {
        let v = row[at as usize];
        at = v >> 8;
        let c = v as u8;
        if same == 4 {
            out.extend(std::iter::repeat_n(before?, c as usize));
            (same, before) = (0, None);
        } else {
            same = if before == Some(c) { same + 1 } else { 1 };
            before = Some(c);
            out.push(c);
        }
        if out.len() > most {
            return None;
        }
    }
    Some(())
}

/// The sum by which bzip2 knows that a block is whole.
fn sum(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE
        .get_or_init(|| std::array::from_fn(|i| (0..8).fold((i as u32) << 24, |c, _| c << 1 ^ if c >> 31 == 1 { 0x04c1_1db7 } else { 0 })));
    !data.iter().fold(!0u32, |c, b| c << 8 ^ t[(c >> 24) as usize ^ *b as usize])
}

/// The files in an archive made by tar: what they are called, and what is in them.
pub fn untar(data: &[u8]) -> Vec<(String, &[u8])> {
    let (mut all, mut at, mut long) = (vec![], 0, None);
    while let Some(h) = data.get(at..at + 512).filter(|h| h[0] != 0) {
        let text = |r: std::ops::Range<usize>| String::from_utf8_lossy(h[r].split(|b| *b == 0).next().unwrap_or(&[])).to_string();
        let Ok(size) = usize::from_str_radix(text(124..136).trim(), 8) else { break };
        let Some(body) = data.get(at + 512..).and_then(|d| d.get(..size)) else { break };
        at += 512 + size.div_ceil(512) * 512;
        match h[156] {
            // The name of the next one, because it does not fit where names belong.
            b'L' => long = Some(String::from_utf8_lossy(body).trim_end_matches('\0').to_string()),
            b'0' | 0 => {
                let front = if &h[257..262] == b"ustar" { text(345..500) } else { String::new() };
                let name = long.take().unwrap_or_else(|| if front.is_empty() { text(0..100) } else { format!("{front}/{}", text(0..100)) });
                all.push((name, body));
            }
            _ => long = None,
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made with Python: tarfile.open("x.tar.bz2", "w:bz2") with a.txt, d/b.bin and one with a very long name.
    const SAMPLE: &str = include_str!("unpack_sample.txt");

    fn sample() -> Vec<u8> {
        let hex: Vec<u8> = SAMPLE.bytes().filter(u8::is_ascii_hexdigit).collect();
        hex.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect()
    }

    #[test]
    fn an_archive_is_opened() {
        let tar = bunzip(&sample(), 1 << 20).unwrap();
        let files = untar(&tar);
        let names: Vec<_> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["a.txt", "d/b.bin", &format!("d/{}.txt", "long".repeat(40))]);
        assert_eq!(files[0].1, "Hello, Wörld\n".as_bytes());
        let b: Vec<u8> = (0..70_000u32).map(|i| if i % 1000 < 400 { 7 } else { (i.wrapping_mul(i) >> 5) as u8 }).collect();
        assert!(files[1].1 == b, "a longer one with runs in it");
        assert_eq!(files[2].1, b"x");
    }

    #[test]
    fn damage_is_noticed() {
        let good = sample();
        assert!(bunzip(&good[..good.len() / 2], 1 << 20).is_none(), "cut off");
        assert!(bunzip(&good, 1000).is_none(), "longer than allowed");
        for i in (4..good.len() - 12).step_by(97) {
            let mut bad = good.clone();
            bad[i] ^= 0x10;
            assert!(bunzip(&bad, 1 << 20).is_none_or(|t| t != bunzip(&good, 1 << 20).unwrap()), "byte {i}");
        }
        assert!(bunzip(b"nonsense", 100).is_none());
        assert!(untar(&[1; 600]).is_empty());
    }

    /// `WAPPLES_ARCHIVE=file.tar.bz2 cargo test --release --lib a_real_archive -- --nocapture`
    #[test]
    fn a_real_archive() {
        let Ok(p) = std::env::var("WAPPLES_ARCHIVE") else { return };
        let t = std::time::Instant::now();
        let tar = bunzip(&std::fs::read(p).unwrap(), 1 << 30).unwrap();
        for (n, b) in untar(&tar) {
            println!("{n} {} {:08x}", b.len(), sum(b));
        }
        println!("{} bytes in {:.1} s", tar.len(), t.elapsed().as_secs_f32());
    }
}
