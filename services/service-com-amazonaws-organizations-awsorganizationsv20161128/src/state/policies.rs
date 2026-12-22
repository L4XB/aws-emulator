// SPDX-License-Identifier: CC0-1.0

//! SCP and RCP records on the local organization. Listing is always direct.
//! Attached policy documents do not confer permissions on service requests.

use super::{
    page_of, ComAmazonawsOrganizationsAwsorganizationsv20161128State as Store, Page,
    PolicyTypeRecord, POLICY_TYPE_SERVICE_CONTROL_POLICY, POLICY_TYPE_STATUS_ENABLED,
};
use crate::ops::types::{Policy, PolicySummary, PolicyTargetSummary};
use std::collections::BTreeSet;

pub(crate) const SCP: &str = POLICY_TYPE_SERVICE_CONTROL_POLICY;
pub(crate) const RCP: &str = "RESOURCE_CONTROL_POLICY";

#[derive(Debug)]
pub(crate) struct Record {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub content: String,
    pub managed: bool,
    // Managed defaults cover new nodes automatically. For them this set
    // stores explicit removals, for customer policies it stores additions.
    pub overrides: BTreeSet<String>,
}

impl Record {
    pub fn attached(&self, target: &str) -> bool {
        self.managed != self.overrides.contains(target)
    }

    pub fn summary(&self) -> PolicySummary {
        PolicySummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: Some(self.description.clone()),
            r#type: Some(self.kind.clone()),
            aws_managed: self.managed,
        }
    }

    pub fn model(&self) -> Policy {
        Policy {
            policy_summary: Some(self.summary()),
            content: Some(self.content.clone()),
        }
    }
}

impl Store {
    pub(crate) fn add_managed_default(&mut self, kind: &str) {
        let (name, description, statement) = match kind {
            SCP => (
                "FullAWSAccess",
                "Allows access to every operation",
                serde_json::json!({
                    "Effect":"Allow","Action":"*","Resource":"*"
                }),
            ),
            RCP => (
                "RCPFullAWSAccess",
                "Allows access to every resource",
                serde_json::json!({
                    "Effect":"Allow","Action":"*","Principal":"*","Resource":"*"
                }),
            ),
            _ => return,
        };
        let id = format!("p-{name}");
        let content =
            serde_json::json!({"Version":"2012-10-17","Statement":[statement]}).to_string();
        self.policy_records
            .entry(id.clone())
            .or_insert_with(|| Record {
                arn: format!(
                    "arn:aws:organizations::aws:policy/{}/{id}",
                    kind.to_ascii_lowercase()
                ),
                id,
                name: name.into(),
                description: description.into(),
                kind: kind.into(),
                content,
                managed: true,
                overrides: BTreeSet::new(),
            });
    }

    pub(crate) fn forget_policy_target(&mut self, id: &str) {
        for policy in self.policy_records.values_mut() {
            policy.overrides.remove(id);
        }
    }

    pub(crate) fn type_enabled(&self, kind: &str) -> bool {
        self.root().is_some_and(|root| {
            root.policy_types.iter().any(|entry| {
                entry.policy_type == kind && entry.status == POLICY_TYPE_STATUS_ENABLED
            })
        })
    }

    pub(crate) fn enable_type(&mut self, kind: String) {
        self.add_managed_default(&kind);
        let entry = PolicyTypeRecord {
            policy_type: kind,
            status: POLICY_TYPE_STATUS_ENABLED.into(),
        };
        if let Some(org) = &mut self.organization {
            org.available_policy_types.push(entry.clone());
        }
        if let Some(root) = self.roots.first_mut() {
            root.policy_types.push(entry);
        }
    }

    pub(crate) fn policy_target(&self, id: &str) -> Option<PolicyTargetSummary> {
        let (arn, name, kind) = if let Some(r) = self.root().filter(|r| r.id == id) {
            (&r.arn, &r.name, "ROOT")
        } else if let Some(ou) = self.organizational_units.get(id) {
            (&ou.arn, &ou.name, super::CHILD_TYPE_ORGANIZATIONAL_UNIT)
        } else {
            let a = self.accounts.get(id)?;
            (&a.arn, &a.name, super::CHILD_TYPE_ACCOUNT)
        };
        Some(PolicyTargetSummary {
            target_id: Some(id.to_string()),
            arn: Some(arn.clone()),
            name: Some(name.clone()),
            r#type: Some(kind.into()),
        })
    }

    pub(crate) fn direct_targets(&self, policy: &Record) -> Vec<String> {
        let mut ids: Vec<_> = self
            .roots
            .iter()
            .map(|r| &r.id)
            .chain(self.organizational_units.keys())
            .chain(self.accounts.keys())
            .filter(|id| policy.attached(id))
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    pub(crate) fn matching_ids(&self, kind: &str, target: Option<&str>) -> Vec<String> {
        self.policy_records
            .values()
            .filter(|p| p.kind == kind && target.is_none_or(|t| p.attached(t)))
            .map(|p| p.id.clone())
            .collect()
    }
}

// Bind pagination to the operation, filter and target using the service's
// standard cursor codec. A page belonging to another OU cannot be reused.
pub(crate) fn page(
    scope: &str,
    ids: &[String],
    token: Option<&str>,
    max: Option<i32>,
) -> Option<Page> {
    let keys: Vec<_> = ids.iter().map(|id| format!("{scope}/{id}")).collect();
    let mut page = page_of(&keys, token, max)?;
    for item in &mut page.ids {
        *item = item.strip_prefix(scope)?.strip_prefix('/')?.to_owned();
    }
    Some(page)
}

fn strings(value: &serde_json::Value) -> bool {
    if let Some(text) = value.as_str() {
        return !text.is_empty();
    }
    value.as_array().is_some_and(|items| {
        !items.is_empty()
            && items
                .iter()
                .all(|v| v.as_str().is_some_and(|text| !text.is_empty()))
    })
}

// Structural validation for the supported policy families only. The caller
// must evaluate conditions separately, not infer their effect from admission.
pub(crate) fn document(kind: &str, text: &str) -> bool {
    use serde_json::Value;
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if !matches!(
        value.get("Version").and_then(Value::as_str),
        Some("2012-10-17" | "2008-10-17")
    ) {
        return false;
    }
    let rules = &value["Statement"];
    let rows = rules
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(rules));
    !rows.is_empty()
        && rows.iter().all(|s| {
            let Some(members) = s.as_object() else {
                return false;
            };
            let pair = |key: &str, alternative: &str| {
                (members.contains_key(key) != members.contains_key(alternative))
                    && (strings(&s[key]) || strings(&s[alternative]))
            };
            if !pair("Action", "NotAction")
                || !pair("Resource", "NotResource")
                || members.get("Condition").is_some_and(|v| !v.is_object())
                || members.contains_key("NotPrincipal")
            {
                return false;
            }
            match kind {
                SCP => {
                    !members.contains_key("Principal")
                        && matches!(s["Effect"].as_str(), Some("Allow" | "Deny"))
                }
                RCP => {
                    s["Principal"] == "*"
                        && s["Effect"] == "Deny"
                        && !members.contains_key("NotAction")
                }
                _ => false,
            }
        })
}

pub(crate) fn missing() -> crate::ops::types::PolicyNotFoundException {
    crate::ops::types::PolicyNotFoundException {
        message: Some("The policy does not exist.".into()),
    }
}

pub(crate) fn no_target() -> crate::ops::types::TargetNotFoundException {
    crate::ops::types::TargetNotFoundException {
        message: Some("The specified target does not exist.".into()),
    }
}

pub(crate) fn invalid(reason: &str, message: &str) -> crate::ops::types::InvalidInputException {
    crate::ops::types::InvalidInputException {
        message: Some(message.into()),
        reason: Some(reason.into()),
    }
}

pub(crate) fn cursor_error() -> crate::ops::types::InvalidInputException {
    invalid(
        "INVALID_PAGINATION_TOKEN",
        super::INVALID_NEXT_TOKEN_MESSAGE,
    )
}

pub(crate) fn limit(reason: &str) -> crate::ops::types::ConstraintViolationException {
    crate::ops::types::ConstraintViolationException {
        message: Some("Policy quota exceeded.".into()),
        reason: Some(reason.into()),
    }
}

pub(crate) fn duplicate() -> crate::ops::types::DuplicatePolicyException {
    crate::ops::types::DuplicatePolicyException {
        message: Some("A policy with the same name already exists.".into()),
    }
}

pub(crate) fn malformed() -> crate::ops::types::MalformedPolicyDocumentException {
    crate::ops::types::MalformedPolicyDocumentException {
        message: Some("Invalid policy document.".into()),
    }
}

pub(crate) fn immutable() -> crate::ops::types::InvalidInputException {
    invalid(
        "IMMUTABLE_POLICY",
        "AWS managed policies cannot be changed.",
    )
}
