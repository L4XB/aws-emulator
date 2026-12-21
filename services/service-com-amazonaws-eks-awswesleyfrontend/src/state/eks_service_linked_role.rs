// SPDX-License-Identifier: CC0-1.0

//! The ROLE Amazon EKS itself authenticates as, and the access entry every cluster
//! it manages carries for it.
//!
//! Amazon EKS reaches the Kubernetes API of a cluster it manages as an
//! authenticated principal of its own: the service-linked role it assumes in the
//! account, filed under the IAM path reserved for one
//! (`role/aws-service-role/<service principal>/<role name>`).
//!
//! That access travels through an access entry of the cluster like any other, so
//! the cluster EKS provisions starts out holding one for that role — beside the
//! bootstrap grant `CreateCluster` materialises for the principal that called it
//! ([`super::cluster_creator_access`]) and whatever `CreateAccessEntry` writes
//! later. Every reader of the slice therefore reports it: `ListAccessEntries`
//! enumerates it, `DescribeAccessEntry` reads it back, and a `CreateAccessEntry`
//! naming the same principal is the conflict a second entry for one principal
//! always is.
//!
//! Nothing here mints an IAM role: the role belongs to the account.

use super::*;

/// The name IAM holds Amazon EKS's service-linked role under.
pub const EKS_SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForAmazonEKS";

/// The ARN of Amazon EKS's service-linked role in this account:
/// `arn:<partition>:iam::<account>:role/aws-service-role/<service
/// principal>/<role name>`.
///
/// IAM files a service-linked role under the service principal of the service it
/// is linked to, which is this service's own [`EKS_SERVICE_PRINCIPAL`]. IAM is
/// global, which is what the empty region renders, and the account is the one
/// this emulator serves — the same account every ARN it mints carries.
pub fn eks_service_linked_role_arn() -> String {
    ::engine::emulator_arn(
        "iam",
        "",
        &format!("role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/{EKS_SERVICE_LINKED_ROLE_NAME}"),
    )
}

/// The access entry Amazon EKS provisions for its own service-linked role on a
/// cluster it manages, as of `now`.
///
/// `None` only when that ARN is not an IAM principal an access entry can be filed
/// under ([`parse_iam_principal_arn`]), which the published form above is.
///
/// Everything the entry reports is computed here and stored, exactly as
/// `CreateAccessEntry` stores what it wrote: the type is `STANDARD` (the type of
/// every principal that is not a node), the `username` is the one this service
/// derives for a role principal ([`default_username`]), and the ARN and the two
/// instants are the server-generated parts. The entry carries no Kubernetes group
/// and no associated access policy: EKS's own authorization on the cluster is not
/// something this listing grants, and reporting a grant nothing confers would be
/// inventing one.
pub fn eks_service_linked_role_access_entry(
    region: &str,
    cluster_name: &str,
    now: SystemTime,
) -> Option<AccessEntryRecord> {
    let principal_arn = eks_service_linked_role_arn();
    let principal = parse_iam_principal_arn(&principal_arn)?;
    Some(AccessEntryRecord {
        cluster_name: cluster_name.to_string(),
        arn: access_entry_arn(region, cluster_name, &principal, &principal_arn),
        created_at: now,
        // The create that provisioned the cluster is this entry's last change.
        modified_at: now,
        kubernetes_groups: Vec::new(),
        username: default_username(ACCESS_ENTRY_TYPE_STANDARD, &principal_arn),
        entry_type: ACCESS_ENTRY_TYPE_STANDARD.to_string(),
        tags: BTreeMap::new(),
        // Amazon EKS provisioned this entry; no `CreateAccessEntry` of a caller's
        // carried an idempotency token for it.
        client_request_token: None,
        associated_policies: BTreeMap::new(),
        principal_arn,
    })
}
