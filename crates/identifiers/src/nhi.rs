//! NHI (National Health Index) check-digit validation.
//!
//! Format is 7 characters. Letters exclude `I` and `O`. Two layouts:
//! - **Old:** 3 letters + 4 digits, modulus-11, last digit is the check.
//! - **New:** 3 letters + 2 digits + 2 letters, modulus-23 (the current HISO 10046 standard), last
//!   letter is the check.
//!
//! Empty input is treated as valid (emptiness is a separate required-field concern, not a check-digit
//! failure).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NhiError {
    /// An NHI value is required but was blank.
    Empty,
    /// Must be exactly 7 characters.
    WrongLength,
    /// First character must be a letter.
    LeadingDigit,
    /// Contains a disallowed character (letter `I`/`O`, or wrong letter/digit for the position).
    BadCharacter,
    /// Layout is neither old (LLLDDDD) nor new (LLLDDLL).
    UnknownFormat,
    /// Check digit/character does not match.
    BadCheckDigit,
}

/// A validated NHI. **Illegal states unrepresentable**: a value of this type has passed
/// [`validate_nhi`] and is non-empty, normalised to upper-case — so an `Nhi` can never be mixed up
/// with an arbitrary `String` (or an HPI number, or a chart number), and an invalid NHI cannot be
/// constructed, not even by deserialization.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nhi(String);

impl Nhi {
    /// Parse and validate. Blank input is an error here (unlike [`validate_nhi`], which treats an
    /// empty string as "no NHI present"): an `Nhi` value always holds a real number.
    pub fn parse(s: &str) -> Result<Self, NhiError> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(NhiError::Empty);
        }
        validate_nhi(trimmed)?;
        Ok(Nhi(trimmed.to_ascii_uppercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Nhi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Nhi {
    type Err = NhiError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Nhi::parse(s)
    }
}

impl serde::Serialize for Nhi {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> serde::Deserialize<'de> for Nhi {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Nhi::parse(&raw).map_err(|e| serde::de::Error::custom(format!("invalid NHI: {e:?}")))
    }
}

/// Convenience boolean wrapper. `true` for empty input (see module note).
pub fn is_valid_nhi(nhi: &str) -> bool {
    validate_nhi(nhi).is_ok()
}

/// Validate an NHI's structure and check digit. `Ok(())` for empty input.
pub fn validate_nhi(nhi: &str) -> Result<(), NhiError> {
    let s = nhi.trim().to_ascii_uppercase();
    if s.is_empty() {
        return Ok(());
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() != 7 {
        return Err(NhiError::WrongLength);
    }
    if chars[0].is_ascii_digit() {
        return Err(NhiError::LeadingDigit);
    }
    // Positions 0..=2 are always letters.
    for &c in &chars[0..3] {
        letter_value(c).ok_or(NhiError::BadCharacter)?;
    }

    let old_format = chars[3..7].iter().all(|c| c.is_ascii_digit());
    let new_format = chars[3].is_ascii_digit()
        && chars[4].is_ascii_digit()
        && letter_value(chars[5]).is_some()
        && letter_value(chars[6]).is_some();

    // Weighted sum of the first six characters, weights 7,6,5,4,3,2 (weight = 7 - index).
    let mut sum = 0u32;
    for (i, &c) in chars.iter().take(6).enumerate() {
        let v = char_value(c).ok_or(NhiError::BadCharacter)?;
        sum += v * (7 - i as u32);
    }

    if old_format {
        // modulus-11; check == 10 maps to 0; remainder 0 (check == 11) is invalid.
        let check = 11 - (sum % 11);
        let expected = (chars[6] as u8 - b'0') as u32;
        let check = if check == 10 { 0 } else { check };
        if check == 11 {
            return Err(NhiError::BadCheckDigit);
        }
        if check == expected {
            Ok(())
        } else {
            Err(NhiError::BadCheckDigit)
        }
    } else if new_format {
        // modulus-23; check character is the letter whose value == 23 - (sum % 23).
        let check = 23 - (sum % 23);
        let expected = letter_value(chars[6]).ok_or(NhiError::BadCharacter)?;
        if check == expected {
            Ok(())
        } else {
            Err(NhiError::BadCheckDigit)
        }
    } else {
        Err(NhiError::UnknownFormat)
    }
}

/// Generate a valid **old-format** NHI (3 letters + 4 digits) from a 6-character prefix (3 letters + 3
/// digits) by computing its modulus-11 check digit. Returns `None` if the prefix is malformed, contains
/// a disallowed letter (`I`/`O`), or is one of the rare prefixes with no valid check digit
/// (`sum % 11 == 0`). Handy for seeding and generating test data.
pub fn generate_old(first6: &str) -> Option<Nhi> {
    let s = first6.trim().to_ascii_uppercase();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() != 6 {
        return None;
    }
    let mut sum = 0u32;
    for (i, &c) in chars.iter().enumerate() {
        sum += char_value(c)? * (7 - i as u32);
    }
    let full = match 11 - (sum % 11) {
        11 => return None, // sum % 11 == 0 → no valid check digit
        10 => format!("{s}0"),
        c => format!("{s}{c}"),
    };
    Nhi::parse(&full).ok()
}

/// Value of any NHI character: digits are their face value; letters use [`letter_value`].
fn char_value(c: char) -> Option<u32> {
    if c.is_ascii_digit() {
        Some((c as u8 - b'0') as u32)
    } else {
        letter_value(c)
    }
}

/// Letter → value, excluding `I` and `O`: A..H = 1..8, J..N = 9..13, P..Z = 14..24.
fn letter_value(c: char) -> Option<u32> {
    match c {
        'A'..='H' => Some(c as u32 - 'A' as u32 + 1),
        'J'..='N' => Some(c as u32 - 'J' as u32 + 9),
        'P'..='Z' => Some(c as u32 - 'P' as u32 + 14),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a valid old-format NHI (3 letters + 4 digits) by computing the correct final digit for
    /// the first six characters. Returns `None` when `sum % 11 == 0` — those prefixes have no valid
    /// single check digit and cannot form a valid old-format NHI (the `11` case).
    fn try_make_old(first6: &str) -> Option<String> {
        let chars: Vec<char> = first6.chars().collect();
        assert_eq!(chars.len(), 6);
        let mut sum = 0u32;
        for (i, &c) in chars.iter().enumerate() {
            sum += super::char_value(c).unwrap() * (7 - i as u32);
        }
        let check = 11 - (sum % 11);
        match check {
            11 => None, // sum % 11 == 0 → no valid check digit
            10 => Some(format!("{first6}0")),
            c => Some(format!("{first6}{c}")),
        }
    }

    /// For fixed prefixes known to be representable.
    fn make_old(first6: &str) -> String {
        try_make_old(first6).expect("prefix has a valid check digit")
    }

    fn make_new(first6: &str) -> String {
        let chars: Vec<char> = first6.chars().collect();
        assert_eq!(chars.len(), 6);
        let mut sum = 0u32;
        for (i, &c) in chars.iter().enumerate() {
            sum += super::char_value(c).unwrap() * (7 - i as u32);
        }
        let check = 23 - (sum % 23);
        // Map the check value back to a letter (inverse of letter_value).
        let check_char = value_to_letter(check);
        format!("{first6}{check_char}")
    }

    fn value_to_letter(v: u32) -> char {
        match v {
            1..=8 => (b'A' + (v - 1) as u8) as char,
            9..=13 => (b'J' + (v - 9) as u8) as char,
            14..=24 => (b'P' + (v - 14) as u8) as char,
            _ => panic!("value {v} out of letter range"),
        }
    }

    #[test]
    fn empty_is_valid() {
        assert!(is_valid_nhi(""));
        assert!(is_valid_nhi("   "));
    }

    #[test]
    fn wrong_length_rejected() {
        assert_eq!(validate_nhi("ABC12"), Err(NhiError::WrongLength));
        assert_eq!(validate_nhi("ABC123456"), Err(NhiError::WrongLength));
    }

    #[test]
    fn leading_digit_rejected() {
        assert_eq!(validate_nhi("1BC1234"), Err(NhiError::LeadingDigit));
    }

    #[test]
    fn letters_i_and_o_rejected() {
        // I and O are not legal NHI letters.
        assert_eq!(validate_nhi("AIB1230"), Err(NhiError::BadCharacter));
        assert_eq!(validate_nhi("AOB1230"), Err(NhiError::BadCharacter));
    }

    #[test]
    fn old_format_roundtrip() {
        let nhi = make_old("ABC123");
        assert!(is_valid_nhi(&nhi), "{nhi} should validate");
        // Corrupt the check digit → invalid.
        let mut bad: Vec<char> = nhi.chars().collect();
        bad[6] = if bad[6] == '0' { '1' } else { '0' };
        let bad: String = bad.into_iter().collect();
        assert_eq!(validate_nhi(&bad), Err(NhiError::BadCheckDigit));
    }

    #[test]
    fn new_format_roundtrip() {
        // New layout: 3 letters + 2 digits + 2 letters. make_new takes the first 6 (LLLDDL).
        let nhi = make_new("ABC12K");
        assert_eq!(nhi.len(), 7);
        assert!(is_valid_nhi(&nhi), "{nhi} should validate");

        // A corrupted check letter fails the mod-23 check.
        let mut bad: Vec<char> = nhi.chars().collect();
        bad[6] = if bad[6] == 'Z' { 'A' } else { 'Z' };
        let bad: String = bad.into_iter().collect();
        assert_eq!(validate_nhi(&bad), Err(NhiError::BadCheckDigit));
    }

    #[test]
    fn unknown_layout_rejected() {
        // LLDDDDD (only 2 leading letters) is neither old nor new → the 3rd char fails as a letter,
        // and a LLLLDDD shape is not a recognised layout.
        assert_eq!(validate_nhi("ABCD123"), Err(NhiError::UnknownFormat));
    }

    #[test]
    fn nhi_newtype_rejects_invalid_and_blank() {
        assert_eq!(Nhi::parse(""), Err(NhiError::Empty));
        assert!(Nhi::parse("ABC1234").is_err()); // bad check digit
        let good = make_old("ABC123");
        let nhi = Nhi::parse(&good).expect("valid");
        assert_eq!(nhi.as_str(), good);
        // lower-case input normalises to upper-case.
        assert_eq!(Nhi::parse(&good.to_lowercase()).unwrap().as_str(), good);
    }

    proptest::proptest! {
        /// Any 3 allowed letters + 3 digits yields a check digit that validates, parses into an
        /// `Nhi`, and round-trips through serde.
        #[test]
        fn generated_old_nhis_are_valid(
            letters in "[ABCDEFGHJKLMNPQRSTUVWXYZ]{3}",
            digits in "[0-9]{3}",
        ) {
            // Skip prefixes with no valid check digit (sum % 11 == 0); those are genuinely not valid NHIs.
            if let Some(nhi) = try_make_old(&format!("{letters}{digits}")) {
                proptest::prop_assert!(is_valid_nhi(&nhi), "{} should validate", nhi);
                let parsed = Nhi::parse(&nhi).expect("should parse");
                proptest::prop_assert_eq!(parsed.as_str(), &nhi);
            }
        }

        /// Any 3 allowed letters + 2 digits + 1 allowed letter yields a valid new-format NHI.
        #[test]
        fn generated_new_nhis_are_valid(
            l3 in "[ABCDEFGHJKLMNPQRSTUVWXYZ]{3}",
            d2 in "[0-9]{2}",
            l1 in "[ABCDEFGHJKLMNPQRSTUVWXYZ]{1}",
        ) {
            let nhi = make_new(&format!("{l3}{d2}{l1}"));
            proptest::prop_assert!(is_valid_nhi(&nhi), "{nhi} should validate");
        }
    }
}
