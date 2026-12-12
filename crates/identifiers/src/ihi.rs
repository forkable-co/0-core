//! Australian IHI syntax, not HI Service verification or evidence of entitlement.
//! Source: HL7 AU Base, StructureDefinition/au-ihi invariants
//! inv-ihi-value-0/1/2 (16 ASCII digits, 800360 prefix, Luhn).
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ihi(String);

impl Ihi {
    pub fn parse(value: &str) -> Result<Self, String> {
        if value.len() != 16 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err("IHI must contain exactly 16 ASCII digits, without spaces".into());
        }
        if !value.starts_with("800360") {
            return Err("IHI must start with 800360".into());
        }
        let sum: u32 = value
            .bytes()
            .enumerate()
            .map(|(index, byte)| {
                let digit = u32::from(byte - b'0');
                let weighted = if index % 2 == 0 { digit * 2 } else { digit };
                if weighted > 9 { weighted - 9 } else { weighted }
            })
            .sum();
        if sum % 10 != 0 {
            return Err("IHI checksum is invalid".into());
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Ihi {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Ihi> for String {
    fn from(value: Ihi) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_published_example_and_generated_synthetic_value() {
        assert!(Ihi::parse("8003608833357361").is_ok());
        assert!(Ihi::parse("8003600000000007").is_ok());
    }

    #[test]
    fn rejects_bad_length_prefix_characters_and_checksum() {
        for value in [
            "8003600000000000",
            "800360000000000",
            "80036000000000070",
            "9003600000000007",
            "80036000000000a7",
            " 8003600000000007",
            "８００３６００００００００００７",
        ] {
            assert!(Ihi::parse(value).is_err(), "{value}");
        }
    }

    #[test]
    fn single_digit_mutations_are_rejected() {
        let valid = "8003600000000007";
        for index in 0..16 {
            for replacement in b'0'..=b'9' {
                let mut candidate = valid.as_bytes().to_vec();
                if candidate[index] == replacement {
                    continue;
                }
                candidate[index] = replacement;
                let text = String::from_utf8(candidate).expect("ASCII");
                assert!(Ihi::parse(&text).is_err(), "{text}");
            }
        }
    }
}
