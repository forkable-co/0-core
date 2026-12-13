//! The generic HL7v2 structure: encoding characters, segments, and field/component access.
//!
//! HL7v2 is positional and delimited. The first segment is always `MSH`; its first character after
//! the literal `MSH` is the **field separator** (`MSH-1`), and the field immediately after is the
//! **encoding characters** (`MSH-2`), normally `^~\&` — component, repeat, escape, subcomponent. A
//! segment is a line (terminated by `\r`); fields split on the field separator; a field splits into
//! components (`^`), a component carries repeats (`~`) and subcomponents (`&`).
//!
//! The one sharp edge is `MSH`: because `MSH-1` *is* the separator, a naïve split is off by one. We
//! normalise `MSH` at parse time (inserting the separator as field 1) so callers read `MSH-n`
//! uniformly with every other segment.

use crate::Hl7Error;

/// The five encoding characters, from `MSH-1`/`MSH-2` (with HL7 defaults when absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Separators {
    pub field: char,
    pub component: char,
    pub repeat: char,
    pub escape: char,
    pub subcomponent: char,
}

impl Default for Separators {
    fn default() -> Self {
        Separators {
            field: '|',
            component: '^',
            repeat: '~',
            escape: '\\',
            subcomponent: '&',
        }
    }
}

impl Separators {
    /// Read the encoding characters from the start of an `MSH` message. Any character not present
    /// falls back to its HL7 default, so a short or malformed `MSH-2` still yields a usable set.
    fn detect(raw: &str) -> Separators {
        let mut sep = Separators::default();
        // `MSH` then the field separator (e.g. the `|` in `MSH|`).
        let after_msh = raw.strip_prefix("MSH").unwrap_or(raw);
        let mut chars = after_msh.chars();
        if let Some(field) = chars.next() {
            sep.field = field;
        }
        // The encoding-characters field (`MSH-2`) runs up to the next field separator.
        let enc: String = chars.take_while(|&c| c != sep.field).collect();
        let mut e = enc.chars();
        if let Some(c) = e.next() {
            sep.component = c;
        }
        if let Some(c) = e.next() {
            sep.repeat = c;
        }
        if let Some(c) = e.next() {
            sep.escape = c;
        }
        if let Some(c) = e.next() {
            sep.subcomponent = c;
        }
        sep
    }
}

/// One segment: its three-letter name plus its fields, indexed so that `fields[n]` is HL7 field `n`
/// (`fields[0]` is the segment name). For `MSH`/`BHS`/`FHS` the field separator is inserted as field
/// 1, so `MSH-2` (encoding chars), `MSH-9` (type), etc. read at their HL7 positions.
#[derive(Clone, Debug)]
pub struct Segment {
    pub name: String,
    fields: Vec<String>,
}

impl Segment {
    fn parse(line: &str, sep: &Separators) -> Option<Segment> {
        if line.is_empty() {
            return None;
        }
        let mut fields: Vec<String> = line.split(sep.field).map(|s| s.to_string()).collect();
        let name = fields.first().cloned().unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        // MSH/BHS/FHS: the separator itself is field 1. Re-align so `field(n)` matches HL7 numbering.
        if matches!(name.as_str(), "MSH" | "BHS" | "FHS") {
            fields.insert(1, sep.field.to_string());
        }
        Some(Segment { name, fields })
    }

    /// The raw text of HL7 field `n` (1-based), if present and non-empty.
    pub fn field(&self, n: usize) -> Option<&str> {
        self.fields
            .get(n)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }
}

/// A parsed HL7 message: its encoding characters and its segments, in order.
#[derive(Clone, Debug)]
pub struct Message {
    pub separators: Separators,
    pub segments: Vec<Segment>,
}

impl Message {
    /// Tokenize a raw HL7v2 message. Segments are split on `\r`, `\n` or `\r\n` (real feeds vary);
    /// blank lines are ignored. Returns [`Hl7Error`] if there is no leading `MSH`.
    pub fn parse(raw: &str) -> Result<Message, Hl7Error> {
        let trimmed = raw.trim_start_matches(['\r', '\n', ' ', '\t', '\u{feff}']);
        if trimmed.is_empty() {
            return Err(Hl7Error::Empty);
        }
        if !trimmed.starts_with("MSH") {
            return Err(Hl7Error::MissingMsh);
        }
        let separators = Separators::detect(trimmed);
        let segments: Vec<Segment> = trimmed
            .split(['\r', '\n'])
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .filter_map(|l| Segment::parse(l, &separators))
            .collect();
        if segments.is_empty() {
            return Err(Hl7Error::Empty);
        }
        Ok(Message {
            separators,
            segments,
        })
    }

    /// The first segment with this name.
    pub fn segment(&self, name: &str) -> Option<&Segment> {
        self.segments.iter().find(|s| s.name == name)
    }

    /// A field's first component (`field^...`), unescaped. HL7 fields repeat on `~`; this reads the
    /// first repeat, which is what single-valued identifiers and codes use.
    pub fn component(&self, seg: &Segment, field: usize, component: usize) -> Option<String> {
        let raw = seg.field(field)?;
        let first_repeat = raw.split(self.separators.repeat).next().unwrap_or(raw);
        let part = nth_component(first_repeat, self.separators.component, component)?;
        Some(unescape(part, &self.separators))
    }

    /// A whole field (first repeat), unescaped — for free-text fields that carry no components.
    pub fn field_text(&self, seg: &Segment, field: usize) -> Option<String> {
        let raw = seg.field(field)?;
        let first_repeat = raw.split(self.separators.repeat).next().unwrap_or(raw);
        let text = unescape(first_repeat, &self.separators);
        if text.is_empty() { None } else { Some(text) }
    }
}

/// The `n`-th component (1-based) of an already-de-repeated field string.
fn nth_component(field: &str, component_sep: char, n: usize) -> Option<&str> {
    if n == 0 {
        return None;
    }
    field
        .split(component_sep)
        .nth(n - 1)
        .filter(|s| !s.is_empty())
}

/// Decode the standard HL7 escape sequences (`\F\`, `\S\`, `\T\`, `\R\`, `\E\`, and `\.br\` → newline)
/// back to their literal characters. Unknown escapes (e.g. `\Xnn\`) are left verbatim rather than
/// guessed at — losing a byte to a wrong guess is worse than showing the raw token.
fn unescape(s: &str, sep: &Separators) -> String {
    if !s.contains(sep.escape) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find(sep.escape) {
        out.push_str(&rest[..start]);
        let after = &rest[start + sep.escape.len_utf8()..];
        match after.find(sep.escape) {
            Some(end) => {
                let code = &after[..end];
                match code {
                    "F" => out.push(sep.field),
                    "S" => out.push(sep.component),
                    "T" => out.push(sep.subcomponent),
                    "R" => out.push(sep.repeat),
                    "E" => out.push(sep.escape),
                    ".br" => out.push('\n'),
                    other => {
                        // Unknown escape — keep it verbatim, delimiters included.
                        out.push(sep.escape);
                        out.push_str(other);
                        out.push(sep.escape);
                    }
                }
                rest = &after[end + sep.escape.len_utf8()..];
            }
            None => {
                // Dangling escape with no terminator — emit the remainder as-is and stop.
                out.push(sep.escape);
                out.push_str(after);
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MSH: &str =
        "MSH|^~\\&|LABLINK|MEDLAB^NZLMEDLAB^HPI|CARE0||20260115093000||ORU^R01|MSG0001|P|2.4";

    #[test]
    fn detects_default_separators() {
        let sep = Separators::detect(MSH);
        assert_eq!(sep.field, '|');
        assert_eq!(sep.component, '^');
        assert_eq!(sep.repeat, '~');
        assert_eq!(sep.escape, '\\');
        assert_eq!(sep.subcomponent, '&');
    }

    #[test]
    fn msh_fields_are_hl7_numbered() {
        let m = Message::parse(MSH).expect("parse");
        let msh = m.segment("MSH").expect("msh");
        assert_eq!(msh.field(1), Some("|")); // MSH-1 is the separator itself
        assert_eq!(msh.field(2), Some("^~\\&")); // MSH-2 encoding chars
        assert_eq!(m.component(msh, 9, 1).as_deref(), Some("ORU")); // MSH-9.1
        assert_eq!(m.component(msh, 9, 2).as_deref(), Some("R01"));
        assert_eq!(msh.field(10), Some("MSG0001")); // control id
        assert_eq!(m.component(msh, 4, 2).as_deref(), Some("NZLMEDLAB")); // sending facility component
    }

    #[test]
    fn missing_msh_is_an_error() {
        assert_eq!(
            Message::parse("PID|1||ABC1234").unwrap_err(),
            Hl7Error::MissingMsh
        );
        assert_eq!(Message::parse("   ").unwrap_err(), Hl7Error::Empty);
    }

    #[test]
    fn splits_on_any_line_ending_and_ignores_blanks() {
        let raw = format!("{MSH}\r\nPID|1||ABC1234\r\n\r\nOBR|1\n");
        let m = Message::parse(&raw).expect("parse");
        assert_eq!(m.segments.len(), 3);
        assert_eq!(m.segment("PID").and_then(|s| s.field(3)), Some("ABC1234"));
    }

    #[test]
    fn unescapes_known_sequences_only() {
        let sep = Separators::default();
        assert_eq!(unescape("A\\F\\B", &sep), "A|B");
        assert_eq!(unescape("line1\\.br\\line2", &sep), "line1\nline2");
        assert_eq!(unescape("keep\\X20\\raw", &sep), "keep\\X20\\raw");
        assert_eq!(unescape("no escapes", &sep), "no escapes");
    }
}
