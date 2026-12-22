// SPDX-License-Identifier: CC0-1.0

//! A clock-driven pass over directory bucket objects and pending uploads.
//! Time is supplied by the embedding caller. No clock is changed globally,
//! no wall-clock scheduler is implied, and the pass never issues credentials.
use super::{Bucket, ComAmazonawsS3Amazons3State, ObjectDeletion, UploadAbort};
use serde_json::{json, Value};
use std::time::SystemTime;

/// The work actually performed during one pass. A blocked pass changes nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DirectoryLifecyclePass {
    pub permitted: bool,
    pub expired: Vec<String>,
    pub aborted: Vec<(String, String)>,
}

/// Support the documented explicit ReadWrite grant in isolation. Unsupported
/// statements, conditions and combinations (including any deny) fail closed.
/// This local worker is not a general IAM evaluator.
fn granted(policy: &str, arn: &str) -> bool {
    let Ok(document) = serde_json::from_str::<Value>(policy) else {
        return false;
    };
    let statement = match &document["Statement"] {
        Value::Array(values) if values.len() == 1 => &values[0],
        v if v.is_object() => v,
        _ => return false,
    };
    let Some(fields) = statement.as_object() else {
        return false;
    };
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "Sid" | "Effect" | "Principal" | "Resource" | "Action" | "Condition"
        )
    }) {
        return false;
    }
    let one = |v: &Value, target: &str| {
        v == target
            || v.as_array()
                .is_some_and(|arr| arr.len() == 1 && arr[0] == target)
    };
    statement["Effect"] == "Allow"
        && one(&statement["Resource"], arn)
        && one(&statement["Action"], "s3express:CreateSession")
        && statement["Principal"] == json!({"Service":"lifecycle.s3.amazonaws.com"})
        && statement["Condition"] == json!({"StringEquals":{"s3express:SessionMode":"ReadWrite"}})
}

impl Bucket {
    /// Select the policy namespace from the actual stored bucket, including
    /// its region and owner for S3 Express. General-purpose rules are unchanged.
    pub fn policy_targets_bucket(&self, name: &str, policy: &str) -> bool {
        if !self.is_directory() {
            return super::policy_resource_fault(policy).is_none()
                && super::policy_resource_outside_bucket(policy, name).is_none();
        }
        let own = self.arn(name);
        let resources = ::service_common::iam_policy::resource_element_values(policy);
        !resources.is_empty() && resources.into_iter().all(|v| v == own)
    }
}

impl ComAmazonawsS3Amazons3State {
    /// Apply due actions to a directory bucket using the same lifecycle
    /// selectors as the API and the normal storage removal paths. No
    /// current version or upload is removed unless its own deadline is due.
    pub fn run_directory_lifecycle(
        &mut self,
        name: &str,
        now: SystemTime,
    ) -> Option<DirectoryLifecyclePass> {
        let bucket = self.bucket(name).filter(|b| b.is_directory())?;
        let mut pass = DirectoryLifecyclePass::default();
        if !bucket
            .policy
            .as_deref()
            .is_some_and(|doc| granted(doc, &bucket.arn(name)))
        {
            return Some(pass);
        }
        pass.permitted = true;
        let objects: Vec<String> = bucket
            .version_keys()
            .into_iter()
            .filter(|key| {
                bucket
                    .object(key)
                    .and_then(|v| bucket.object_expiration(key, v))
                    .is_some_and(|e| e.expires_at <= now)
            })
            .map(str::to_owned)
            .collect();
        let uploads: Vec<_> = bucket
            .multipart_uploads()
            .iter()
            .filter(|(_, u)| {
                bucket
                    .multipart_upload_abort(&u.key, u.initiated_at)
                    .is_some_and(|a| a.aborts_at <= now)
            })
            .map(|(id, u)| (u.key.clone(), id.clone()))
            .collect();
        for key in objects {
            if matches!(
                self.remove_object(name, &key),
                Some(ObjectDeletion::Removed)
            ) {
                pass.expired.push(key);
            }
        }
        for (key, id) in uploads {
            if matches!(
                self.abort_multipart_upload(name, &id, &key),
                Some(UploadAbort::Discarded)
            ) {
                pass.aborted.push((key, id));
            }
        }
        Some(pass)
    }
}
