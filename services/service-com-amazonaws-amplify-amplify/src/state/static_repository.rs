// SPDX-License-Identifier: CC0-1.0

//! An optional local source for static repository builds. A test harness supplies
//! the connected branch's Git archive in memory. Nothing is fetched or executed.
//! Only the specified artifact directory is packaged, using the same bounded
//! ZIP reader as a manual deployment. Existing jobs keep their own staged files.

use super::{
    AmplifyBranch, BranchJob, JobConclusion, BUILD_STEP_NAME, JOB_STATUS_FAILED, JOB_STATUS_SUCCEED,
};
use crate::ops::types::JobSummary;

#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    repository: String,
    revision: String,
    base: String,
    archive: Vec<u8>,
}

impl AmplifyBranch {
    /// Bind an offline checkout for a static site. This is not a service operation.
    pub fn mount_static_source(
        &mut self,
        repository: &str,
        revision: &str,
        base: &str,
        archive: Vec<u8>,
    ) -> bool {
        if repository.is_empty()
            || repository.len() > 2048
            || !(revision.len() == 40 || revision.len() == 64)
            || !revision.bytes().all(|c| c.is_ascii_hexdigit())
            || base.len() > 512
            || base
                .split('/')
                .any(|p| matches!(p, "" | "." | "..") || p.contains('\\'))
            || archive.is_empty()
            || archive.len() > 1024 * 1024
        {
            return false;
        }
        self.static_source = Some(Snapshot {
            repository: repository.to_owned(),
            revision: revision.to_owned(),
            base: format!("{base}/"),
            archive,
        });
        true
    }

    /// Build exactly the connected branch revision or retain the unavailable-environment result.
    pub(crate) fn build_repository(
        &mut self,
        repository: &str,
        summary: &mut JobSummary,
    ) -> BranchJob {
        let Some(source) = self.static_source.as_ref().filter(|s| {
            s.repository == repository
                && (summary.commit_id == s.revision
                    || (summary.commit_id.is_empty() && summary.job_type != "RETRY"))
        }) else {
            return BranchJob::started(summary.clone());
        };
        summary.commit_id.clone_from(&source.revision);
        let files = crate::ops::start_deployment::archive_files(&source.archive)
            .ok()
            .map(|tree| {
                tree.into_iter()
                    .filter_map(|(name, bytes)| {
                        let key = name.strip_prefix(&source.base)?;
                        if key.is_empty() || key.starts_with('/') {
                            return None;
                        }
                        Some((key.to_owned(), bytes))
                    })
                    .collect::<std::collections::BTreeMap<_, _>>()
            });
        let Some(files) = files.filter(|files| !files.is_empty()) else {
            return BranchJob::settling(
                summary.clone(),
                JobConclusion {
                    status: JOB_STATUS_FAILED.to_owned(),
                    step_name: BUILD_STEP_NAME.to_owned(),
                    status_reason: Some(
                        "Static source did not yield any deployable files".to_owned(),
                    ),
                },
                Default::default(),
            );
        };
        let assets = files.keys().cloned().collect();
        self.stage_site(&summary.job_id, files);
        BranchJob::settling(
            summary.clone(),
            JobConclusion {
                status: JOB_STATUS_SUCCEED.to_owned(),
                step_name: BUILD_STEP_NAME.to_owned(),
                status_reason: None,
            },
            assets,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn branch_fixture() -> AmplifyBranch {
        AmplifyBranch::new(crate::ops::types::Branch {
            branch_arn: Default::default(),
            branch_name: Default::default(),
            description: Default::default(),
            tags: Default::default(),
            stage: Default::default(),
            display_name: Default::default(),
            enable_notification: Default::default(),
            create_time: super::super::now(),
            update_time: super::super::now(),
            environment_variables: Default::default(),
            enable_auto_build: Default::default(),
            enable_skew_protection: Default::default(),
            custom_domains: Default::default(),
            framework: Default::default(),
            active_job_id: Default::default(),
            total_number_of_jobs: Default::default(),
            enable_basic_auth: Default::default(),
            enable_performance_mode: Default::default(),
            thumbnail_url: Default::default(),
            basic_auth_credentials: Default::default(),
            build_spec: Default::default(),
            ttl: Default::default(),
            associated_resources: Default::default(),
            enable_pull_request_preview: Default::default(),
            pull_request_environment_name: Default::default(),
            destination_branch: Default::default(),
            source_branch: Default::default(),
            backend_environment_arn: Default::default(),
            backend: Default::default(),
            compute_role_arn: Default::default(),
        })
    }
    fn summary() -> JobSummary {
        JobSummary {
            job_arn: Default::default(),
            job_id: Default::default(),
            commit_id: Default::default(),
            commit_message: Default::default(),
            commit_time: super::super::now(),
            start_time: super::super::now(),
            status: Default::default(),
            end_time: Default::default(),
            job_type: Default::default(),
            source_url: Default::default(),
            source_url_type: Default::default(),
        }
    }
    const REVISION: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn missing_or_broken_archives_never_publish() {
        let mut branch = branch_fixture();
        let mut job = summary();
        assert!(!branch.mount_static_source("a", REVISION, "../site", vec![0]));
        assert!(branch.mount_static_source("a", REVISION, "site", vec![0]));
        let foreign = branch.build_repository("b", &mut job);
        assert!(job.commit_id.is_empty());
        assert_eq!(foreign.conclusion.status, JOB_STATUS_FAILED);
        let invalid = branch.build_repository("a", &mut job);
        assert_eq!(job.commit_id, REVISION);
        assert_eq!(invalid.conclusion.status, JOB_STATUS_FAILED);
        assert!(branch.staged_site.is_none());
    }

    #[test]
    fn only_artifacts_from_the_bound_revision_are_staged() {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in [
            ("README.md", "notes"),
            ("site/index.html", "hello"),
            ("other/index.html", "other"),
        ] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut writer, body.as_bytes()).unwrap();
        }
        let zip = writer.finish().unwrap().into_inner();
        let mut branch = branch_fixture();
        let mut job = JobSummary {
            job_id: "1".to_owned(),
            commit_id: "other".to_owned(),
            ..summary()
        };
        assert!(branch.mount_static_source("a", REVISION, "site", zip));
        assert_eq!(
            branch.build_repository("a", &mut job).conclusion.status,
            JOB_STATUS_FAILED
        );
        assert!(branch.staged_site.is_none());
        job.commit_id.clear();
        let queued = branch.build_repository("a", &mut job);
        assert_eq!(queued.conclusion.status, JOB_STATUS_SUCCEED);
        assert_eq!(queued.conclusion.step_name, BUILD_STEP_NAME);
        assert!(branch.site.is_empty());
        let stage = branch.staged_site.unwrap();
        assert_eq!(stage.job_id, "1");
        assert_eq!(stage.files.len(), 1);
        assert_eq!(stage.files["index.html"], b"hello");
    }
}
