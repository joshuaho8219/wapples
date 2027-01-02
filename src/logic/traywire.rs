//! The payload `Shell_NotifyIcon` sends to the tray window through `WM_COPYDATA`.
//!
//! Every handle in it is 32 bits wide, on 32- and 64-bit Windows alike, because USER handles fit
//! in 32 bits and the format is shared by both. Fields are read by offset with bounds checks:
//! the bytes come from other processes, and older apps send shorter structures.

pub const SIGNATURE: u32 = 0x3475_3423;

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETFOCUS: u32 = 3;
pub const NIM_SETVERSION: u32 = 4;

pub const NIF_MESSAGE: u32 = 0x01;
pub const NIF_ICON: u32 = 0x02;
pub const NIF_TIP: u32 = 0x04;
pub const NIF_STATE: u32 = 0x08;
pub const NIF_GUID: u32 = 0x20;
pub const NIS_HIDDEN: u32 = 0x01;

const HEADER: usize = 8;
const OFF_HWND: usize = 4;
const OFF_ID: usize = 8;
const OFF_FLAGS: usize = 12;
const OFF_CALLBACK: usize = 16;
const OFF_ICON: usize = 20;
const OFF_TIP: usize = 24;
const TIP_CHARS: usize = 128;
const OFF_STATE: usize = OFF_TIP + TIP_CHARS * 2;
const OFF_STATE_MASK: usize = OFF_STATE + 4;
const OFF_INFO: usize = OFF_STATE_MASK + 4;
const OFF_VERSION: usize = OFF_INFO + 256 * 2;
const OFF_INFO_TITLE: usize = OFF_VERSION + 4;
const OFF_INFO_FLAGS: usize = OFF_INFO_TITLE + 64 * 2;
const OFF_GUID: usize = OFF_INFO_FLAGS + 4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotifyMessage {
    pub op: u32,
    pub hwnd: u32,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: Option<[u8; 16]>,
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn wide_at(b: &[u8], o: usize, chars: usize) -> String {
    let end = (o + chars * 2).min(b.len());
    let u: Vec<u16> =
        b.get(o..end).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&u)
}

pub fn parse(data: &[u8]) -> Option<NotifyMessage> {
    if u32_at(data, 0)? != SIGNATURE {
        return None;
    }
    let op = u32_at(data, 4)?;
    if op > NIM_SETVERSION {
        return None;
    }
    let all = &data[HEADER..];
    // Trust the smaller of the declared and the delivered size.
    let declared = u32_at(all, 0)? as usize;
    let n = &all[..declared.min(all.len())];
    let flags = u32_at(n, OFF_FLAGS)?;
    Some(NotifyMessage {
        op,
        hwnd: u32_at(n, OFF_HWND)?,
        id: u32_at(n, OFF_ID)?,
        flags,
        callback: u32_at(n, OFF_CALLBACK).unwrap_or(0),
        icon: u32_at(n, OFF_ICON).unwrap_or(0),
        tip: if flags & NIF_TIP != 0 { wide_at(n, OFF_TIP, TIP_CHARS) } else { String::new() },
        state: u32_at(n, OFF_STATE).unwrap_or(0),
        state_mask: u32_at(n, OFF_STATE_MASK).unwrap_or(0),
        version: u32_at(n, OFF_VERSION).unwrap_or(0),
        guid: if flags & NIF_GUID != 0 { n.get(OFF_GUID..OFF_GUID + 16).and_then(|g| g.try_into().ok()) } else { None },
    })
}

/// True for the volume, network and battery icons Windows itself registers. The menu bar has its own.
pub fn is_builtin_status(guid: &Option<[u8; 16]>) -> bool {
    // {7820AE73..75-23E3-4229-82C1-E41CB67D5B9C}, in memory order.
    const REST: [u8; 15] = [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
    guid.is_some_and(|g| (0x73..=0x75).contains(&g[0]) && g[1..] == REST)
}

/// The query behind `Shell_NotifyIconGetRect`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectQuery {
    /// 1 asks for the top-left corner, 2 for the width and height.
    pub part: u32,
    pub hwnd: u32,
    pub id: u32,
    pub guid: [u8; 16],
}

/// The reply: two 16-bit halves, `x`/`width` in the low one. Coordinates may be negative.
pub fn rect_answer(part: u32, rect: [i32; 4]) -> isize {
    let [l, t, r, b] = rect;
    let (x, y) = if part == 1 { (l, t) } else { (r - l, b - t) };
    ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as i32 as isize
}

pub fn parse_rect_query(data: &[u8]) -> Option<RectQuery> {
    if u32_at(data, 0)? != SIGNATURE {
        return None;
    }
    Some(RectQuery { part: u32_at(data, 4)?, hwnd: u32_at(data, 16)?, id: u32_at(data, 20)?, guid: data.get(24..40)?.try_into().ok()? })
}

/// An `SHAppBarMessage` call as it reaches the tray window. The layout is the same for 32- and
/// 64-bit callers. The answer goes back through shared memory whose handle belongs to `process`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct AppBarRequest {
    pub hwnd: u32,
    pub callback: u32,
    pub edge: u32,
    pub rect: [i32; 4],
    pub lparam: i64,
    pub message: u32,
    pub shared: u64,
    pub process: u32,
}

/// Size of the request, and of the part mirrored in shared memory.
pub const APPBAR_REQUEST: usize = 64;
pub const APPBAR_SHARED: usize = 40;

pub fn parse_appbar(b: &[u8]) -> Option<AppBarRequest> {
    if b.len() != APPBAR_REQUEST {
        return None;
    }
    let u = |o| u32_at(b, o);
    Some(AppBarRequest {
        hwnd: u(4)?,
        callback: u(8)?,
        edge: u(12)?,
        rect: [u(16)? as i32, u(20)? as i32, u(24)? as i32, u(28)? as i32],
        lparam: (u(32)? as u64 | (u(36)? as u64) << 32) as i64,
        message: u(40)?,
        shared: u(48)? as u64 | (u(52)? as u64) << 32,
        process: u(56)?,
    })
}

/// Write the edge and rectangle back in the form the caller reads.
pub fn write_appbar_answer(out: &mut [u8], edge: u32, rect: [i32; 4]) {
    out[12..16].copy_from_slice(&edge.to_le_bytes());
    for (i, v) in rect.iter().enumerate() {
        out[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample(op: u32, flags: u32, tip: &str, version: u32) -> Vec<u8> {
        let mut n = vec![0u8; OFF_GUID + 16 + 4];
        let len = n.len() as u32;
        let mut put = |o: usize, v: u32| n[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put(0, len);
        put(OFF_HWND, 0x000A_0B0C);
        put(OFF_ID, 7);
        put(OFF_FLAGS, flags);
        put(OFF_CALLBACK, 0x8001);
        put(OFF_ICON, 0x0001_0203);
        put(OFF_VERSION, version);
        for (i, c) in tip.encode_utf16().enumerate() {
            n[OFF_TIP + i * 2..OFF_TIP + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        n[OFF_GUID..OFF_GUID + 16].copy_from_slice(&[9; 16]);
        let mut d = SIGNATURE.to_le_bytes().to_vec();
        d.extend(op.to_le_bytes());
        d.extend(n);
        d
    }

    #[test]
    fn structure_matches_the_documented_size() {
        // sizeof(NOTIFYICONDATAW) with 32-bit handles is 956 bytes.
        assert_eq!(OFF_GUID + 16 + 4, 956);
    }

    #[test]
    fn reads_an_added_icon() {
        let m = parse(&sample(NIM_ADD, NIF_MESSAGE | NIF_ICON | NIF_TIP, "Sync is up to date", 0)).unwrap();
        assert_eq!((m.op, m.hwnd, m.id, m.callback, m.icon), (NIM_ADD, 0x000A_0B0C, 7, 0x8001, 0x0001_0203));
        assert_eq!(m.tip, "Sync is up to date");
        assert_eq!(m.guid, None);
        assert_eq!(parse(&sample(NIM_ADD, NIF_GUID, "", 0)).unwrap().guid, Some([9; 16]));
        assert_eq!(parse(&sample(NIM_SETVERSION, 0, "", 4)).unwrap().version, 4);
    }

    #[test]
    fn icon_position_is_corner_then_size() {
        let split = |v: isize| ((v & 0xffff) as i16, ((v >> 16) & 0xffff) as i16);
        assert_eq!(split(rect_answer(1, [1632, 0, 1660, 30])), (1632, 0));
        assert_eq!(split(rect_answer(2, [1632, 0, 1660, 30])), (28, 30));
        assert_eq!(split(rect_answer(1, [-300, -40, -272, -10])), (-300, -40), "a display to the upper left");
    }

    #[test]
    fn recognises_windows_own_status_icons() {
        let id = |n: u8| Some([n, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C]);
        assert!([0x73, 0x74, 0x75].into_iter().all(|n| is_builtin_status(&id(n))));
        assert!(!is_builtin_status(&id(0x78)), "Safely Remove Hardware stays");
        assert!(!is_builtin_status(&None) && !is_builtin_status(&Some([0x73; 16])));
    }

    #[test]
    fn appbar_requests_round_trip() {
        let mut b = vec![0u8; APPBAR_REQUEST];
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        for (o, v) in [(0, 40), (4, 0x50A2E), (8, 0x8028), (12, 1), (24, 1920), (28, 30), (40, 3), (48, 0x1F4), (56, 4242)] {
            put(o, v);
        }
        put(16, (-1920i32) as u32);
        let r = parse_appbar(&b).unwrap();
        assert_eq!((r.hwnd, r.callback, r.edge, r.message, r.shared, r.process), (0x50A2E, 0x8028, 1, 3, 0x1F4, 4242));
        assert_eq!(r.rect, [-1920, 0, 1920, 30], "displays left of the main one have negative coordinates");
        write_appbar_answer(&mut b[..APPBAR_SHARED], 3, [1, 2, 3, 4]);
        let r = parse_appbar(&b).unwrap();
        assert_eq!((r.edge, r.rect, r.hwnd), (3, [1, 2, 3, 4], 0x50A2E));
        assert!(parse_appbar(&b[..63]).is_none());
    }

    #[test]
    fn survives_hostile_input() {
        let good = sample(NIM_ADD, NIF_TIP | NIF_GUID, "x", 0);
        for len in 0..good.len() {
            let _ = parse(&good[..len]);
            let _ = parse_rect_query(&good[..len]);
        }
        let mut bad = good.clone();
        bad[0] ^= 1;
        assert!(parse(&bad).is_none(), "wrong signature");
        let mut lying = good.clone();
        lying[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&lying).is_some(), "an oversized cbSize is clamped, not trusted");
        let mut short = good;
        short[8..12].copy_from_slice(&30u32.to_le_bytes());
        let m = parse(&short).unwrap();
        assert_eq!((m.version, m.guid), (0, None), "fields past the declared size are ignored");
    }
}
