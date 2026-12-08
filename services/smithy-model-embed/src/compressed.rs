// SPDX-License-Identifier: CC0-1.0

//! The model a crate reads at run time, carried into the build COMPRESSED.
//!
//! A facts-only copy is still JSON text, and a crate that includes it as text pays every one
//! of its bytes in the READ-ONLY DATA of every binary it is linked into — its own, the
//! assembled emulator's, and the one integration-test target that links every service crate of
//! this workspace at once. Nothing reads that text until a request is refused or an endpoint
//! resolved, and most binaries never read it at all.
//!
//! So the build writes the facts-only copy as one DEFLATE stream beside it
//! ([`embed_wire_facts_compressed`]) and the crate includes THAT, through
//! [`CompressedModel`]: the stream is inflated at most once per process, on the first read, and
//! kept for every later one. What a reader gets back is the facts-only document itself, byte
//! for byte — the same text an included copy would have handed it — so nothing read out of a
//! model depends on how it was carried into the build.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::{dropped_for_wire_facts, dropped_keeping_documentation, embed};

/// What the build adds to a model's file name for the compressed copy it writes beside the
/// facts-only one: `<model>.json` is carried as `<model>.json.deflate`.
pub const COMPRESSED_SUFFIX: &str = ".deflate";

/// One embedded model, held as the DEFLATE stream the build wrote until something reads it.
///
/// Declared by the crate that reads the model, as a `static` over the stream its own build
/// wrote:
///
/// ```ignore
/// static MODEL_JSON: smithy_model_embed::CompressedModel =
///     smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
///         env!("OUT_DIR"),
///         "/com-amazonaws-example-example.json.deflate"
///     )));
/// ```
#[derive(Debug)]
pub struct CompressedModel {
    /// The facts-only document as one DEFLATE stream.
    deflated: &'static [u8],
    /// Where the inflated document is kept, for every read after the first.
    text: OnceLock<String>,
}

impl CompressedModel {
    /// The handle onto `deflated`, which is a stream [`deflate`] wrote.
    #[must_use]
    pub const fn new(deflated: &'static [u8]) -> Self {
        Self {
            deflated,
            text: OnceLock::new(),
        }
    }

    /// The document, inflated on the first read and kept for every later one.
    ///
    /// # Panics
    ///
    /// When the stream is not one [`deflate`] wrote, which a build cannot leave behind: the
    /// alternative would be a crate answering from half a model.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.text.get_or_init(|| inflate(self.deflated)).as_str()
    }
}

/// `bytes` as one DEFLATE stream, compressed as small as the implementation goes: this runs
/// once per build of a crate, and what it saves is paid back on every link of it.
#[must_use]
pub fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder
        .write_all(bytes)
        .expect("the compressor takes the whole document");
    encoder
        .finish()
        .expect("the compressed stream completes in memory")
}

/// The document `deflated` carries, which is the text [`deflate`] was handed.
///
/// # Panics
///
/// When `deflated` is not a DEFLATE stream of UTF-8 text.
#[must_use]
pub fn inflate(deflated: &[u8]) -> String {
    let mut inflated = String::new();
    flate2::read::DeflateDecoder::new(deflated)
        .read_to_string(&mut inflated)
        .expect("a document inflates from the stream a build wrote");
    inflated
}

/// Write `model`'s facts-only copy into `OUT_DIR` AND, beside it, that copy as one DEFLATE
/// stream under the same name plus [`COMPRESSED_SUFFIX`]; answer where the stream was written.
///
/// Both are written because they are read by different things: the stream is what the crate
/// includes and serves from, while the copy beside it is what a build-time reader (a test
/// holding the copy against the shipped file) opens.
///
/// # Panics
///
/// As [`embed`] does, and when the compressed copy cannot be written.
#[must_use]
pub fn embed_compressed(model: &Path, keys: &[&str]) -> PathBuf {
    let written = embed(model, keys);
    let mut name = written.clone().into_os_string();
    name.push(COMPRESSED_SUFFIX);
    let compressed = PathBuf::from(name);
    let facts = std::fs::read(&written).unwrap_or_else(|error| {
        panic!(
            "the facts-only copy of {} must be readable at {}: {error}",
            model.display(),
            written.display()
        )
    });
    std::fs::write(&compressed, deflate(&facts)).unwrap_or_else(|error| {
        panic!(
            "the compressed copy of {} must be written to {}: {error}",
            model.display(),
            compressed.display()
        )
    });
    compressed
}

/// [`embed_wire_facts`](crate::embed_wire_facts), carried into the build compressed: the whole
/// build-script side of the rule for a crate that reads a wire trait off its own model.
///
/// # Panics
///
/// As [`embed_compressed`] does.
pub fn embed_wire_facts_compressed(model: &Path) {
    let _written = embed_compressed(model, &dropped_for_wire_facts());
}

/// [`embed_wire_facts_compressed`] for a crate that reads a documented sentence off its own
/// model, so [`DOCUMENTATION`](crate::DOCUMENTATION) has a reader there and is kept.
///
/// # Panics
///
/// As [`embed_compressed`] does.
pub fn embed_wire_facts_and_documentation_compressed(model: &Path) {
    let _written = embed_compressed(model, &dropped_keeping_documentation());
}
