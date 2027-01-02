// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! sibling pins over the same two services, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: tag discovery of an Amazon SNS topic — a topic the owning service holds a tag for
//! being a row of the tagging index of the Region the topic LIVES in, reported by `GetResources`
//! with a `TagFilters` naming that key and value, reported in no other Region, not reported for a
//! value the topic never carried, and no longer reported once `UntagResource` takes the key off —
//! driven against the built binary in each Region a client signs for.
//!
//! Who holds that rule: [`crate::sns_topic_tags_reach_the_tagging_index`], over the same two
//! services on a router assembled in the test process, whose `pub(crate)` form encoder and XML
//! reader this file borrowed.
//!
//! What is knowingly given up: the harness, and the repetition of the whole cycle in each of
//! several Regions on it. The Region a topic's ARN is minted for, and the Region an index read is
//! served in, are read by the sibling above and by the owning services' own suites.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second driving of a rule a sibling already pins is
//! where that reach is bought most cheaply, which is why this directory already keeps husks of
//! exactly that kind. It asserts nothing, on purpose, and is to be removed by any change that can
//! delete a path.
