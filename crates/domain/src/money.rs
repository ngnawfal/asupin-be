//! Money helpers. All money in the system is integer Rupiah (`i64`); never floats.

/// Formats an amount as Indonesian Rupiah with dot thousand separators, e.g. `Rp16.000`.
pub fn format_idr(amount: i64) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    if amount < 0 {
        format!("-Rp{out}")
    } else {
        format!("Rp{out}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_thousands() {
        assert_eq!(format_idr(0), "Rp0");
        assert_eq!(format_idr(950), "Rp950");
        assert_eq!(format_idr(4_000), "Rp4.000");
        assert_eq!(format_idr(1_250_000), "Rp1.250.000");
        assert_eq!(format_idr(-16_000), "-Rp16.000");
    }
}
