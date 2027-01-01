// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of the three router drivings of ONE rule: a call on the
//! CONTENTS of a resource is a CloudTrail DATA event of that resource, delivered as a gzipped
//! log file into the bucket of each trail whose event selectors admit it and of no other.
//!
//! Where the rule it drove is pinned instead:
//!
//! * the S3 OBJECT half of it, over two trails and every Region a client signs for, by the
//!   sibling `cloudtrail_s3_object_data_events_in_the_signed_region`, which keeps the selector
//!   rows, the negative-operator row and the key layout this suite asserted;
//! * what a delivered FILE and each RECORD in it carry, by the CloudTrail crate's own
//!   `tests/all/trail_log_file_delivery_of_s3_object_data_events.rs`, where the gzip reader
//!   lives — this suite could only ever assert the framing and the key, as its own header said;
//! * the refusal classes its rows drove (an absent key, a bucket policy that denies a role
//!   session) by Amazon S3's own crate, which serves and words them.
//!
//! Why the suite is a husk rather than gone: this crate's one integration-test target links
//! every service crate of the workspace, and the merge gate refuses every fix while that
//! binary's code reaches further than the x86-64 link limit — which it did. The husks of this
//! directory are where that reach is bought most cheaply, and a third driving of a rule two
//! other suites carry is the cheapest of all. The file itself stays only because the fixer tool
//! set cannot delete one; `automod` declares it as an empty module, which compiles to nothing.
//! It asserts nothing, on purpose.
