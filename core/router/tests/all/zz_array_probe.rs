// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the harness of [`crate::batch_job_container_runs_its_images_entry_point`] over an
//! ARRAY job, to see the index variables each child's container carries. The array axis is
//! asserted by [`crate::batch_served_sequential_array_failure`], which runs the children of one
//! array job through that same harness, and the container's own program by the suite that owns
//! the harness — so what this file held was another driving of the two.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
