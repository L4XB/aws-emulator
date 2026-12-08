// SPDX-License-Identifier: CC0-1.0

//! What a crate gets back from the model its build carried in COMPRESSED, and how much
//! read-only data that carry saves.
//!
//! RULE under test: **the DEFLATE stream a build writes for a model inflates to that model's
//! facts-only copy byte for byte, and the stream a binary carries is a fraction of the text
//! it stands for** — so a crate reading a fact off its model reads exactly what an expanded
//! include would have handed it, while the binary it is linked into carries the compressed
//! form. Nothing about an answer may depend on how the model was carried into the build,
//! which is why the round trip is asserted over the real corpus rather than on one document.
//!
//! The rows differ along what the rule generalises over: the document itself — every model a
//! service crate of this workspace ships, from a few kilobytes to several megabytes, every
//! protocol — and, for the handle a crate declares, documents whose bytes compress by very
//! different amounts: an empty one, a short one, one longer than a compression window, and
//! one whose bytes do not repeat.

use std::path::{Path, PathBuf};

use smithy_model_embed::{deflate, inflate, CompressedModel};

/// `services/`, where every service crate of this workspace sits.
fn services() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("this crate sits under services/")
        .to_path_buf()
}

/// The overlay a crate ships beside its model, which is not a model a crate answers from.
const OVERLAY: &str = "local-additions.json";

/// Every Smithy model a service crate of this workspace ships and is generated from.
fn shipped_models() -> Vec<PathBuf> {
    let mut held = Vec::new();
    let entries = std::fs::read_dir(services()).expect("services/ is readable");
    for entry in entries {
        let crate_dir = entry.expect("an entry of services/").path();
        let Ok(models) = std::fs::read_dir(crate_dir.join("smithy-model")) else {
            continue;
        };
        for model in models {
            let path = model.expect("an entry of a smithy-model/").path();
            if path.extension().is_some_and(|kind| kind == "json")
                && path.file_name().is_some_and(|name| name != OVERLAY)
            {
                held.push(path);
            }
        }
    }
    held.sort();
    assert!(
        held.len() > 100,
        "expected the shipped models, got {} files",
        held.len()
    );
    held
}

#[test]
fn every_shipped_models_compressed_carry_inflates_to_the_copy_it_was_written_from() {
    let keys = smithy_model_embed::dropped_for_wire_facts();
    let mut smaller = 0usize;
    for model in shipped_models() {
        let case = model.display().to_string();
        let text = std::fs::read_to_string(&model).expect("a shipped model is readable");
        let facts = smithy_model_embed::without(&text, &keys)
            .unwrap_or_else(|error| panic!("case {case:?}: the model must be read: {error}"));
        let stream = deflate(facts.as_bytes());
        let read = inflate(&stream);
        assert!(
            read == facts,
            "case {case:?}: expected the facts-only copy of {} byte(s) back, got {} byte(s) \
             that differ",
            facts.len(),
            read.len()
        );
        if stream.len() < facts.len() {
            smaller += 1;
        }
        assert!(
            stream.len() <= facts.len(),
            "case {case:?}: expected the stream a binary carries to be no larger than the {} \
             byte(s) it stands for, got {}",
            facts.len(),
            stream.len()
        );
    }
    assert!(
        smaller > 100,
        "expected a model's compressed carry to be smaller than its text, got {smaller} that \
         are"
    );
}

#[test]
fn a_handle_hands_back_the_document_its_stream_was_written_from() {
    let repetitive = "{\"shapes\":{}}".repeat(8_000);
    let varied: String = (0..40_000u32).map(|at| format!("{at:x}")).collect();
    let cases: [(&str, String); 4] = [
        ("an empty document", String::new()),
        ("a short document", "{}".to_string()),
        ("a document longer than one compression window", repetitive),
        ("a document whose bytes do not repeat", varied),
    ];
    for (case, document) in cases {
        // The handle a crate declares is a `static` over a stream its build wrote; here the
        // stream is written by the same function that build calls, and leaked so the handle
        // holds it for the whole process as an embedded one does.
        let stream: &'static [u8] = Box::leak(deflate(document.as_bytes()).into_boxed_slice());
        let model: &'static CompressedModel = Box::leak(Box::new(CompressedModel::new(stream)));
        let first = model.as_str();
        assert_eq!(
            first, document,
            "case {case:?}: expected the document the stream was written from, got {} byte(s)",
            first.len()
        );
        let second = model.as_str();
        assert_eq!(
            second, document,
            "case {case:?}: expected every read to hand back the same document, got {} byte(s)",
            second.len()
        );
        assert!(
            std::ptr::eq(first.as_ptr(), second.as_ptr()),
            "case {case:?}: expected the document to be inflated once and kept"
        );
    }
}
