use std::fmt::Write as _;

const PAGE_WIDTH: f64 = 595.0;
const PAGE_HEIGHT: f64 = 842.0;
const MARGIN_LEFT: f64 = 45.0;
const MARGIN_TOP: f64 = 40.0;
const MARGIN_BOTTOM: f64 = 52.0;
const FOOTER_Y: f64 = 22.0;
const TEXT_WIDTH: f64 = 500.0;

pub(super) struct Line {
    pub text: String,
    pub size: f32,
}

struct WrappedLine {
    text: String,
    size: f32,
}

pub(super) fn render(lines: &[Line]) -> Result<Vec<u8>, String> {
    let mut wrapped = Vec::new();
    for line in lines {
        if !line.size.is_finite() || line.size < 4.0 || line.size > 72.0 {
            return Err("PDF 字号不合法".into());
        }
        let max_chars = ((TEXT_WIDTH / f64::from(line.size)).floor() as usize).max(1);
        if line.text.is_empty() {
            wrapped.push(WrappedLine { text: String::new(), size: line.size });
            continue;
        }
        for chunk in wrap_chars(&line.text, max_chars) {
            wrapped.push(WrappedLine { text: chunk, size: line.size });
        }
    }
    let pages = paginate(&wrapped);
    let page_count = pages.len();
    let mut streams = Vec::with_capacity(page_count);
    for (index, page) in pages.iter().enumerate() {
        streams.push(page_stream(page, index + 1, page_count)?);
    }
    build_pdf(&streams)
}

fn wrap_chars(text: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(max_chars).map(|chunk| chunk.iter().collect()).collect()
}

fn line_step(size: f32) -> f64 {
    (f64::from(size) * 1.45).max(10.0)
}

fn paginate(lines: &[WrappedLine]) -> Vec<Vec<&WrappedLine>> {
    let mut pages: Vec<Vec<&WrappedLine>> = Vec::new();
    let mut current: Vec<&WrappedLine> = Vec::new();
    let mut y = PAGE_HEIGHT - MARGIN_TOP;
    for line in lines {
        let step = line_step(line.size);
        if !current.is_empty() && y - step < MARGIN_BOTTOM {
            pages.push(current);
            current = Vec::new();
            y = PAGE_HEIGHT - MARGIN_TOP;
        }
        current.push(line);
        y -= step;
    }
    if !current.is_empty() || pages.is_empty() {
        pages.push(current);
    }
    pages
}

fn encode_text(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len() * 4);
    for unit in text.encode_utf16() {
        write!(&mut out, "{unit:04X}").expect("writing to String cannot fail");
    }
    Ok(out)
}

fn page_stream(lines: &[&WrappedLine], page: usize, total: usize) -> Result<Vec<u8>, String> {
    let mut content = String::new();
    content.push_str("BT\n");
    let mut y = PAGE_HEIGHT - MARGIN_TOP;
    for line in lines {
        if !line.text.is_empty() {
            let encoded = encode_text(&line.text)?;
            writeln!(
                &mut content,
                "/F1 {} Tf 1 0 0 1 {:.2} {:.2} Tm <{}> Tj",
                line.size, MARGIN_LEFT, y, encoded
            )
            .expect("writing to String cannot fail");
        }
        y -= line_step(line.size);
    }
    content.push_str("ET\n");
    let footer = format!("第 {} / {} 页", page, total);
    let encoded_footer = encode_text(&footer)?;
    writeln!(
        &mut content,
        "BT\n/F1 9 Tf 1 0 0 1 {:.2} {:.2} Tm <{}> Tj\nET",
        MARGIN_LEFT, FOOTER_Y, encoded_footer
    )
    .expect("writing to String cannot fail");
    Ok(content.into_bytes())
}

fn build_pdf(streams: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let page_count = streams.len();
    let page_ids: Vec<usize> = (0..page_count).map(|index| 8 + index * 2).collect();
    let content_ids: Vec<usize> = (0..page_count).map(|index| 9 + index * 2).collect();
    let max_id = 7 + page_count * 2;
    let mut offsets = vec![0usize; max_id + 1];
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    begin_object(&mut out, &mut offsets, 1);
    out.extend_from_slice(b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    begin_object(&mut out, &mut offsets, 2);
    out.extend_from_slice(b"<</Type /Pages /Kids [");
    for (index, id) in page_ids.iter().enumerate() {
        if index > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(format!("{} 0 R", id).as_bytes());
    }
    out.extend_from_slice(
        format!("] /Count {} >>\nendobj\n", page_count).as_bytes(),
    );
    begin_object(&mut out, &mut offsets, 3);
    out.extend_from_slice(
        b"<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H /DescendantFonts [4 0 R] /ToUnicode 7 0 R >>\nendobj\n",
    );
    begin_object(&mut out, &mut offsets, 4);
    out.extend_from_slice(
        b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> /FontDescriptor 5 0 R /DW 1000 >>\nendobj\n",
    );
    begin_object(&mut out, &mut offsets, 5);
    out.extend_from_slice(
        b"<< /Type /FontDescriptor /FontName /STSong-Light /Flags 4 /FontBBox [-25 -254 1000 880] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 880 /StemV 80 >>\nendobj\n",
    );
    begin_object(&mut out, &mut offsets, 6);
    let title = encode_text("CAM 导入报告")?;
    out.extend_from_slice(
        format!(
            "<< /Producer (CAM 4.2.2) /Creator (CAM) /Title <FEFF{}> >>\nendobj\n",
            title
        )
        .as_bytes(),
    );
    begin_object(&mut out, &mut offsets, 7);
    let cmap = to_unicode_cmap();
    out.extend_from_slice(
        format!("<< /Length {} >>\nstream\n", cmap.len()).as_bytes(),
    );
    out.extend_from_slice(cmap);
    out.extend_from_slice(b"\nendstream\nendobj\n");

    for (index, stream) in streams.iter().enumerate() {
        begin_object(&mut out, &mut offsets, page_ids[index]);
        out.extend_from_slice(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.0} {:.0}] /Resources << /Font << /F1 3 0 R >> /ProcSet [/PDF /Text] >> /Contents {} 0 R >>\nendobj\n",
                PAGE_WIDTH, PAGE_HEIGHT, content_ids[index]
            )
            .as_bytes(),
        );
        begin_object(&mut out, &mut offsets, content_ids[index]);
        out.extend_from_slice(
            format!("<< /Length {} >>\nstream\n", stream.len()).as_bytes(),
        );
        out.extend_from_slice(stream);
        out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_offset = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", max_id + 1).as_bytes(),
    );
    for id in 1..=max_id {
        let offset = offsets[id];
        if offset > 9_999_999_999 {
            return Err("PDF 文件过大，偏移超出标准 xref 范围".into());
        }
        out.extend_from_slice(format!("{:010} 00000 n \n", offset).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{}\n%%EOF\n",
            max_id + 1,
            xref_offset
        )
        .as_bytes(),
    );
    Ok(out)
}

fn begin_object(out: &mut Vec<u8>, offsets: &mut [usize], id: usize) {
    offsets[id] = out.len();
    out.extend_from_slice(format!("{} 0 obj\n", id).as_bytes());
}

fn to_unicode_cmap() -> &'static [u8] {
    b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfrange\n<0000> <FFFF> <0000>\nendbfrange\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_utf16(text: &str) -> String {
        encode_text(text).expect("valid text")
    }

    #[test]
    fn wraps_long_lines_without_losing_characters() {
        let text = "很长的中文路径/目录/文件名称/ABC_1234567890/更多字符用于测试自动换行与不丢字";
        let chunks = wrap_chars(text, 10);
        assert_eq!(chunks.concat(), text);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 10));
    }

    #[test]
    fn long_report_is_paginated_with_page_numbers() {
        let mut lines = vec![Line { text: "CAM 导入报告".into(), size: 16.0 }];
        for index in 0..80 {
            lines.push(Line {
                text: format!("[{}] 中文目录/{} && 长路径_{} 用于分页测试", index + 1, index, "x".repeat(70)),
                size: 9.0,
            });
        }
        let pdf = render(&lines).expect("render pdf");
        let start = b"%PDF-1.4\n";
        assert!(pdf.starts_with(start));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        let page_count = text
            .split("/Count ")
            .nth(1)
            .and_then(|tail| tail.split_whitespace().next())
            .and_then(|value| value.parse::<usize>().ok())
            .expect("page count");
        assert!(page_count >= 2, "page_count={page_count}");
        assert_eq!(text.matches("/Type /Page ").count(), page_count);
        for page in 1..=page_count {
            let footer = hex_utf16(&format!("第 {} / {} 页", page, page_count));
            assert!(text.contains(&footer), "missing footer for page {page}");
        }
        assert!(text.contains("startxref"));
        assert!(text.contains("/ToUnicode 7 0 R"));
    }
}
