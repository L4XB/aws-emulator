// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the started-binary driving of the CloudFormation deploy loop,
//! kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation
//! against the emulator a client STARTS — a stack creating an application, an application
//! version built from a source bundle a client uploaded to the storage location, the identities
//! the environment runs on and a single-instance enhanced-health environment deploying that
//! version — reaching the TERMINAL stack status `CREATE_COMPLETE`, with
//! `DescribeApplicationVersions` then listing exactly the created version,
//! `DescribeEnvironments` reporting that label on the one live environment, and
//! `DescribeEnvironmentHealth(AttributeNames=["All"])` settling on `Ready` with a running
//! `HealthStatus`.
//!
//! Who holds that rule now: the owning crate's own suites
//! (`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/declared_estate_deploy_settles.rs`
//! for the create side and `.../declared_estate_teardown_settles.rs` for the delete side),
//! which drive the SAME loop with CloudFormation, Amazon S3, IAM, Amazon EC2, Amazon EC2 Auto
//! Scaling and Elastic Load Balancing mounted beside Elastic Beanstalk on one engine — the
//! assembled emulator's own arrangement — over a wider table than this file carried: who decides
//! the environment's AND the application's names, how the environment reads the service role the
//! same stack created, and whether the uploaded archive carries the entry point the platform
//! starts. Every estate there is deployed into one long-lived store, so each meets the records
//! the ones before it left behind.
//!
//! What is knowingly given up: the same loop driven over TLS with signed calls against the built
//! binary. The emulator is still built, booted and served on every submit by the merge gate's
//! own boot-and-serve check.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A driving
//! that the owning crate's own test binary can carry is where that reach is bought most
//! cheaply, which is the same trade the hundreds of husks beside this file record. It asserts
//! nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
