//! Tiny text parsing helpers shared by canonical snapshot formats.

/// Parse a lowercase or uppercase hex `u64`.
pub(crate) fn parse_u64_hex(text: &str) -> Option<u64> {
    let mut value = 0u64;
    if text.is_empty() {
        return None;
    }
    for byte in text.bytes() {
        let digit = match byte {
            b'0'..=b'9' => u64::from(byte - b'0'),
            b'a'..=b'f' => u64::from(byte - b'a') + 10,
            b'A'..=b'F' => u64::from(byte - b'A') + 10,
            _ => return None,
        };
        value = value.checked_mul(16)?.checked_add(digit)?;
    }
    Some(value)
}

/// Parse a decimal `u8`.
pub(crate) fn parse_u8_dec(text: &str) -> Option<u8> {
    let mut value = 0u16;
    if text.is_empty() {
        return None;
    }
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u16::from(byte - b'0'))?;
        if value > u16::from(u8::MAX) {
            return None;
        }
    }
    Some(value as u8)
}

/// `yes`/`no`, for views.
pub(crate) const fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses_both_cases() {
        assert_eq!(parse_u64_hex("0"), Some(0));
        assert_eq!(parse_u64_hex("ff"), Some(255));
        assert_eq!(parse_u64_hex("FF"), Some(255));
        assert_eq!(
            parse_u64_hex("a8ec5f7fa4396751"),
            Some(0xa8ec_5f7f_a439_6751)
        );
        assert_eq!(parse_u64_hex(""), None);
        assert_eq!(parse_u64_hex("0x1"), None);
        assert_eq!(parse_u64_hex("10000000000000000"), None);
    }

    #[test]
    fn decimal_u8_is_bounded() {
        assert_eq!(parse_u8_dec("0"), Some(0));
        assert_eq!(parse_u8_dec("255"), Some(255));
        assert_eq!(parse_u8_dec("256"), None);
        assert_eq!(parse_u8_dec(""), None);
        assert_eq!(parse_u8_dec("1a"), None);
    }
}
