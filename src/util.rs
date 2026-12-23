//! 時間與日期工具（不引 chrono/time crate）。

/// 現在時間（UTC Unix 秒）。
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 西元日期（Howard Hinnant 的 civil_from_days）。
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + if m <= 2 { 1 } else { 0 }, m as u32, d as u32)
}

fn split_unix(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    let hh = (rem / 3600) as u32;
    let mm = ((rem % 3600) / 60) as u32;
    let ss = (rem % 60) as u32;
    (y, m, d, hh, mm, ss)
}

/// UTC ISO 8601：`YYYY-MM-DDTHH:MM:SSZ`。
pub fn iso_from_unix(secs: i64) -> String {
    let (y, m, d, hh, mm, ss) = split_unix(secs);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub fn iso_now() -> String {
    iso_from_unix(now_unix())
}

/// 台北日期 `YYYY-MM-DD`（UTC+8）。
pub fn taipei_date_from_unix(secs: i64) -> String {
    let (y, m, d, _, _, _) = split_unix(secs + 8 * 3600);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn taipei_date() -> String {
    taipei_date_from_unix(now_unix())
}

fn month_num(s: &str) -> Option<u32> {
    match s.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

/// 把 RFC 2822 日期（`Tue, 23 Dec 2026 07:00:00 +0800`）轉成 ISO 8601。
/// 已是 ISO 者原樣回傳；無法解析者原樣回傳（不丟資料）。
pub fn normalize_date(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    if s.len() >= 19 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' {
        return s.to_string();
    }
    let cleaned = s.replace(',', " ");
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    // 可能帶星期（Mon…Sun），略過
    let mut idx = 0;
    if let Some(first) = parts.first()
        && month_num(first).is_none()
        && first.chars().all(|c| c.is_ascii_alphabetic())
        && first.len() <= 4
    {
        idx = 1;
    }
    if parts.len() < idx + 5 {
        return s.to_string();
    }
    let Some(day) = parts[idx].parse::<u32>().ok() else {
        return s.to_string();
    };
    let Some(month) = month_num(parts[idx + 1]) else {
        return s.to_string();
    };
    let Ok(year) = parts[idx + 2].parse::<i64>() else {
        return s.to_string();
    };
    let time_parts: Vec<&str> = parts[idx + 3].split(':').collect();
    if time_parts.len() < 2 {
        return s.to_string();
    }
    let Ok(hh) = time_parts[0].parse::<u32>() else {
        return s.to_string();
    };
    let Ok(mm) = time_parts[1].parse::<u32>() else {
        return s.to_string();
    };
    let ss = time_parts
        .get(2)
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let tz_raw = parts.get(idx + 4).copied().unwrap_or("GMT");
    let tz = match tz_raw {
        "GMT" | "UT" | "UTC" | "Z" => "Z".to_string(),
        t if (t.starts_with('+') || t.starts_with('-')) && t.len() >= 5 => {
            format!("{}:{}", &t[..3], &t[3..5])
        }
        _ => "Z".to_string(),
    };
    format!("{year:04}-{month:02}-{day:02}T{hh:02}:{mm:02}:{ss:02}{tz}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(taipei_date_from_unix(0), "1970-01-01");
        // 2026-12-23 00:00:00 UTC → 台北 08:00 同日
        assert_eq!(iso_from_unix(1797984000), "2026-12-23T00:00:00Z");
        assert_eq!(taipei_date_from_unix(1797984000), "2026-12-23");
    }

    #[test]
    fn normalizes_rfc2822() {
        assert_eq!(
            normalize_date("Tue, 23 Dec 2026 07:00:00 +0800"),
            "2026-12-23T07:00:00+08:00"
        );
        assert_eq!(
            normalize_date("Mon, 22 Dec 2026 23:30:00 GMT"),
            "2026-12-22T23:30:00Z"
        );
        assert_eq!(
            normalize_date("2026-12-23T02:02:54+00:00"),
            "2026-12-23T02:02:54+00:00"
        );
        assert_eq!(normalize_date("不是日期"), "不是日期");
    }
}
