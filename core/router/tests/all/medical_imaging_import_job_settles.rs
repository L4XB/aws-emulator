// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the rule, as
//! `services/service-com-amazonaws-medicalimaging-ahigatewayservice/tests/all/dicom_import_job_settles.rs`.
//!
//! Every call it made reached AWS HealthImaging, the IAM that holds the role an import runs
//! as, or the Amazon S3 that holds the objects it reads and the results it writes — and both
//! of those are now that crate's own test dependencies, mounted beside it there, so the whole
//! hand-off is driven in its own test target and the suite needed no service this crate alone
//! assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
