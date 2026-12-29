// SPDX-License-Identifier: CC0-1.0

//! Shared direct and resolved reads over one snapshot of the folder tree.

use super::{ComAmazonawsQuicksightQuicksight20180401State, ResourcePermission};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct FolderGrantPage {
    pub arn: String,
    pub permissions: Vec<ResourcePermission>,
    pub next_token: Option<String>,
}

pub(crate) enum GrantReadError {
    Missing,
    InvalidToken,
    BrokenPath,
}

/// The namespace is a segment of QuickSight user and group ARNs. Account
/// principals are independent of any particular QuickSight namespace.
fn visible(principal: &str, namespace: Option<&str>) -> bool {
    let Some(wanted) = namespace else { return true };
    let Some(resource) = principal.splitn(6, ':').nth(5) else {
        return true;
    };
    match resource.split_once('/') {
        Some(("user" | "group", rest)) => rest.split_once('/').is_some_and(|(ns, _)| ns == wanted),
        _ => true,
    }
}

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// Combine grants by principal before taking a page. An ancestor must
    /// resolve to its complete stored ARN inside this same account.
    pub(crate) fn folder_grants(
        &self,
        account: &str,
        id: &str,
        inherited: bool,
        namespace: Option<&str>,
        next_token: Option<&str>,
        max_results: Option<i32>,
    ) -> Result<FolderGrantPage, GrantReadError> {
        let folder = self.folder(account, id).ok_or(GrantReadError::Missing)?;
        let scope = format!("{}|{}|{}|", folder.arn, inherited, namespace.unwrap_or(""));
        let after = next_token
            .map(|token| {
                let decoded =
                    super::decode_page_token(token).ok_or(GrantReadError::InvalidToken)?;
                decoded
                    .strip_prefix(&scope)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or(GrantReadError::InvalidToken)
            })
            .transpose()?;
        let mut grants = BTreeMap::<String, BTreeSet<String>>::new();
        let mut add = |entries: &[ResourcePermission]| {
            for grant in entries {
                if visible(&grant.principal, namespace) {
                    grants
                        .entry(grant.principal.clone())
                        .or_default()
                        .extend(grant.actions.iter().cloned());
                }
            }
        };
        add(&folder.permissions);
        if inherited {
            for arn in &folder.ancestor_arns {
                let ancestor = self
                    .folder_by_arn(account, arn)
                    .ok_or(GrantReadError::BrokenPath)?;
                add(&ancestor.permissions);
            }
        }
        let limit = max_results
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(super::DEFAULT_MAX_RESULTS);
        let mut remaining = grants
            .into_iter()
            .filter(|(principal, _)| after.as_ref().is_none_or(|key| principal > key));
        let permissions: Vec<_> = remaining
            .by_ref()
            .take(limit)
            .map(|(principal, actions)| ResourcePermission {
                principal,
                actions: actions.into_iter().collect(),
            })
            .collect();
        let next_token = remaining
            .next()
            .and_then(|_| permissions.last())
            .map(|last| super::encode_page_token(&format!("{scope}{}", last.principal)));
        Ok(FolderGrantPage {
            arn: folder.arn.clone(),
            permissions,
            next_token,
        })
    }
}
