// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, assertion for assertion, into the crate
//! that owns the contact flow it drove.
//!
//! What it held — the CUSTOMER PROFILES blocks of an Amazon Connect contact flow, read where a
//! client reads them: that a create block writes its profile into the domain the instance is
//! integrated with and takes its success branch, and takes its error branch whenever it cannot
//! (no integration at all, a domain named outside the prefix Amazon Connect requires, a value
//! Customer Profiles itself refuses), that a lookup block routes on HOW MANY profiles it
//! matched (none, exactly one — whose members the rest of the flow may reference — or several),
//! and that an update block writes through to the profile and leaves it exactly as it was when
//! Customer Profiles refuses the value it carried — needs Amazon Connect and Amazon Connect
//! Customer Profiles and nothing else. It moved into
//! `services/service-com-amazonaws-connect-amazonconnectservice/tests/all/contact_flow_customer_profiles_blocks.rs`,
//! where Connect — the service that runs the flow and takes the branch — mounts Customer
//! Profiles beside itself on one shared engine exactly as `core/router/src/lib.rs` mounts them
//! (that crate's `[dev-dependencies]` names it for this suite), so nothing this file asserted
//! is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are all
//! mounted by ONE service crate's own test target belongs in that crate's test binary. The
//! fixer tool set that wrote this can write a file but not remove one; `automod` declares it
//! as an empty module, which runs no test, and the next change able to delete a path should
//! delete it.
