// SPDX-License-Identifier: CC0-1.0

//! A delivery to another local bucket requires a service grant for that exact key.

use super::{bucket_arn, object_arn};
use service_common::iam_authorization::{
    resource_outcome_prepared, Decision, PreparedDocument, Request,
};

pub(super) fn permitted(
    service: &str,
    policy: &str,
    source: &str,
    account: &str,
    target: &str,
    path: &str,
) -> bool {
    let principal = [service.to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), bucket_arn(source)),
        ("aws:SourceAccount".to_owned(), account.to_owned()),
        ("aws:SecureTransport".to_owned(), "true".to_owned()),
        ("aws:PrincipalIsAWSService".to_owned(), "true".to_owned()),
        ("aws:PrincipalServiceName".to_owned(), service.to_owned()),
    ];
    let published = context.each_ref().map(|(key, _)| key.as_str());
    let resource = object_arn(target, path);
    let result = resource_outcome_prepared(
        &PreparedDocument::read(policy),
        &Request::new("s3:PutObject", &resource, &principal)
            .with_context(&context)
            .with_published_keys(&published),
    );
    result.decision == Decision::Allowed && result.required_context_keys.is_empty()
}
