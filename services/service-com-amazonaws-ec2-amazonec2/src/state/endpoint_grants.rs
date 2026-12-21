// SPDX-License-Identifier: CC0-1.0

//! Service-owned PrivateLink grants and opt-in consumer identities for embedded fixtures.

use super::ComAmazonawsEc2Amazonec2State as Store;

pub const ENDPOINT_PERMISSION: &str = "vpc-endpoint";

/// One consumer explicitly supplied by a trusted in-process caller. This is not
/// decoded from HTTP headers. The ordinary emulator account remains the provider.
#[derive(Clone, Debug)]
pub struct PrivateLinkConsumer {
    principal: String,
    account: String,
    root: String,
}

impl PrivateLinkConsumer {
    /// Bind one concrete ARN to the consumer side of an endpoint connection.
    pub fn from_arn(arn: &str) -> Option<Self> {
        if principal_type(arn)? == "All" {
            return None;
        }
        let (prefix, _) = arn.rsplit_once(':')?;
        let account = prefix.rsplit_once(':')?.1.to_owned();
        if account == ::engine::emulator_account_id() {
            return None;
        }
        Some(Self {
            principal: arn.to_owned(),
            account,
            root: format!("{prefix}:root"),
        })
    }

    /// The account that owns this consumer's interface endpoint.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// Account grants include users and roles in that account. A named grant is exact.
    pub fn allowed(&self, store: &Store, service: &str) -> bool {
        store
            .vpc_endpoint_permissions
            .get(service)
            .is_some_and(|grants| {
                ["*", self.root.as_str(), self.principal.as_str()]
                    .iter()
                    .any(|name| {
                        grants.contains_key(&(ENDPOINT_PERMISSION.to_owned(), (*name).to_owned()))
                    })
            })
    }
}

/// Validate the ARN forms supported by ModifyVpcEndpointServicePermissions.
/// The service does not support IAM paths in a principal ARN.
pub fn principal_type(value: &str) -> Option<&'static str> {
    if value == "*" {
        return Some("All");
    }
    let mut fields = value.splitn(6, ':');
    if fields.next()? != "arn"
        || !matches!(fields.next()?, "aws" | "aws-cn" | "aws-us-gov")
        || fields.next()? != "iam"
        || !fields.next()?.is_empty()
    {
        return None;
    }
    let account = fields.next()?;
    if account.len() != 12 || !account.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let resource = fields.next()?;
    if resource == "root" {
        return Some("Account");
    }
    let (kind, name) = resource.split_once('/')?;
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+=,.@_-".contains(&b))
    {
        return None;
    }
    match kind {
        "user" => Some("User"),
        "role" => Some("Role"),
        _ => None,
    }
}
