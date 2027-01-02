//! Launcher-style matching: exact, prefix, word-start, acronym, substring, then subsequence.

/// Higher is better; `None` means no match. Both sides are compared case-insensitively.
pub fn score(query: &str, name: &str) -> Option<i32> {
    let q: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() {
        return Some(0);
    }
    let orig: Vec<char> = name.chars().collect();
    let n: Vec<char> = orig.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    if n.is_empty() || q.len() > n.len() * 2 {
        return None;
    }
    let length_penalty = (n.len() as i32 - q.len() as i32).min(40);
    if n == q {
        return Some(1000);
    }
    if n.starts_with(&q) {
        return Some(900 - length_penalty);
    }
    let starts: Vec<usize> = (0..n.len()).filter(|&i| is_word_start(&orig, i)).collect();
    for (k, &i) in starts.iter().enumerate() {
        if n[i..].starts_with(&q) {
            return Some(780 - (k as i32).min(10) * 8 - length_penalty);
        }
    }
    // Acronym: "vsc" finds "Visual Studio Code".
    if q.len() >= 2 {
        let initials: Vec<char> = starts.iter().map(|&i| n[i]).collect();
        if initials.starts_with(&q) {
            return Some(700 - (initials.len() as i32 - q.len() as i32) * 5);
        }
    }
    // Every query word begins some word of the name, in any order.
    let qs: String = q.iter().collect();
    let words: Vec<Vec<char>> = qs.split_whitespace().map(|w| w.chars().collect()).collect();
    if words.len() > 1 && words.iter().all(|w| starts.iter().any(|&i| n[i..].starts_with(w))) {
        return Some(650 - length_penalty);
    }
    if q.len() >= 2 {
        if let Some(i) = (0..=n.len().saturating_sub(q.len())).find(|&i| n[i..].starts_with(&q)) {
            return Some(500 - (i as i32).min(40) - length_penalty);
        }
    }
    // Subsequence, only for longer queries: short ones match almost anything.
    if q.len() < 3 {
        return None;
    }
    let (mut i, mut s, mut prev) = (0usize, 300i32, None::<usize>);
    for &c in q.iter().filter(|c| !c.is_whitespace()) {
        // Scattered letters only count when the first one begins a word; otherwise "reg" finds "Microsoft Edge".
        let j = (i..n.len()).find(|&j| n[j] == c && (prev.is_some() || is_word_start(&orig, j)))?;
        match prev {
            Some(p) if j == p + 1 => s += 4,
            Some(p) => s -= ((j - p) as i32).min(20) * 4,
            None => s -= (j as i32).min(20) * 3,
        }
        if is_word_start(&orig, j) {
            s += 10;
        }
        prev = Some(j);
        i = j + 1;
    }
    let s = s - length_penalty;
    (s > 260).then_some(s)
}

fn is_word_start(s: &[char], i: usize) -> bool {
    if !s[i].is_alphanumeric() {
        return false;
    }
    if i == 0 {
        return true;
    }
    let p = s[i - 1];
    !p.is_alphanumeric() || (s[i].is_uppercase() && p.is_lowercase()) || (s[i].is_ascii_digit() && !p.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best<'a>(q: &str, names: &[&'a str]) -> &'a str {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1).unwrap_or("-")
    }

    #[test]
    fn ranks_like_a_launcher() {
        let apps = [
            "Visual Studio Code",
            "Notepad",
            "Notepad++",
            "Paint",
            "Microsoft Paint 3D",
            "Windows PowerShell",
            "PowerPoint",
            "Google Chrome",
            "Calculator",
            "Command Prompt",
        ];
        assert_eq!(best("note", &apps), "Notepad");
        assert_eq!(best("vsc", &apps), "Visual Studio Code");
        assert_eq!(best("code", &apps), "Visual Studio Code");
        assert_eq!(best("chrome", &apps), "Google Chrome");
        assert_eq!(best("cp", &apps), "Command Prompt");
        assert_eq!(best("power", &apps), "PowerPoint");
        assert_eq!(best("shell", &apps), "Windows PowerShell");
        assert_eq!(best("calculater", &apps), "-");
        assert_eq!(best("clcltr", &apps), "Calculator");
        assert_eq!(best("studio code", &apps), "Visual Studio Code");
    }

    #[test]
    fn no_noise_from_short_queries() {
        assert_eq!(score("zq", "Notepad"), None);
        assert_eq!(score("nd", "Notepad"), None);
        assert_eq!(score("reg", "Microsoft Edge"), None);
        assert_eq!(score("reg", "Server Manager"), None);
        assert!(score("reg", "Registry Editor").is_some());
    }

    #[test]
    fn handles_non_latin() {
        assert!(score("блок", "Блокнот").is_some());
        assert!(score("设", "设置").is_some());
    }
}
