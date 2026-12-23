//! Human-readable byte size and duration parsing/formatting used in `hoplet.toml`.

use anyhow::{Result, bail};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;
const TIB: u64 = 1024 * 1024 * 1024 * 1024;

/// Parse a human memory string (`"512M"`, `"1.5G"`, `"256Mi"`, `"64K"`, `"536870912"`) into bytes.
pub fn parse_bytes(raw: &str) -> Result<u64> {
    let s = raw.trim();
    if s.is_empty() {
        bail!("empty byte size");
    }
    let split = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let (num_str, unit_raw) = s.split_at(split);
    if num_str.is_empty() {
        bail!("invalid byte size `{raw}`");
    }
    let unit = unit_raw.trim().to_ascii_lowercase();
    let mult: u64 = match unit.as_str() {
        "" | "b" => 1,
        "k" | "kb" | "ki" | "kib" => KIB,
        "m" | "mb" | "mi" | "mib" => MIB,
        "g" | "gb" | "gi" | "gib" => GIB,
        "t" | "tb" | "ti" | "tib" => TIB,
        _ => bail!("unknown size unit `{unit_raw}` in `{raw}`"),
    };
    if num_str.contains('.') {
        let val: f64 = num_str
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid number `{num_str}` in `{raw}`"))?;
        if !val.is_finite() || val < 0.0 {
            bail!("invalid byte size `{raw}`");
        }
        Ok((val * mult as f64).round() as u64)
    } else {
        let val: u64 = num_str
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid integer `{num_str}` in `{raw}`"))?;
        val.checked_mul(mult)
            .ok_or_else(|| anyhow::anyhow!("byte size `{raw}` overflows u64"))
    }
}

/// Format bytes into a concise human string (`"512M"`, `"1.5G"`, `"64K"`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0".into();
    }
    if bytes >= GIB && bytes % (GIB / 4) == 0 {
        if bytes % GIB == 0 {
            return format!("{}G", bytes / GIB);
        }
        let g = bytes as f64 / GIB as f64;
        return format!("{}G", trim_float(g));
    }
    if bytes >= MIB && bytes % MIB == 0 {
        return format!("{}M", bytes / MIB);
    }
    if bytes >= MIB {
        let m = bytes as f64 / MIB as f64;
        return format!("{}M", trim_float(m));
    }
    if bytes >= KIB && bytes % KIB == 0 {
        return format!("{}K", bytes / KIB);
    }
    format!("{bytes}B")
}

/// Format `bytes` while preserving the suffix style the user previously wrote (e.g. `"Mi"`, `"MB"`, `"G"`).
pub fn format_bytes_matching_style(bytes: u64, existing: Option<&str>) -> String {
    let Some(prev) = existing.map(str::trim).filter(|s| !s.is_empty()) else {
        return format_bytes(bytes);
    };
    let split = prev
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(prev.len());
    let unit = prev[split..].trim();
    match unit {
        "Mi" | "MiB" if bytes >= MIB => {
            if bytes % MIB == 0 {
                format!("{}{unit}", bytes / MIB)
            } else {
                format!("{}{unit}", trim_float(bytes as f64 / MIB as f64))
            }
        }
        "MB" | "M" if bytes >= MIB && (bytes < GIB || unit == "MB") => {
            if bytes % MIB == 0 {
                format!("{}{unit}", bytes / MIB)
            } else {
                format!("{}{unit}", trim_float(bytes as f64 / MIB as f64))
            }
        }
        "Gi" | "GiB" | "GB" | "G" if bytes >= GIB => {
            if bytes % GIB == 0 {
                format!("{}{unit}", bytes / GIB)
            } else {
                format!("{}{unit}", trim_float(bytes as f64 / GIB as f64))
            }
        }
        "Ki" | "KiB" | "KB" | "K" if bytes >= KIB && bytes < MIB => {
            format!("{}{unit}", bytes / KIB)
        }
        _ => format_bytes(bytes),
    }
}

/// Parse a human duration (`"off"`, `"30s"`, `"10m"`, `"1h"`, `"7d"`, or raw seconds).
/// Returns `Ok(0)` for `"off"` / `"0"` / `"disabled"`.
pub fn parse_duration(raw: &str) -> Result<u64> {
    let s = raw.trim();
    if s.is_empty() {
        bail!("empty duration");
    }
    let lower = s.to_ascii_lowercase();
    if matches!(lower.as_str(), "off" | "none" | "disabled" | "false" | "0") {
        return Ok(0);
    }
    let split = lower
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(lower.len());
    let (num_str, unit) = lower.split_at(split);
    if num_str.is_empty() {
        bail!("invalid duration `{raw}`");
    }
    let val: u64 = num_str
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid duration `{raw}`"))?;
    let mult: u64 = match unit.trim() {
        "" | "s" | "sec" | "secs" => 1,
        "m" | "min" | "mins" => 60,
        "h" | "hr" | "hrs" => 3600,
        "d" | "day" | "days" => 86_400,
        other => bail!("unknown duration unit `{other}` in `{raw}`"),
    };
    val.checked_mul(mult)
        .ok_or_else(|| anyhow::anyhow!("duration `{raw}` overflows u64"))
}

/// Shortest gap allowed between scheduled backups.
pub const MIN_BACKUP_INTERVAL_SECS: u64 = 3600;

/// Parse a backup schedule (`hourly`, `daily`, `weekly`, or a gap like `6h` or `2d`)
/// into the seconds between backups.
pub fn parse_backup_schedule(raw: &str) -> Result<u64> {
    let secs = match raw.trim().to_ascii_lowercase().as_str() {
        "hourly" => 3600,
        "daily" => 86_400,
        "weekly" => 7 * 86_400,
        other => match parse_duration(other) {
            Ok(secs) => secs,
            Err(_) => bail!(
                "unknown backup schedule `{raw}`; use hourly, daily, weekly, or a gap like 6h or 2d"
            ),
        },
    };
    if secs < MIN_BACKUP_INTERVAL_SECS {
        bail!("backup schedule `{raw}` is too short; the minimum is 1h");
    }
    Ok(secs)
}

/// Format seconds into a concise human string (`"off"`, `"30s"`, `"10m"`, `"7d"`).
pub fn format_duration(secs: u64) -> String {
    if secs == 0 {
        return "off".into();
    }
    if secs % 86_400 == 0 {
        return format!("{}d", secs / 86_400);
    }
    if secs % 3600 == 0 {
        return format!("{}h", secs / 3600);
    }
    if secs % 60 == 0 {
        return format!("{}m", secs / 60);
    }
    format!("{secs}s")
}

/// Convert bytes to megabytes (rounding up to at least 1 MB if non-zero).
pub fn bytes_to_mb(bytes: u64) -> u32 {
    if bytes == 0 {
        return 0;
    }
    u32::try_from(bytes.div_ceil(MIB)).unwrap_or(u32::MAX)
}

/// Convert megabytes to bytes.
pub fn mb_to_bytes(mb: u32) -> u64 {
    u64::from(mb) * MIB
}

fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_bytes() {
        assert_eq!(parse_bytes("512M").unwrap(), 512 * MIB);
        assert_eq!(parse_bytes("1.5G").unwrap(), 1536 * MIB);
        assert_eq!(parse_bytes("536870912").unwrap(), 512 * MIB);
        assert_eq!(format_bytes(512 * MIB), "512M");
        assert_eq!(format_bytes(1536 * MIB), "1.5G");
        assert_eq!(
            format_bytes_matching_style(768 * MIB, Some("512Mi")),
            "768Mi"
        );
    }

    #[test]
    fn parses_and_formats_durations() {
        assert_eq!(parse_duration("off").unwrap(), 0);
        assert_eq!(parse_duration("30s").unwrap(), 30);
        assert_eq!(parse_duration("10m").unwrap(), 600);
        assert_eq!(parse_duration("7d").unwrap(), 604_800);
        assert_eq!(format_duration(0), "off");
        assert_eq!(format_duration(600), "10m");
        assert_eq!(format_duration(604_800), "7d");
    }
}
