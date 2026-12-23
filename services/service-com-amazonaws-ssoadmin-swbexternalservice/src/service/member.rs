// SPDX-License-Identifier: CC0-1.0

//! Opt-in delivery of customer-managed policy references to a separate embedded IAM store.
//! Supports one assigned member in us-east-1. No login, trust grant or user session is modeled.

use crate::state::{PermissionSetProvisioningRecord, PermissionSetRecord};
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use ::std::collections::{BTreeMap, BTreeSet};

type Store = ::engine::ServiceState<iam::ComAmazonawsIamAwsidentitymanagementv20100508State>;

/// The role's policy references are captured on acceptance, not read from a later set revision.
#[derive(Debug, Clone)]
pub struct Snapshot {
    name: String,
    refs: Vec<(String, String)>,
    supported: bool,
}

impl Snapshot {
    pub(crate) fn new(set: &PermissionSetRecord, region: &str) -> Self {
        Self {
            name: set.name.clone(),
            refs: set
                .customer_managed_policies
                .values()
                .map(|p| (p.path.clone(), p.name.clone()))
                .collect(),
            supported: region == "us-east-1"
                && set.managed_policies.is_empty()
                && set.inline_policy.is_none()
                && set.permissions_boundary.is_none()
                && matches!(set.session_duration.as_deref(), None | Some("PT1H")),
        }
    }
}

/// Binding to one member's IAM state. Only roles created by this binding can be reconciled.
pub struct Member {
    iam: Store,
    roles: BTreeMap<String, (String, String, BTreeSet<String>)>,
}

impl ::std::fmt::Debug for Member {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("Member")
            .field("roles", &self.roles.len())
            .finish_non_exhaustive()
    }
}

/// Enable before creating assignments. The two stores have separate inventories.
pub fn enable(center: &::engine::InMemoryEngine, account: &::engine::InMemoryEngine) -> bool {
    if ::std::ptr::eq(center, account) {
        return false;
    }
    let Some(state) = crate::state::service_state(center) else {
        return false;
    };
    let Some(iam) = iam::state::service_state(account) else {
        return false;
    };
    let mut store = state.lock();
    if store.member.is_some()
        || !store.account_assignments.is_empty()
        || !store.permission_set_provisionings.is_empty()
    {
        return false;
    }
    store.member = Some(Member {
        iam,
        roles: BTreeMap::new(),
    });
    true
}

impl Member {
    /// Resolve every reference before mutating IAM. A failed provision preserves the previous links.
    pub(crate) fn deliver(
        &mut self,
        record: &PermissionSetProvisioningRecord,
        assigned: bool,
    ) -> Result<(), &'static str> {
        let snapshot = record
            .member_snapshot
            .as_ref()
            .ok_or("Missing member snapshot")?;
        if !assigned
            || !snapshot.supported
            || record.accounts.len() != 1
            || !record.accounts.contains(::engine::emulator_account_id())
        {
            return Err("Unsupported or unassigned member target");
        }
        let mut store = self.iam.lock();
        let mut resolved = BTreeSet::new();
        for (path, name) in &snapshot.refs {
            let item = &store
                .policies
                .get(&iam::state::name_key(name))
                .ok_or("Missing member policy")?
                .policy;
            if item.path.as_deref() != Some(path.as_str())
                || !item
                    .policy_name
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(name))
            {
                return Err("Member policy path or name differs");
            }
            resolved.insert(item.arn.clone().ok_or("Missing member policy ARN")?);
        }
        if resolved.len() > iam::state::MAX_MANAGED_POLICIES_PER_ROLE {
            return Err("Member role policy quota exceeded");
        }
        let target = &record.permission_set_arn;
        let key = if let Some((key, id, prior)) = self.roles.get(target) {
            let role = store.roles.get(key).ok_or("Member role no longer exists")?;
            if role.role_id != *id {
                return Err("Replaced member role");
            }
            let current = store
                .role_attached_policies
                .get(key)
                .map(|p| p.iter().cloned().collect::<BTreeSet<_>>())
                .unwrap_or_default();
            if current != *prior {
                return Err("Unexpected changes to member role");
            }
            key.clone()
        } else {
            if store.roles.len() >= iam::state::MAX_ROLES_PER_ACCOUNT {
                return Err("Member role quota exceeded");
            }
            let suffix =
                crate::state::request_fingerprint(&[target.as_str(), record.request_id.as_str()]);
            let name = format!("AWSReservedSSO_{}_{:.16}", snapshot.name, suffix);
            let key = iam::state::name_key(&name);
            if store.roles.contains_key(&key) {
                return Err("Member role name in use");
            }
            let path = "/aws-reserved/sso.amazonaws.com/".to_string();
            let id = store.next_role_id();
            let role=iam::ops::types::Role{
                arn:iam::state::role_arn(&path,&name),role_id:id.clone(),role_name:name,path,
                create_date:record.created_date,description:None,role_last_used:None,tags:None,
                permissions_boundary:None,source_role_template:None,max_session_duration:Some(3600),
                max_signin_session_duration:None,
                assume_role_policy_document:Some(r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":"*","Action":"sts:AssumeRole"}]}"#.into()),
            };
            store.roles.insert(key.clone(), role);
            self.roles
                .insert(target.clone(), (key.clone(), id, BTreeSet::new()));
            key
        };
        let attached = store.role_attached_policies.entry(key).or_default();
        let obsolete = attached
            .iter()
            .filter(|arn| !resolved.contains(*arn))
            .cloned()
            .collect::<Vec<_>>();
        for arn in obsolete {
            attached.remove(&arn);
        }
        for arn in &resolved {
            attached.insert(arn.clone());
        }
        if let Some((_, _, prior)) = self.roles.get_mut(target) {
            *prior = resolved;
        }
        Ok(())
    }
}
