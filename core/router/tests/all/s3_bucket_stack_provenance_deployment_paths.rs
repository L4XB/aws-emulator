// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links (CloudFormation beside Amazon S3), and every half of what it read is read
//! there, each over a wider table — while this target's one integration-test binary, which
//! links every service crate of the emulator, has to stay inside the link budget.
//!
//! What it read, and where each half is read now:
//!
//! * the tag set a bucket CloudFormation provisioned carries — the stack-level `Tags` plus the
//!   three records CloudFormation writes itself — read back through `GetBucketTagging`, is the
//!   CloudFormation crate's `tests/all/bucket_stack_provenance_handles.rs`, with the same rule
//!   over several owning services and over the number, form and collisions of the declared
//!   tags in that crate's `tests/all/stack_tag_propagation.rs`. Tagging is part of
//!   PROVISIONING, which is one path whatever stack operation enters it, and that path's other
//!   entrances are pinned in that crate too: an executed change set by
//!   `tests/all/change_set_lifecycle.rs`, an update that adds a resource by
//!   `tests/all/bucket_property_updates.rs`, and the Region a bucket is provisioned in by
//!   `tests/all/bucket_created_in_the_stacks_own_region.rs`;
//! * the boundary the documented `NoSuchTagSet` refusal sits on — a bucket that really carries
//!   no tag at all, before a tag write, after one, and after the tag set is deleted again — is
//!   Amazon S3's own rule, read in that crate's `tests/all/bucket_policy_and_tagging.rs`, with
//!   the control for a bucket no stack provisioned kept beside the provenance rows in
//!   `tests/all/bucket_stack_provenance_handles.rs`.
