// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is read by the sibling named below, over
//! the mechanisms and the documents that decide it.
//!
//! It asked a distribution over a private Amazon S3 origin for keys the bucket does not hold, in
//! several shapes and in bursts, and read the refusal the fetching principal earns.
//! [`super::cloudfront_s3_origin_edge_authorization`] reads that same rule — `403 AccessDenied`
//! while the principal holds no `s3:ListBucket` and `404 NoSuchKey` once it does — over both
//! origin access mechanisms and over the documents that grant or withhold the listing, which is
//! what the refusal depends on; that it depends on neither the SHAPE of the absent key nor how
//! many times it is asked for follows from the refusal being the policies' decision and is not a
//! rule of its own. The axes it varied are read elsewhere all the same: the FORM of the key a
//! viewer asks for — a name at the bucket root, a nested one, a directory-style path — is read by
//! [`super::cloudfront_s3_origin_edge_authorization`] against the same two mechanisms, and
//! REPEATS of one viewer request under a policy that caches nothing are what
//! [`super::cloudfront_edge_cache_refresh`] and
//! [`super::cloudfront_custom_origin_alb_lambda_target_viewer_headers`] count.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare — it is to be removed by any
//! change that can delete a path. Why it is empty at all: this one test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
