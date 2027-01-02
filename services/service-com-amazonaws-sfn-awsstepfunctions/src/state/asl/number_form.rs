// SPDX-License-Identifier: CC0-1.0

//! The FORM this service writes a JSON NUMBER in.
//!
//! One concern, held in one file: a document this service REPORTS is written by the walk
//! that produced it ([`super::echo`]), and the figures in it are written the way the
//! service writes a number rather than the way this process's JSON writer happens to
//! spell a double. A double is therefore written through this workspace's ONE statement
//! of that form ([`::service_common::validation_message::float_value_text`], which a
//! service also quotes a floating-point value back with): the plain decimal form carrying
//! at least one fractional digit while the magnitude stays inside the plain band — at
//! least a thousandth, below ten million — and scientific notation outside it, with one
//! digit in front of the point, at least one behind it and an upper-case exponent mark
//! (`1.0E-6`), where this process's JSON writer spells the same double `1e-6`. The digits
//! are the shortest that read back as exactly that double either way, so a figure needing
//! all seventeen significant digits keeps all seventeen.
//!
//! What is this service's own is the reading of a whole number: it is not touched at all
//! — a value the reader kept as an integer is written with the digits it holds, however
//! wide, and the figures a walk computes are whole numbers wherever the arithmetic came
//! out whole ([`super::json_number`]).
//!
//! A NEGATIVE ZERO is a double like any other, so its SIGN is written: negative zero is a
//! number of its own, and a document of the state's data carries it through every stage of
//! the data flow rather than being rewritten into the zero it is not. A figure written
//! `-0`, with no point and no exponent, is a WHOLE number and is reported as the zero it
//! denotes — the reading [`super::echo`] gives a `-0` it remembers the digits of — which
//! is a rule about the digits the figure was written with rather than about the double the
//! reader made of it, and so is not this writer's to apply: this process's reader tells
//! `-0` and `-0.0` apart in neither direction (both read as that one double).

use serde_json::Number;

/// `number` as this service writes it.
pub(super) fn number_text(number: &Number) -> String {
    match number.as_f64() {
        Some(figure) if number.is_f64() => double_text(figure),
        // A whole number the reader kept as an integer is written as the integer it is.
        _ => number.to_string(),
    }
}

/// `figure` as this service writes a double: the workspace's own form, a negative zero's
/// sign included (the module header's rule).
pub(super) fn double_text(figure: f64) -> String {
    ::service_common::validation_message::float_value_text(figure)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a double is written in the form this workspace states
    /// ([`::service_common::validation_message::float_value_text`]) — a plain decimal
    /// carrying at least one fractional digit inside the plain band, scientific notation
    /// with one digit in front of the point, at least one behind it and an upper-case
    /// exponent mark outside it, the digits being the shortest that read back as that
    /// double — the sign of a negative zero included, since that is a number of its own.
    ///
    /// The rows differ along what the rule generalises over: the magnitude (inside the
    /// band, at each of its two edges, past each of them, far outside), the sign, how
    /// many significant digits the double needs (one, several, all seventeen), and
    /// whether the figure is a whole number.
    #[test]
    fn a_double_is_written_in_the_form_the_service_writes_one_in() {
        // (case, the double, the text it is written as)
        let rows: [(&str, f64, &str); 20] = [
            ("a whole figure inside the band", 100.0, "100.0"),
            ("a fraction inside the band", 1.5, "1.5"),
            ("a negative fraction", -1.5, "-1.5"),
            ("the smallest plain magnitude", 0.001, "0.001"),
            ("just below it", 0.000_999, "9.99E-4"),
            ("the largest plain magnitude", 9_999_999.0, "9999999.0"),
            ("the first magnitude past it", 10_000_000.0, "1.0E7"),
            ("a negative figure past it", -10_000_000.0, "-1.0E7"),
            ("a millionth", 0.000_001, "1.0E-6"),
            ("a negative millionth", -0.000_001, "-1.0E-6"),
            ("a zero", 0.0, "0.0"),
            ("a negative zero", -0.0, "-0.0"),
            ("a figure needing every significant digit", 0.1 + 0.2, "0.30000000000000004"),
            ("a root inside the band", ::std::f64::consts::SQRT_2, "1.4142135623730951"),
            ("a tenth", 0.1, "0.1"),
            ("a hundredth", 0.01, "0.01"),
            ("far above the band", 1.0e300, "1.0E300"),
            ("far below it", 1.0e-300, "1.0E-300"),
            ("several digits past the band", 1.234_5e30, "1.2345E30"),
            ("a whole figure a double still holds exactly", 9_007_199_254_740_992.0, "9.007199254740992E15"),
        ];

        for (case, figure, expected) in rows {
            let actual = double_text(figure);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {figure:?} to be written {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a number the reader kept as an INTEGER is written with the digits it holds,
    /// and only a double is written in the form above.
    ///
    /// A figure written `-0` is one this process's reader does NOT keep as an integer, so
    /// it is written as the double it was read as; the whole-number reading of those digits
    /// is [`super::echo`]'s, which remembers the digits a document's figures were written
    /// with.
    #[test]
    fn a_whole_number_is_written_with_the_digits_it_holds() {
        // (case, the JSON the number was read from, the text it is written as)
        let rows: [(&str, &str, &str); 6] = [
            ("a small whole number", "7", "7"),
            ("a negative whole number", "-7", "-7"),
            ("a zero", "0", "0"),
            ("a whole number past a double's 53 bits", "9007199254740993", "9007199254740993"),
            ("the same written with a point", "9007199254740993.0", "9.007199254740992E15"),
            ("a signed zero, which this reader keeps as a double", "-0", "-0.0"),
        ];

        for (case, written, expected) in rows {
            let number: Number = serde_json::from_str(written).expect("the row is a JSON number");
            let actual = number_text(&number);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {written} to be written {expected:?}, got {actual:?}"
            );
        }
    }
}
