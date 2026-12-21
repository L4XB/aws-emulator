// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned in the crate that owns the
//! behaviour, where the same services are mounted beside it on one shared engine.
//!
//! It read the Secrets Manager json-key selector end to end — the reference round-tripping
//! byte for byte through `DescribeTaskDefinition`, the whole document beside the one key a
//! selector names, the stop a selector naming a key the document does not state earns, and the
//! start that waits for the retrieval of a task's execution resources. Those are read by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_secret_selector_differential.rs`
//! (the round trip and the two halves of the differential over a table of selector forms, plus
//! the outstanding retrieval), by `container_secret_json_key_probe.rs` beside it (the same
//! differential with the execution role's grant created through IAM's own API), by
//! `container_secret_values.rs` and `container_secret_json_key_per_container.rs` (the selector
//! forms a reference may carry, and the refusal classes a reference that resolves to nothing
//! earns) and by `container_secret_version_selectors.rs` (the VERSION positions written after
//! the key — a staging label or a version id selecting an earlier version, and the refusals a
//! label nothing carries, an id nothing is held under or a label and an id that disagree earn —
//! each row also asserting the byte-for-byte round trip and holding over both spellings of the
//! shell invocation that carries the container's program).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
