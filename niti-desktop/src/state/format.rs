//! Numbers the way people read them; a port of niti-app/.../lib/format.ts.

fn trim_zero(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn fmt_tokens(n: f64) -> String {
    let n = n.round();
    if n < 1000.0 {
        return format!("{n}");
    }
    if n < 100_000.0 {
        return format!("{}k", trim_zero(format!("{:.1}", n / 1000.0)));
    }
    if n < 1_000_000.0 {
        return format!("{}k", (n / 1000.0).round());
    }
    if n < 100_000_000.0 {
        return format!("{}M", trim_zero(format!("{:.2}", n / 1_000_000.0)));
    }
    format!("{}M", (n / 1_000_000.0).round())
}

pub fn fmt_int(n: f64) -> String {
    let s = format!("{}", n.round() as i64);
    let (sign, digits) = s.strip_prefix('-').map(|d| ("-", d)).unwrap_or(("", &s));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

pub fn fmt_cost(usd: f64, known: bool) -> String {
    if !known && usd == 0.0 {
        return "unknown".into();
    }
    let s = if usd >= 100.0 {
        format!("${usd:.0}")
    } else if usd >= 1.0 {
        format!("${usd:.2}")
    } else if usd > 0.0 {
        if usd < 0.01 { format!("${usd:.4}") } else { format!("${usd:.3}") }
    } else {
        "$0.00".into()
    };
    if known { s } else { format!("{s}+") }
}

pub fn fmt_ago(ms: i64, now: i64) -> String {
    let d = (now - ms).max(0);
    if d < 45_000 {
        return "just now".into();
    }
    if d < 3_600_000 {
        return format!("{}m ago", (d as f64 / 60_000.0).round());
    }
    if d < 86_400_000 {
        return format!("{}h ago", (d as f64 / 3_600_000.0).round());
    }
    format!("{}d ago", (d as f64 / 86_400_000.0).round())
}

/// Sizes the way Finder shows them (decimal).
pub fn fmt_bytes(n: f64) -> String {
    if !n.is_finite() || n <= 0.0 {
        return "0 B".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut n = n;
    let mut i = 0;
    while n >= 1000.0 && i < units.len() - 1 {
        n /= 1000.0;
        i += 1;
    }
    let num = if n >= 100.0 || i == 0 { format!("{}", n.round()) } else { trim_zero(format!("{n:.1}")) };
    format!("{num} {}", units[i])
}

/// 4022468096 → "4B", 30_500_000_000 → "30.5B", 600M stays "600M".
pub fn fmt_params(n: Option<f64>) -> String {
    let Some(n) = n.filter(|n| *n > 0.0) else { return "?".into() };
    if n < 1e9 {
        return format!("{}M", (n / 1e6).round());
    }
    let b = n / 1e9;
    if b >= 10.0 { format!("{}B", trim_zero(format!("{:.1}", (b * 10.0).round() / 10.0))) } else { format!("{}B", trim_zero(format!("{b:.1}"))) }
}

/// 4991826 → "5M", 1427665 → "1.4M", 566 → "566".
pub fn fmt_count(n: f64) -> String {
    if n < 1000.0 {
        return format!("{}", n.round());
    }
    if n < 1_000_000.0 {
        let s = if n < 10_000.0 { format!("{:.1}", n / 1000.0) } else { format!("{:.0}", n / 1000.0) };
        return format!("{}k", trim_zero(s));
    }
    let s = if n < 10_000_000.0 { format!("{:.1}", n / 1e6) } else { format!("{:.0}", n / 1e6) };
    format!("{}M", trim_zero(s))
}

pub fn fmt_eta(remaining: f64, bytes_per_sec: f64) -> String {
    if bytes_per_sec <= 0.0 || remaining <= 0.0 {
        return String::new();
    }
    let s = (remaining / bytes_per_sec).round() as i64;
    if s < 60 {
        format!("{s}s left")
    } else if s < 3600 {
        format!("{}m left", (s as f64 / 60.0).round())
    } else {
        format!("{}h {}m left", s / 3600, ((s % 3600) as f64 / 60.0).round())
    }
}

pub fn basename(p: &str) -> String {
    p.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(p).to_string()
}

pub fn short_path(p: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && p.starts_with(&home) => format!("~{}", &p[home.len()..]),
        _ => p.to_string(),
    }
}

pub fn greeting(hour: u32) -> &'static str {
    match hour {
        0..=4 => "Up late",
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_tokens(999.0), "999");
        assert_eq!(fmt_tokens(1500.0), "1.5k");
        assert_eq!(fmt_tokens(2000.0), "2k");
        assert_eq!(fmt_tokens(250_000.0), "250k");
        assert_eq!(fmt_tokens(1_250_000.0), "1.25M");
        assert_eq!(fmt_int(1234567.0), "1,234,567");
        assert_eq!(fmt_cost(1.5, true), "$1.50");
        assert_eq!(fmt_cost(0.005, true), "$0.0050");
        assert_eq!(fmt_cost(0.0, false), "unknown");
        assert_eq!(fmt_bytes(4_900_000_000.0), "4.9 GB");
        assert_eq!(fmt_params(Some(4_022_468_096.0)), "4B");
        assert_eq!(fmt_params(Some(30_500_000_000.0)), "30.5B");
        assert_eq!(fmt_count(1_427_665.0), "1.4M");
        assert_eq!(basename("/a/b/c.ts"), "c.ts");
    }
}
