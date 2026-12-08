Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: a5c033dec3b7e657018e3d31e708d6e8b80b96a3

# The AWS_KINESISVIDEO Tags framing shape is written twice in get_media.rs (raw-EBML bytes and MatroskaSpec tree), so the two copies can drift

_Filed: 2026-12-08T03:53:45Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a5c033dec3b7e657018e3d31e708d6e8b80b96a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`get_media.rs` states the SHAPE of the `Tags` element this operation frames every chunk with twice, in two representations, in the same file:

* `tags_element` (get_media.rs:806-822) builds it as raw EBML bytes through the file's own hand-rolled element writer (`push_ebml_element` / `push_ebml_size`, get_media.rs:720-752), for the element written outside any document.
* `tags_tree` (get_media.rs:828-844) builds the same element as a `Vec<MatroskaSpec>` for `WebmWriter` to carry into a chunk's Segment.

Both functions' own doc comments say they are the same element, so the duplication is acknowledged rather than incidental: the ordering of the `SimpleTag` pairs, the single `Tag` wrapper and the empty `Targets` child are each encoded twice. A change to the framing (another `AWS_KINESISVIDEO_*` pair, a different `Targets` placement, a second `Tag`) has to be made in both places, and a change made in one place leaves the chunks served through `carried_into_segment` framed differently from the chunks served through the verbatim fallback and from the error element that ends a stopped session — two shapes for what the docs call one shape.

The shape can be stated once without touching any response byte or any test: derive the `MatroskaSpec` tree from the bytes `tags_element` already produces (the file already reads a Matroska byte run into `Vec<MatroskaSpec>` with `WebmIterator` in `chunk_elements`, get_media.rs:919-937), so `tags_element` stays the single statement of the framing and `tags_tree` stops repeating it. Nothing about the emitted bytes changes, and `push_ebml_element`, which `tests/all/get_media.rs` calls directly, stays exactly as it is.

## Evidence

The two copies, each documented as the same element.

services/.../src/ops/get_media.rs:799-822:
  "/// One Matroska `Tags` element over `pairs`, written as bytes of its own: a single `Tag`
   /// holding one `SimpleTag` per name/value pair, in the order given.
   /// …
   /// The same element [`tags_tree`] carries into a chunk's Segment, so this service
   /// states its framing one shape wherever it is written.
   fn tags_element(pairs: &[(&str, String)]) -> Vec<u8> {
       let mut tag_body = Vec::new();
       push_ebml_element(&mut tag_body, ID_TARGETS, &[]);
       for (name, value) in pairs {
           let mut simple_tag = Vec::new();
           push_ebml_element(&mut simple_tag, ID_TAG_NAME, name.as_bytes());
           push_ebml_element(&mut simple_tag, ID_TAG_STRING, value.as_bytes());
           push_ebml_element(&mut tag_body, ID_SIMPLE_TAG, &simple_tag);
       } …"

services/.../src/ops/get_media.rs:824-844:
  "/// The same framing as the element TREE it is carried into a chunk's Segment as: one
   /// `Tags` master over a single `Tag` of one `SimpleTag` per name/value pair, in the order
   /// given, in front of empty `Targets` …
   fn tags_tree(pairs: &[(&str, String)]) -> Vec<MatroskaSpec> {
       let mut tree = vec![
           MatroskaSpec::Tags(Master::Start),
           MatroskaSpec::Tag(Master::Start),
           MatroskaSpec::Targets(Master::Start),
           MatroskaSpec::Targets(Master::End),
       ];
       for (name, value) in pairs {
           tree.push(MatroskaSpec::SimpleTag(Master::Start));
           tree.push(MatroskaSpec::TagName((*name).to_string()));
           tree.push(MatroskaSpec::TagString(value.clone()));
           tree.push(MatroskaSpec::SimpleTag(Master::End));
       } …"

Both are reached from the same framing call, so both are live on the response path — services/.../src/ops/get_media.rs:856-864:
  "fn push_framed_chunk(payload: &mut Vec<u8>, media: &[u8], pairs: &[(&str, String)]) {
       match carried_into_segment(media, pairs) {   // -> tags_tree
           Some(document) => payload.extend_from_slice(&document),
           None => {
               payload.extend_from_slice(media);
               payload.extend_from_slice(&tags_element(pairs));"

The byte-run -> element-tree direction the fix needs is already in this file — get_media.rs:924 `for read in WebmIterator::new(Cursor::new(media), &[])` — and `webm-iterable = "0.7"` is already a dependency (services/.../Cargo.toml:44).

Existing tests that cover both copies and must stay unchanged:
  tests/all/get_media.rs:585 `earliest_returns_every_persisted_chunk_with_its_metadata` and :664 `every_start_selector_resolves_to_its_documented_position` (read every chunk's tags back through `read_kvs_tags`, tests/all/get_media.rs:73);
  tests/all/get_media_chunk_tag_placement.rs:362 ("every chunk a `GetMedia` payload carries holds its own `AWS_KINESISVIDEO_*`") and :527 (the verbatim, non-document fallback that uses `tags_element`);
  tests/all/get_media_session_error_tags.rs:143 (the error element a stopped session ends with, also `tags_element`);
  tests/all/get_media.rs:1176 `the_chunk_framing_round_trips_at_every_size_boundary`, which calls `push_ebml_element` directly and is untouched by this change.

## Steps to Reproduce

1. Read services/.../src/ops/get_media.rs:799-844: `tags_element` and `tags_tree` each encode the same `Tags` > `Tag` > empty `Targets` + one `SimpleTag` per pair structure, and each doc comment states it is the same element as the other.
2. Note that both are live: `push_framed_chunk` (get_media.rs:856-864) uses the tree for a chunk that is a Matroska document and the byte form for one that is not, and `kvs_error_tags_element` (get_media.rs:792-797) uses the byte form for a stopped session.
3. Change the framing in one copy only — e.g. add a sixth `SimpleTag` pair to `kvs_tag_pairs` plus a second `Tag` wrapper in `tags_tree` — and the chunks served through the two paths of the same payload no longer carry the same element shape, while every assertion in tests/all/get_media_chunk_tag_placement.rs still only checks the path it exercises.
4. Confirm the de-duplication needs no new dependency: `webm-iterable` is already in services/.../Cargo.toml:44 and the file already turns Matroska bytes into `Vec<MatroskaSpec>` at get_media.rs:919-937.
