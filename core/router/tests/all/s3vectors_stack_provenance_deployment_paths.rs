// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving of a rule its sibling pins, kept
//! because `automod` declares one module per `.rs` file beside it and the tool set that emptied
//! this one can write a file but not remove it.
//!
//! What it held: the three `aws:cloudformation:*` tags an Amazon S3 Vectors resource carries,
//! varied over the OTHER half of that rule — which stack operation provisioned the resource
//! (`CreateStack`, an executed `CREATE` change set, an `UpdateStack` that adds a resource), and
//! what a caller's own tag writes do around the three records.
//!
//! Who holds that rule now: [`super::cloudformation_stamps_s3vectors_stack_provenance`], whose
//! own header names this file as the other half of the one rule and which carries the wider
//! table — how many stack tags are in force, how many resources the template declares, whether
//! the declaration states tags of its own, whether a key collides, and which of the two S3
//! Vectors types the resource is — with the same agreement between the two crates (CloudFormation
//! stamps the tags, S3 Vectors stores and reports them) and the same control, a bucket created
//! straight through the owning service that belongs to no stack and carries none of the three.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving of a rule a sibling already pins over a wider table is the
//! coverage that costs that binary the most and buys the least. The next change able to delete a
//! path should delete this one.
