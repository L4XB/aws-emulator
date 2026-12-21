// SPDX-License-Identifier: CC0-1.0

//! MOVED — this suite now lives beside the service that WORDS the refusal it is about:
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/assume_role_denial_detail_resolves.rs`,
//! which mounts the service that owns the authorization details of a refused request beside the
//! token service and the identity service on one engine, and reads the record back over that
//! service's own wire.
//!
//! It is here as an empty module rather than as a second copy: this binary links every service
//! crate and every suite under `core/router/tests/all/`, so a suite that one service crate can
//! mount what it needs for belongs there, where it costs this binary nothing.
