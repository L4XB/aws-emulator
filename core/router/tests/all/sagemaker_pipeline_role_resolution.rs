// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving of the SageMaker role-resolution
//! rule over one more resource family, kept because `automod` declares one module per `.rs` file
//! beside it and the tool set that emptied this one can write a file but not remove it.
//!
//! What it held: a pipeline create resolving the role it would run under against this account's
//! IAM before storing anything, and answering as that family words the fact when IAM says
//! SageMaker cannot assume it.
//!
//! Who holds that rule now: [`crate::sagemaker_create_admission`], whose harness this suite drove
//! and which pins the rule over the job creates, and
//! [`crate::sagemaker_execution_role_admission`], which drives the families whose recorded refusal
//! is worded differently, the creates taking several roles, the reads that follow a refused
//! create, and the create that reports the failure on the resource instead. What this file added
//! was the same rule driven again over one more family.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving of a rule siblings already pin is the coverage that costs
//! that binary the most and buys the least. The next change able to delete a path should delete
//! this one.
