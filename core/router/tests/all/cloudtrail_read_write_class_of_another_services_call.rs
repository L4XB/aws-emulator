// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do
//! (`generated_root_declares_its_suite_directory`): `automod` declares it as a module of this
//! target with nothing in it.
//!
//! The rule it briefly read — that `EventSelector$ReadWriteType` states which class of the
//! account's MANAGEMENT calls a trail delivers, for the calls of every service of the account —
//! is pinned in the CloudTrail crate's own suite,
//! `trail_delivery_of_each_read_write_class`, which mounts the same three services on one
//! engine and, unlike this test crate (which can take no decompressor), INFLATES each delivered
//! log file and asserts the records themselves, including the `readOnly` each one carries. It
//! belongs there rather than here because this binary links every service crate and every suite
//! of this directory and is already at the size the merge gate may link, and because the rule
//! needs no second service beyond the three that crate already mounts.
//!
//! What the same delivery pipeline does on the STARTED emulator, over TLS with SigV4-signed
//! calls, is pinned by [`super::cloudtrail_cognito_identity_trail_delivery_on_a_started_emulator`]
//! and [`super::cloudtrail_cognito_identity_trail_delivery_outside_the_leader_region`].
