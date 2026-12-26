// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the rule it read are pinned, each over a
//! wider input set than the cross-product it drove.
//!
//! What it held: for every row, `CreateServerlessCache` called directly and the same engine and
//! `MajorEngineVersion` deployed through a CloudFormation stack, asserting the stack's terminal
//! status follows the direct verdict.
//!
//! * the OWNING service's half — which `MajorEngineVersion` a serverless cache may run, read from
//!   the live `DescribeCacheEngineVersions` catalog, the `Specified engine does not support major
//!   engine version (<version>).` refusal for a line it publishes nothing for, and nothing stored
//!   for a refused row — is
//!   `services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/serverless_major_engine_version_catalog.rs`,
//!   whose rows span every published engine, every form of a version (a line, a line with a minor
//!   component, an exact release), both sides of the catalog, and both operations that take the
//!   member;
//! * the CloudFormation half — a declared resource being created through the owning service's own
//!   create, so a property that create refuses fails the resource and a stack created with
//!   `OnFailure=ROLLBACK` settles `ROLLBACK_COMPLETE` with nothing left behind in that service —
//!   is `cloudformation_provisions_elasticache_serverless_caches.rs` beside it, whose refused rows
//!   include a `MajorEngineVersion` the declared engine does not offer, carrying ElastiCache's own
//!   sentence, beside two further rules of the same owning service.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! link budget the x86-64 release is measured against: a suite whose two halves are each already
//! pinned is code that binary pays for and nothing in it buys.
