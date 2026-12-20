// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the load
//! balancer it drives, as
//! `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/tests/all/acm_certificate_eligibility_and_in_use_by.rs`,
//! where that crate's harness already mounts a second service on one engine. Nothing is
//! lost: every row it read — the key algorithms a Classic load balancer serves, an ARN of
//! another Region, an ARN the account holds no certificate under, and the load balancer a
//! certificate's report names while a listener presents it — is read there.
