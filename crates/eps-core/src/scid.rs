//! # SCID — Script/Prescription Identifier
//!
//! **Byte-exact port** of the legacy `HIE.Adapter.Utilities.SCIDManager` (decompiled source:
//! `src/HIE.Adapter.Utilities/.../SCIDManager.cs`, params in `HIE.Adapter.Utilities.Constants.resx`).
//! The pharmacy's Code128 scan resolves the e-script from the national broker by this token, so the
//! **checksum arithmetic must match the legacy exactly** — see [`checksum`]. The random body is, by
//! definition, random; only the structure and checksum are load-bearing.
//!
//! Format (18 chars in the legacy): `healthIdentityCode` (HPI facility id) + `entityId` +
//! [`SEQUENCE_LEN`] random chars from [`ALPHABET`] + 1 checksum char.

use uuid::Uuid;

/// The SCID character alphabet — vowels and visually ambiguous glyphs removed so a scanned/typed
/// token is unambiguous. From `UniqueNumber_CharacterList` in the legacy resx.
pub const ALPHABET: &str = "BCDFGHJKMNPQRTVWXY1234567890";

/// Length of the random sequence (`UniqueNumber_Size`).
pub const SEQUENCE_LEN: usize = 11;

/// Checksum modulus (`Checksum_PrimeNumber`).
const PRIME: i64 = 11;

/// The char emitted when the checksum residue exceeds 9 (`CheckSum_Value_10`).
const OVERFLOW_CHAR: char = 'A';

/// Compute the SCID checksum char over `body` (everything before the checksum: facility + entity +
/// sequence). **Exact port** of `SCIDManager.GetCheckSum`:
///
/// - a digit `0..=9` contributes its face value;
/// - any other char contributes its scalar code value (the C# original uses
///   `Convert.ToInt32(char)`, i.e. the UTF-16 code unit — identical to `c as u32` for the BMP chars
///   an SCID can contain);
/// - accumulate `value * (i + 1)` over 0-based index `i`, then take `% 11`;
/// - residue `> 9` → `'A'`, else the residue digit.
pub fn checksum(body: &str) -> char {
    let mut sum: i64 = 0;
    for (i, c) in body.chars().enumerate() {
        let value = match c.to_digit(10) {
            Some(d) => i64::from(d),
            None => i64::from(c as u32),
        };
        sum += value * (i as i64 + 1);
    }
    let residue = sum % PRIME;
    if residue > 9 {
        OVERFLOW_CHAR
    } else {
        // residue is 0..=9 here, so from_digit always succeeds; fall back defensively (no panic).
        char::from_digit(residue as u32, 10).unwrap_or(OVERFLOW_CHAR)
    }
}

/// Assemble a complete SCID from its parts (pure — the sequence is supplied, so this is
/// deterministic and testable). Mirrors `SCIDManager.GenerateSCID`: append the checksum of
/// `facility + entity + sequence` to that body.
pub fn assemble(facility: &str, entity: &str, sequence: &str) -> String {
    let body = format!("{facility}{entity}{sequence}");
    let check = checksum(&body);
    let mut scid = body;
    scid.push(check);
    scid
}

/// A fresh random sequence of [`SEQUENCE_LEN`] chars drawn from [`ALPHABET`] using the OS CSPRNG
/// (via UUID v4's random bytes — already a workspace dependency, so no extra crypto crate). The
/// legacy used `RNGCryptoServiceProvider` with the same `byte % len` reduction.
pub fn random_sequence() -> String {
    let alphabet: &[u8] = ALPHABET.as_bytes();
    let bytes = *Uuid::new_v4().as_bytes(); // 16 random bytes ≥ SEQUENCE_LEN
    let mut seq = String::with_capacity(SEQUENCE_LEN);
    for &b in bytes.iter().take(SEQUENCE_LEN) {
        let idx = (b as usize) % alphabet.len();
        seq.push(alphabet[idx] as char);
    }
    seq
}

/// Generate a new SCID for a facility + entity, with a fresh random sequence.
pub fn generate_scid(facility: &str, entity: &str) -> String {
    assemble(facility, entity, &random_sequence())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Worked checksum vectors, computed by hand from the exact legacy arithmetic so the test pins
    // the algorithm (we can't run the C# here; these ARE the golden values):
    //
    //   "B"    -> 'B'=66; 66*1 = 66; 66 % 11 = 0            -> '0'
    //   "11"   -> 1*1 + 1*2 = 3; 3 % 11 = 3                 -> '3'
    //   "AB12" -> 'A'=65*1 + 'B'=66*2 + 1*3 + 2*4
    //          =  65 + 132 + 3 + 8 = 208; 208 % 11 = 10 >9  -> 'A'
    #[test]
    fn checksum_golden_vectors() {
        assert_eq!(checksum("B"), '0');
        assert_eq!(checksum("11"), '3');
        assert_eq!(checksum("AB12"), 'A');
    }

    #[test]
    fn assemble_appends_checksum_to_the_body() {
        // body "AB12" has checksum 'A' (above), so the SCID is the body + 'A'.
        assert_eq!(assemble("AB", "12", ""), "AB12A");
        // facility + entity + sequence concatenate in order before the checksum.
        let scid = assemble("F1A", "99", "BCDFGHJKMNP");
        assert!(scid.starts_with("F1A99BCDFGHJKMNP"));
        assert_eq!(scid.len(), "F1A99BCDFGHJKMNP".len() + 1);
    }

    #[test]
    fn assemble_checksum_is_self_consistent() {
        let body = "F39023GABC123";
        let scid = assemble("F39023G", "", "ABC123");
        // The last char must be the checksum of everything before it.
        let (head, tail) = scid.split_at(scid.len() - 1);
        assert_eq!(head, body);
        assert_eq!(tail.chars().next(), Some(checksum(head)));
    }

    #[test]
    fn random_sequence_is_right_length_and_in_alphabet() {
        for _ in 0..200 {
            let seq = random_sequence();
            assert_eq!(seq.chars().count(), SEQUENCE_LEN);
            assert!(seq.chars().all(|c| ALPHABET.contains(c)));
        }
    }

    #[test]
    fn generated_scid_has_valid_structure_and_checksum() {
        let facility = "F39023G";
        let entity = "1001";
        let scid = generate_scid(facility, entity);
        assert!(scid.starts_with(&format!("{facility}{entity}")));
        assert_eq!(scid.len(), facility.len() + entity.len() + SEQUENCE_LEN + 1);
        let (head, tail) = scid.split_at(scid.len() - 1);
        assert_eq!(tail.chars().next(), Some(checksum(head)));
    }
}
