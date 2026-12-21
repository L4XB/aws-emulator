// SPDX-License-Identifier: CC0-1.0

//! The ONE baseline-JPEG encode call of this workspace.
//!
//! Several emulated services answer with a photographic raster — a map image, a console
//! screen — which their models document as a JPEG. The maintained codec writes it, and the
//! call that drives it lives HERE rather than in each of those crates, because the codec
//! dispatches over every colour arrangement it supports: a crate that calls it compiles one
//! copy of the whole encoder PER arrangement, so a second calling crate is a second set of
//! those copies in every binary that links them both. Driven from one place, the set is
//! compiled once for the workspace.
//!
//! The bytes are the codec's own: this module chooses no sampling, no quantisation and no
//! framing of its own, so what a caller gets is what the encoder writes for the samples and
//! the quality it was handed.

/// Encode 8-bit RGB `samples` as a baseline JPEG at `quality`, or report why it could not
/// be encoded.
///
/// `samples` is three bytes per pixel in row-major order, `width * height * 3` bytes long,
/// and `quality` is the codec's own 1..=100 scale. The sink is a `Vec`, so the only failure
/// a caller can provoke is a sample buffer that does not match the dimensions it states —
/// which is reported rather than unwrapped, because a service answering an untrusted caller
/// has no business panicking for a condition it can report.
pub fn encode_rgb(
    samples: &[u8],
    width: u16,
    height: u16,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let mut encoded = Vec::new();
    let encoder = ::jpeg_encoder::Encoder::new(&mut encoded, quality);
    encoder
        .encode(samples, width, height, ::jpeg_encoder::ColorType::Rgb)
        .map_err(|error| error.to_string())?;
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The markers a JPEG file opens and closes with.
    const START_OF_IMAGE: [u8; 2] = [0xFF, 0xD8];
    const END_OF_IMAGE: [u8; 2] = [0xFF, 0xD9];

    /// RULE: the call writes a real JPEG for samples that match the size they state, the same
    /// bytes for the same samples, and reports the mismatch for samples that do not.
    ///
    /// Rows differ along the size of the raster — one pixel, a row, a block-aligned square and
    /// a size that is not a whole number of blocks — so the rule is read over sizes the codec
    /// pads differently rather than over one.
    #[test]
    fn a_photographic_raster_is_encoded_as_a_real_jpeg() {
        for (case, width, height) in [
            ("one pixel", 1_u16, 1_u16),
            ("one row", 7, 1),
            ("a block-aligned square", 16, 16),
            ("a part block", 9, 5),
        ] {
            let samples: Vec<u8> = (0..usize::from(width) * usize::from(height) * 3)
                .map(|index| u8::try_from(index % 251).unwrap_or(0))
                .collect();
            let encoded = encode_rgb(&samples, width, height, 85).unwrap_or_else(|error| {
                panic!("case {case:?}: expected {width}x{height} to encode, got {error}")
            });
            assert_eq!(
                encoded.get(..2),
                Some(&START_OF_IMAGE[..]),
                "case {case:?}: expected a JPEG start marker, got {:?}",
                encoded.get(..2)
            );
            assert_eq!(
                encoded.len().checked_sub(2).and_then(|at| encoded.get(at..)),
                Some(&END_OF_IMAGE[..]),
                "case {case:?}: expected a JPEG end marker, got {} bytes",
                encoded.len()
            );
            let again = encode_rgb(&samples, width, height, 85).unwrap_or_default();
            assert_eq!(
                encoded, again,
                "case {case:?}: the same samples must encode to the same bytes"
            );
            let short = &samples[..samples.len().saturating_sub(3)];
            assert!(
                encode_rgb(short, width, height, 85).is_err(),
                "case {case:?}: samples short of {width}x{height} must be reported"
            );
        }
    }
}
