//! CSC / HUHC card number check-digit: a mod-10 checksum, valid iff the number has **≥16 digits** and
//! the checksum is 0. Empty is treated as valid.
//!
//! ⚠️ This implements the standard Luhn weighting (alternating ×2). Confirm against official card
//! specifications before production use if card validation is enforced.

/// Validate a CSC/HUHC card number. Non-digit characters are ignored for the digit count and the
/// checksum. Empty (no digits) → valid.
pub fn valid_card_check_digit(card_no: &str) -> bool {
    let digits: Vec<u32> = card_no.chars().filter_map(|c| c.to_digit(10)).collect();
    if digits.is_empty() {
        return true;
    }
    if digits.len() < 16 {
        return false;
    }
    // Luhn: double every second digit from the right.
    let mut sum = 0u32;
    for (i, d) in digits.iter().rev().enumerate() {
        let mut v = *d;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_valid() {
        assert!(valid_card_check_digit(""));
        assert!(valid_card_check_digit("---"));
    }

    #[test]
    fn too_short_is_invalid() {
        assert!(!valid_card_check_digit("12345678"));
    }

    #[test]
    fn valid_16_digit_luhn() {
        // A known Luhn-valid 16-digit sequence.
        assert!(valid_card_check_digit("4539 1488 0343 6467"));
    }

    #[test]
    fn invalid_16_digit_luhn() {
        assert!(!valid_card_check_digit("4539 1488 0343 6468"));
    }
}
