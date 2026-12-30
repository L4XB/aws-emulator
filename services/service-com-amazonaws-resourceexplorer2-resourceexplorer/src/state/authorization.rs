// SPDX-License-Identifier: CC0-1.0

//! Identity policy checks for ordinary view reads and inventory queries.
//! https://docs.aws.amazon.com/service-authorization/latest/reference/list_resource-explorer-2.html
//! ListResources and Search check one action. The service supplies the operation
//! condition, so a filter-only workflow can be granted without free-text Search.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use service_common::iam_authorization::{identity_decision, Decision, Request};
use std::time::SystemTime;

pub(crate) struct Grants {
    account: bool,
    principals: Vec<String>,
    policies: Vec<String>,
    boundary: Option<String>,
    scope: sts::ScopingPolicies,
}

/// Resolve the request before acquiring Resource Explorer's lock. Never hold an
/// IAM or STS lock while consulting another owner. An expired session fails closed.
pub(crate) fn grants<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Option<Grants> {
    let key = engine::extract_akid(&ctx.parts().headers);
    let iam = iam::service_state(engine)?;
    let sts = sts::service_state(engine)?;
    let long_term = sts::long_term_identity(Some(&iam.lock()), &key);
    let caller = sts::resolve_request_caller(
        &mut sts.lock(),
        &key,
        SystemTime::now(),
        ctx.credential_store(),
        long_term,
    )
    .ok()?;
    let store = iam.lock();
    let principal = caller.identity_policies_arn();
    let account = caller.identity_is_account_credential();
    let policies = if account {
        Vec::new()
    } else {
        store.principal_policies(principal)?.documents
    };
    Some(Grants {
        account,
        principals: caller.trust_policy_principals(),
        policies,
        boundary: store.permissions_boundary_document(principal),
        scope: sts::session_scoping_documents(Some(&store), &caller.session_policies),
    })
}

pub(crate) fn allowed(grants: Option<&Grants>, operation: &str, resource: &str) -> bool {
    let Some(grants) = grants else { return false };
    let (action, context) = match operation {
        "Search" | "ListResources" => (
            "resource-explorer-2:Search",
            vec![(
                "resource-explorer-2:Operation".to_owned(),
                operation.to_owned(),
            )],
        ),
        "GetView" => ("resource-explorer-2:GetView", Vec::new()),
        "ListViews" => ("resource-explorer-2:ListViews", Vec::new()),
        _ => return false,
    };
    let request = Request::new(action, resource, &grants.principals)
        .with_context(&context)
        .with_complete_context();
    let permits = |docs: &[String]| identity_decision(docs, &request) == Decision::Allowed;
    (grants.account || permits(&grants.policies))
        && grants
            .boundary
            .as_ref()
            .is_none_or(|b| permits(std::slice::from_ref(b)))
        && grants.scope.decision(&request) == Decision::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(policy: &str) -> Grants {
        Grants {
            account: false,
            principals: Vec::new(),
            policies: vec![policy.to_owned()],
            boundary: None,
            scope: sts::session_scoping_documents(None, &sts::SessionPolicies::default()),
        }
    }

    #[test]
    fn search_action_respects_operation_and_resource() {
        let view = "arn:aws:resource-explorer-2:us-east-1:000000000000:view/one/id";
        let policy = r#"{"Statement":[{"Effect":"Allow","Action":"resource-explorer-2:Search",
          "Resource":"arn:aws:resource-explorer-2:us-east-1:000000000000:view/one/*",
          "Condition":{"StringEquals":{"resource-explorer-2:Operation":"ListResources"}}}]}"#;
        let mut g = subject(policy);
        assert!(allowed(Some(&g), "ListResources", view));
        assert!(!allowed(Some(&g), "Search", view));
        assert!(!allowed(
            Some(&g),
            "ListResources",
            &view.replace("/one/", "/other/")
        ));
        assert!(!allowed(Some(&g), "GetView", view));
        assert!(!allowed(Some(&g), "ListViews", "*"));
        g.boundary =
            Some(r#"{"Statement":[{"Effect":"Deny","Action":"*","Resource":"*"}]}"#.into());
        assert!(!allowed(Some(&g), "ListResources", view));
        assert!(!allowed(None, "ListResources", view));
    }

    #[test]
    fn operation_name_is_not_an_independent_grant() {
        let policy = r#"{"Statement":[{"Effect":"Allow","Action":"resource-explorer-2:ListResources","Resource":"*"}]}"#;
        assert!(!allowed(Some(&subject(policy)), "ListResources", "*"));
        let g = subject(&policy.replace("ListResources", "Search"));
        assert!(allowed(Some(&g), "ListResources", "*"));
        assert!(allowed(Some(&g), "Search", "*"));
    }
}
