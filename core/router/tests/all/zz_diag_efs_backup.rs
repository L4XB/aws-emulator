// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, and only because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test.
//!
//! What it held: a throw-away diagnostic that started the built binary and drove the AWS Backup
//! and Amazon EFS calls of the backup-job lifecycle over its TLS port, to find out what a client
//! reading a started backup job is answered. The rule it was written to investigate is pinned,
//! for good, by `service-com-amazonaws-backup-cryocontrollerusermanager`'s own
//! `backup_job_completes_when_its_backup_is_taken` and `efs_backup_restore_round_trip` suites,
//! which drive the same calls through that crate's own wire, so nothing is given up by its
//! being empty here.
//!
//! The next change able to delete a file should delete it.
