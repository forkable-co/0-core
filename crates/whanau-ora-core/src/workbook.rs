//! Minimal, dependency-free XLSX package: inline text cells, never formulas or macros.
//! ZIP uses stored entries and CRC32. All paths are fixed by the exporter, never supplied by users.
use crate::Result;
use crate::reporting::{self, ReportRow};

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn col(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s
}
fn sheet(rows: &[Vec<String>], numeric_columns: &[usize]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
    );
    for (r, row) in rows.iter().enumerate() {
        out.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, v) in row.iter().enumerate() {
            if r > 0 && numeric_columns.contains(&c) && v.parse::<f64>().is_ok_and(f64::is_finite) {
                out.push_str(&format!(
                    "<c r=\"{}{}\" t=\"n\"><v>{}</v></c>",
                    col(c),
                    r + 1,
                    xml(v)
                ));
                continue;
            }
            out.push_str(&format!(
                "<c r=\"{}{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                col(c),
                r + 1,
                xml(v)
            ));
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    out
}
fn u16le(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes());
}
fn u32le(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes());
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    !crc
}
fn zip(files: Vec<(String, String)>) -> Vec<u8> {
    let mut out = vec![];
    let mut directory = vec![];
    let count = files.len() as u16;
    for (name, body) in files {
        let bytes = body.as_bytes();
        let size = bytes.len() as u32;
        let crc = crc32(bytes);
        let offset = out.len() as u32;
        u32le(&mut out, 0x04034b50);
        u16le(&mut out, 20);
        u16le(&mut out, 0x800);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 33);
        u32le(&mut out, crc);
        u32le(&mut out, size);
        u32le(&mut out, size);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend(name.as_bytes());
        out.extend(bytes);
        u32le(&mut directory, 0x02014b50);
        u16le(&mut directory, 20);
        u16le(&mut directory, 20);
        u16le(&mut directory, 0x800);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u16le(&mut directory, 33);
        u32le(&mut directory, crc);
        u32le(&mut directory, size);
        u32le(&mut directory, size);
        u16le(&mut directory, name.len() as u16);
        for _ in 0..4 {
            u16le(&mut directory, 0);
        }
        u32le(&mut directory, 0);
        u32le(&mut directory, offset);
        directory.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let len = directory.len() as u32;
    out.extend(directory);
    u32le(&mut out, 0x06054b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, count);
    u16le(&mut out, count);
    u32le(&mut out, len);
    u32le(&mut out, start);
    u16le(&mut out, 0);
    out
}
pub fn export(rows: &[ReportRow]) -> Result<Vec<u8>> {
    let c = reporting::catalog()?;
    let mut sheets = vec![];
    sheets.push((
        "Index".into(),
        vec![vec!["Description".into(), "Link to worksheet".into()]],
    ));
    sheets.push((
        "Legend".into(),
        vec![
            vec!["Care0 Whānau Ora reviewed report".into()],
            vec![c.version.clone()],
            vec![
                "Blank values are not inferred; all text is exported as text, never formulas."
                    .into(),
            ],
        ],
    ));
    for report in &c.reports {
        let mut data = vec![report.fields.iter().map(|f| f.name.clone()).collect()];
        for row in rows.iter().filter(|r| r.report == report.name) {
            data.push(
                report
                    .fields
                    .iter()
                    .map(|f| row.values.get(&f.name).cloned().unwrap_or_default())
                    .collect(),
            );
        }
        sheets.push((report.name.clone(), data));
    }
    let headers: Vec<String> = c.reference.keys().cloned().collect();
    let mut refs = vec![headers.clone()];
    for i in 0..c.reference.values().map(Vec::len).max().unwrap_or(0) {
        refs.push(
            headers
                .iter()
                .map(|h| c.reference[h].get(i).cloned().unwrap_or_default())
                .collect(),
        );
    }
    sheets.push(("Dropdown reference".into(), refs));
    // Salary amounts are organisation-specific reference data, never imported as policy.
    sheets.push(("Navigator Pay reference".into(),vec![vec!["Scale".into(),"Pay".into()],vec!["Configure confirmed organisation pay reference; source example salaries were not imported.".into()]]));
    let mut files = vec![];
    let mut types = String::from(
        "<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>",
    );
    let mut book = String::from(
        "<?xml version=\"1.0\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    let mut rels = String::from(
        "<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (i, (name, rows)) in sheets.iter().enumerate() {
        let n = i + 1;
        book.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            xml(name)
        ));
        rels.push_str(&format!("<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"));
        types.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
        let numeric_columns: Vec<usize> = c
            .reports
            .iter()
            .find(|r| r.name == *name)
            .map(|r| {
                r.fields
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| {
                        f.kind.to_lowercase() == "integer"
                            || f.kind.to_lowercase().contains("currency")
                            || f.name == "nav_FTE"
                    })
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default();
        files.push((
            format!("xl/worksheets/sheet{n}.xml"),
            sheet(rows, &numeric_columns),
        ));
    }
    book.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    types.push_str("</Types>");
    files.push(("xl/workbook.xml".into(), book));
    files.push(("xl/_rels/workbook.xml.rels".into(), rels));
    files.push(("[Content_Types].xml".into(), types));
    files.push(("_rels/.rels".into(),"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>".into()));
    Ok(zip(files))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_headers_and_crc_are_standard() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let b = zip(vec![("a".into(), "hello".into())]);
        assert_eq!(&b[..4], b"PK\x03\x04");
        assert_eq!(&b[b.len() - 22..b.len() - 18], b"PK\x05\x06");
    }
    #[test]
    fn cells_cannot_inject_formulas_or_markup() {
        let s = sheet(&[vec!["=1+1 <script> & \"quote\"".into()]], &[]);
        assert!(!s.contains("<f>"));
        assert!(s.contains("&lt;script&gt;"));
        assert!(s.contains("inlineStr"));
    }
    #[test]
    fn excel_columns_work() {
        assert_eq!(col(0), "A");
        assert_eq!(col(26), "AA");
        assert_eq!(col(27), "AB");
    }
}
