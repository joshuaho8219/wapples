//! Calendar arithmetic (proleptic Gregorian).

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 31,
    }
}

/// 0 = Sunday.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + T[m as usize - 1] + d as i32).rem_euclid(7) as u32
}

/// Days since the first of January 1970.
pub fn days(y: i32, m: u32, d: u32) -> i64 {
    // Counted in years that begin in March, so that a leap day is the last one.
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((m as i64 + 9) % 12) + 2) / 5 + d as i64 - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub fn add_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let t = y * 12 + m as i32 - 1 + delta;
    (t.div_euclid(12), t.rem_euclid(12) as u32 + 1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub day: u32,
    pub in_month: bool,
}

/// Six weeks starting on `first_dow` (0 = Sunday).
pub fn month_grid(y: i32, m: u32, first_dow: u32) -> [Cell; 42] {
    let lead = (weekday(y, m, 1) + 7 - first_dow) % 7;
    let n = days_in_month(y, m);
    let (py, pm) = add_months(y, m, -1);
    let pn = days_in_month(py, pm);
    std::array::from_fn(|i| {
        let i = i as u32;
        if i < lead {
            Cell { day: pn - lead + i + 1, in_month: false }
        } else if i < lead + n {
            Cell { day: i - lead + 1, in_month: true }
        } else {
            Cell { day: i - lead - n + 1, in_month: false }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_from_1970() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1) - days(2000, 2, 28), 2);
        assert_eq!(days(2027, 1, 1), 20819);
        assert_eq!(days(1969, 12, 31), -1);
    }

    #[test]
    fn known_weekdays() {
        assert_eq!(weekday(2026, 12, 31), 4);
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!(weekday(2024, 2, 29), 4);
    }

    #[test]
    fn grid_is_contiguous() {
        let g = month_grid(2027, 1, 1);
        assert_eq!(g[0], Cell { day: 28, in_month: false });
        assert_eq!(g[4], Cell { day: 1, in_month: true });
        assert_eq!(g.iter().filter(|c| c.in_month).count(), 31);
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
    }
}
