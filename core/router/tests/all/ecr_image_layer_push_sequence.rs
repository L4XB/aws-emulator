// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed ONE service, so its rule is read in the
//! crate that owns it.
//!
//! It drove the Amazon ECR layer push sequence —
//! `InitiateLayerUpload` -> `UploadLayerPart` -> `CompleteLayerUpload`, the layer reported
//! `AVAILABLE` with the bytes pushed, the announced download URL serving exactly those
//! bytes, and a manifest over the pushed layer served back under its tag — and every call
//! it made was that one service's, so nothing it reported needed the assembled router. The
//! suite now lives, case for case, in
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/tests/all/image_layer_push_sequence.rs`,
//! whose test target links that crate alone.
//!
//! That the sequence's operations are claimed by Amazon ECR among every other service's
//! claims is still read here, by the router suites that push a layer on the assembled
//! emulator on their way to another service's answer —
//! `ecr_scan_announcement_reaches_a_waiting_queue_consumer`,
//! `ecr_push_starts_an_approval_gated_pipeline`,
//! `stack_task_definition_image_names_its_ecr_registry` among them.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
