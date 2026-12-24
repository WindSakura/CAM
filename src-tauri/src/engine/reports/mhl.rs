use super::HashedEntry;
use crate::engine::models::ImportReport;
use chrono::{DateTime, SecondsFormat, Utc};

pub(super) fn render(
    report: &ImportReport,
    entries: &[HashedEntry],
    generated_at: DateTime<Utc>,
    zero_count: usize,
) -> Result<String, String> {
    let started = DateTime::parse_from_rfc3339(&report.started)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|error| format!("报告开始时间不是合法时间：{error}"))?;
    let finished = DateTime::parse_from_rfc3339(&report.finished)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|error| format!("报告完成时间不是合法时间：{error}"))?;
    let creator_user = creator_field(&["USERNAME", "USER", "LOGNAME"], "CAM");
    let creator_host = creator_field(&["COMPUTERNAME", "HOSTNAME"], "localhost");
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<hashlist version=\"1.1\">\n");
    out.push_str("  <creationdate>");
    out.push_str(&xs_datetime(generated_at)?);
    out.push_str("</creationdate>\n");
    out.push_str("  <creatorinfo>\n");
    out.push_str("    <name>CAM</name>\n");
    out.push_str("    <username>");
    out.push_str(&xml_escape(&creator_user)?);
    out.push_str("</username>\n");
    out.push_str("    <hostname>");
    out.push_str(&xml_escape(&creator_host)?);
    out.push_str("</hostname>\n");
    out.push_str("    <tool>CAM 4.2.2</tool>\n");
    out.push_str("    <source>");
    out.push_str(&xml_escape(&report.root)?);
    out.push_str("</source>\n");
    out.push_str("    <startdate>");
    out.push_str(&xs_datetime(started)?);
    out.push_str("</startdate>\n");
    out.push_str("    <finishdate>");
    out.push_str(&xs_datetime(finished)?);
    out.push_str("</finishdate>\n");
    if zero_count > 0 {
        out.push_str("    <log>");
        let note = format!(
            "零字节文件因 MediaHashList 1.1 XSD 的 size 要求为正整数未列入本清单：{} 个；详见同名前缀 TXT 与 PDF 报告。",
            zero_count
        );
        out.push_str(&xml_escape(&note)?);
        out.push_str("</log>\n");
    }
    out.push_str("  </creatorinfo>\n");
    let hash_date = xs_datetime(generated_at)?;
    let mut hashed_count = 0usize;
    for entry in entries {
        if entry.size == 0 {
            continue;
        }
        hashed_count += 1;
        out.push_str("  <hash>\n");
        out.push_str("    <file>");
        out.push_str(&xml_escape(&entry.relative)?);
        out.push_str("</file>\n");
        out.push_str("    <size>");
        out.push_str(&entry.size.to_string());
        out.push_str("</size>\n");
        out.push_str("    <lastmodificationdate>");
        out.push_str(&xs_datetime(entry.modified)?);
        out.push_str("</lastmodificationdate>\n");
        out.push_str("    <xxhash64be>");
        out.push_str(&format!("{:016x}", entry.xxhash64));
        out.push_str("</xxhash64be>\n");
        out.push_str("    <hashdate>");
        out.push_str(&hash_date);
        out.push_str("</hashdate>\n");
        out.push_str("  </hash>\n");
    }
    if hashed_count == 0 {
        return Err("MHL 1.1 XSD 要求至少一条大小大于 0 的文件记录".into());
    }
    out.push_str("</hashlist>\n");
    Ok(out)
}

fn xs_datetime(value: DateTime<Utc>) -> Result<String, String> {
    let year = chrono::Datelike::year(&value);
    if !(1..=9999).contains(&year) {
        return Err("时间超出 MHL 支持的日期范围".into());
    }
    Ok(value.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn creator_field(names: &[&str], fallback: &str) -> String {
    for name in names {
        if let Ok(value) = std::env::var(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() && trimmed.chars().all(is_xml_char) {
                return trimmed.to_string();
            }
        }
    }
    fallback.to_string()
}

fn is_xml_char(value: char) -> bool {
    let code = value as u32;
    matches!(code, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

pub(super) fn xml_escape(value: &str) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        if !is_xml_char(character) {
            return Err(format!("文本包含 XML 不允许的控制字符：U+{:04X}", character as u32));
        }
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(character),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_xml_special_characters_and_rejects_controls() {
        assert_eq!(
            xml_escape("中文/<目录>&\"'文件.mhl").unwrap(),
            "中文/&lt;目录&gt;&amp;&quot;&apos;文件.mhl"
        );
        assert!(xml_escape("bad\u{0001}name").is_err());
        assert!(xml_escape("ok\tline\n").is_ok());
    }
}
