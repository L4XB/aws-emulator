// SPDX-License-Identifier: CC0-1.0

//! Execute nominal S3 COPY and TAG sequences on a completed local upload.
//! One file's collision stops only its workflow. A failed workflow never changes
//! the result of the connector that already delivered the file.

use super::{connector_delivery::s3_client, ComAmazonawsTransferTransferserviceState};
use crate::ops::types::{CopyStepDetails, S3FileLocation, TagStepDetails, WorkflowStep};
use ::aws_sdk_s3::types::{Tag, Tagging};
use ::engine::ServiceState;
use ::smithy_server_runtime::EmbeddedEmulator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Completed,
    Failed,
}

type Store = ServiceState<ComAmazonawsTransferTransferserviceState>;

/// A single upload and an immutable snapshot of the steps selected on arrival.
pub(super) struct Run {
    pub id: (String, String),
    pub source: S3FileLocation,
    pub steps: Vec<WorkflowStep>,
}

pub(super) fn supports(steps: &[WorkflowStep]) -> bool {
    !steps.is_empty()
        && steps
            .iter()
            .all(|step| matches!(step.r#type.as_deref(), Some("COPY" | "TAG")))
}

/// An aborted delivery future must not leave the execution permanently active.
struct Completion<'a> {
    store: &'a Store,
    id: &'a (String, String),
    outcome: State,
}

impl Drop for Completion<'_> {
    fn drop(&mut self) {
        if let Some(record) = self.store.lock().workflow_executions.get_mut(self.id) {
            record.managed = Some(self.outcome);
        }
    }
}

impl Run {
    pub(super) async fn execute(&self, callback: &EmbeddedEmulator, region: &str, store: &Store) {
        let mut completion = Completion {
            store,
            id: &self.id,
            outcome: State::Failed,
        };
        if let Some(file) = File::from_upload(&self.source) {
            let client = s3_client(callback, region);
            if execute_steps(&client, file, &self.steps).await.is_ok() {
                completion.outcome = State::Completed;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct File {
    bucket: String,
    key: String,
    version: Option<String>,
    etag: Option<String>,
}

impl File {
    fn from_upload(source: &S3FileLocation) -> Option<Self> {
        Some(Self {
            bucket: source.bucket.clone()?,
            key: source.key.clone()?,
            version: source.version_id.clone(),
            etag: source.etag.clone(),
        })
    }

    fn destination(&self, details: &CopyStepDetails) -> Option<(String, String)> {
        let location = details.destination_file_location.as_ref()?;
        let target = location.s3_file_location.as_ref()?;
        let bucket = target.bucket.as_deref()?;
        let prefix = target.key.as_deref()?;
        // Never materialize an unresolved workflow variable as a literal key.
        if bucket.is_empty()
            || prefix.is_empty()
            || prefix.contains("${")
            || location.efs_file_location.is_some()
        {
            return None;
        }
        let key = if prefix.ends_with('/') {
            let name = self.key.rsplit('/').next().filter(|v| !v.is_empty())?;
            format!("{prefix}{name}")
        } else {
            prefix.to_string()
        };
        (bucket != self.bucket || key != self.key).then(|| (bucket.to_string(), key))
    }

    async fn copy_to(
        &self,
        client: &::aws_sdk_s3::Client,
        details: &CopyStepDetails,
    ) -> Result<Self, ()> {
        let (bucket, key) = self.destination(details).ok_or(())?;
        let read = client
            .get_object()
            .bucket(&self.bucket)
            .key(&self.key)
            .set_version_id(self.version.clone())
            .set_if_match(self.etag.clone())
            .send()
            .await
            .map_err(|_| ())?;
        let mut write = client
            .put_object()
            .bucket(&bucket)
            .key(&key)
            .set_metadata(read.metadata().cloned())
            .set_content_type(read.content_type().map(str::to_owned));
        match details.overwrite_existing.as_deref().unwrap_or("FALSE") {
            // A conditional write closes the race between a destination check
            // and the new write. A collision stops the remaining steps.
            "FALSE" => write = write.if_none_match("*"),
            "TRUE" => (),
            _ => return Err(()),
        }
        let body = read.body.collect().await.map_err(|_| ())?.into_bytes();
        let reply = write
            .body(::aws_sdk_s3::primitives::ByteStream::from(body))
            .send()
            .await
            .map_err(|_| ())?;
        Ok(Self {
            bucket,
            key,
            etag: reply.e_tag().map(str::to_owned),
            version: reply.version_id().map(str::to_owned),
        })
    }

    async fn tag(&self, client: &::aws_sdk_s3::Client, details: &TagStepDetails) -> Result<(), ()> {
        let updates = details
            .tags
            .as_deref()
            .filter(|items| !items.is_empty())
            .ok_or(())?;
        let current = client
            .get_object_tagging()
            .bucket(&self.bucket)
            .key(&self.key)
            .set_version_id(self.version.clone())
            .send()
            .await
            .map_err(|_| ())?;
        let mut tags = current.tag_set().to_vec();
        for change in updates {
            tags.retain(|tag| tag.key() != change.key);
            tags.push(
                Tag::builder()
                    .key(&change.key)
                    .value(&change.value)
                    .build()
                    .map_err(|_| ())?,
            );
        }
        let tagging = Tagging::builder()
            .set_tag_set(Some(tags))
            .build()
            .map_err(|_| ())?;
        client
            .put_object_tagging()
            .bucket(&self.bucket)
            .key(&self.key)
            .set_version_id(self.version.clone())
            .tagging(tagging)
            .send()
            .await
            .map_err(|_| ())?;
        Ok(())
    }
}

fn input<'a>(
    selector: Option<&str>,
    original: &'a File,
    previous: &'a File,
) -> Result<&'a File, ()> {
    match selector.unwrap_or("${previous.file}") {
        "${previous.file}" => Ok(previous),
        "${original.file}" => Ok(original),
        _ => Err(()),
    }
}

async fn execute_steps(
    client: &::aws_sdk_s3::Client,
    original: File,
    steps: &[WorkflowStep],
) -> Result<(), ()> {
    let mut previous = original.clone();
    for step in steps {
        match step.r#type.as_deref() {
            Some("COPY") => {
                let details = step.copy_step_details.as_ref().ok_or(())?;
                let file = input(
                    details.source_file_location.as_deref(),
                    &original,
                    &previous,
                )?;
                previous = file.copy_to(client, details).await?;
            }
            Some("TAG") => {
                let details = step.tag_step_details.as_ref().ok_or(())?;
                let file = input(
                    details.source_file_location.as_deref(),
                    &original,
                    &previous,
                )?;
                file.tag(client, details).await?;
                previous = file.clone();
            }
            _ => return Err(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{InputFileLocation, S3InputFileLocation};
    use crate::state::workflow_runs::WorkflowExecution;

    fn loc(key: &str) -> File {
        File {
            bucket: "inbox".into(),
            key: key.into(),
            version: None,
            etag: None,
        }
    }

    fn destination(bucket: &str, key: &str) -> CopyStepDetails {
        CopyStepDetails {
            destination_file_location: Some(InputFileLocation {
                s3_file_location: Some(S3InputFileLocation {
                    bucket: Some(bucket.into()),
                    key: Some(key.into()),
                }),
                efs_file_location: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn folder_uses_the_uploaded_basename_and_a_fixed_key_renames_it() {
        let f = loc("nested/path/bill.csv");
        assert_eq!(
            f.destination(&destination("archive", "current/")),
            Some(("archive".into(), "current/bill.csv".into()))
        );
        assert_eq!(
            f.destination(&destination("archive", "latest")),
            Some(("archive".into(), "latest".into()))
        );
        assert!(f
            .destination(&destination("inbox", "nested/path/"))
            .is_none());
        assert!(f
            .destination(&destination("archive", "${transfer:UserName}/"))
            .is_none());
        assert!(loc("nested/")
            .destination(&destination("archive", "dir/"))
            .is_none());
    }

    #[test]
    fn default_input_follows_the_chain_and_explicit_original_stays_available() {
        let upload = loc("source");
        let copy = loc("copy");
        assert_eq!(input(None, &upload, &copy), Ok(&copy));
        assert_eq!(input(Some("${previous.file}"), &upload, &copy), Ok(&copy));
        assert_eq!(input(Some("${original.file}"), &upload, &copy), Ok(&upload));
        assert!(input(Some("invalid"), &upload, &copy).is_err());
    }

    #[test]
    fn mixed_custom_chains_never_run_a_partial_managed_sequence() {
        let steps = ["COPY", "TAG", "CUSTOM"].map(|name| WorkflowStep {
            r#type: Some(name.into()),
            ..Default::default()
        });
        assert!(!supports(&[]));
        assert!(supports(&steps[..2]));
        assert!(!supports(&steps));
    }

    #[test]
    fn managed_executions_are_active_only_until_storage_is_done() {
        let mut run = WorkflowExecution {
            managed: Some(State::Running),
            ..Default::default()
        };
        assert!(run.is_running());
        run.managed = Some(State::Failed);
        assert_eq!(run.reported_status(), "EXCEPTION");
        assert!(!run.is_running());
        run.managed = Some(State::Completed);
        assert_eq!(run.reported_status(), "COMPLETED");
        assert!(!run.is_running());
    }
}
