// SPDX-License-Identifier: CC0-1.0

//! Local organization roster only. No account login, role, billing or email side effects.

use super::{
    AccountRecord, ChildRef, ComAmazonawsOrganizationsAwsorganizationsv20161128State as State,
    ACCOUNT_JOINED_METHOD_CREATED, ACCOUNT_STATUS_ACTIVE, ARN_REGION, ARN_SERVICE,
    CHILD_TYPE_ACCOUNT,
};
use crate::ops::types::CreateAccountStatus;

impl State {
    /// Complete a local request under the same lock as its root edge and status record.
    pub(crate) fn create_member(
        &mut self,
        email: String,
        name: String,
    ) -> Option<CreateAccountStatus> {
        let organization_id = self.organization.as_ref()?.id.clone();
        let root_id = self.root()?.id.clone();
        let now = ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now());
        let mut status = CreateAccountStatus {
            id: Some(format!("car-{}", self.mint_suffix(16))),
            requested_timestamp: Some(now),
            completed_timestamp: Some(now),
            account_name: Some(name.clone()),
            ..Default::default()
        };
        if self
            .accounts
            .values()
            .any(|a| a.email.eq_ignore_ascii_case(&email))
        {
            status.state = Some("FAILED".into());
            status.failure_reason = Some("EMAIL_ALREADY_EXISTS".into());
        } else {
            let id = self.mint_account_id();
            self.accounts.insert(
                id.clone(),
                AccountRecord {
                    arn: ::engine::emulator_arn(
                        ARN_SERVICE,
                        ARN_REGION,
                        &format!("account/{organization_id}/{id}"),
                    ),
                    id: id.clone(),
                    email,
                    name,
                    status: ACCOUNT_STATUS_ACTIVE.into(),
                    joined_method: ACCOUNT_JOINED_METHOD_CREATED.into(),
                    joined_timestamp: now,
                },
            );
            self.children.entry(root_id).or_default().push(ChildRef {
                id: id.clone(),
                child_type: CHILD_TYPE_ACCOUNT.into(),
            });
            status.state = Some("SUCCEEDED".into());
            status.account_id = Some(id);
        }
        self.creation_requests.push(status.clone());
        Some(status)
    }

    /// Direct account edges, excluding nested units and their descendants.
    pub(crate) fn account_children(&self, parent: &str) -> impl Iterator<Item = &str> {
        self.children
            .get(parent)
            .into_iter()
            .flatten()
            .filter(|child| child.child_type == CHILD_TYPE_ACCOUNT)
            .map(|child| child.id.as_str())
    }

    /// Transfer one verified account edge. Leave records and direct policy targets intact.
    pub(crate) fn transfer_member(
        &mut self,
        account: &str,
        source: &str,
        destination: String,
    ) -> bool {
        let Some(siblings) = self.children.get_mut(source) else {
            return false;
        };
        let Some(index) = siblings
            .iter()
            .position(|c| c.child_type == CHILD_TYPE_ACCOUNT && c.id == account)
        else {
            return false;
        };
        let edge = siblings.remove(index);
        if siblings.is_empty() {
            self.children.remove(source);
        }
        self.children.entry(destination).or_default().push(edge);
        true
    }
}
