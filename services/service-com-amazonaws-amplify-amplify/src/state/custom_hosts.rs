// SPDX-License-Identifier: CC0-1.0

//! Serve explicit custom hosts only after ACM and Route 53 agree on their destination.
//! Queries use the current service records, never a cached successful verification.
//! No Amplify lock is held while looking at the certificate or DNS stores.

use super::{hosted_site_host, AmplifyDomain, HostedSiteAddress};
use service_com_amazonaws_acm_certificatemanager::state as acm;
use service_com_amazonaws_route53_awsdnsv20130401::state as dns;
use std::time::SystemTime;

fn hostname(prefix: &str, domain: &str) -> String {
    if prefix.is_empty() {
        hosted_site_host(domain)
    } else {
        hosted_site_host(&format!("{prefix}.{domain}"))
    }
}

fn published<Eng: Send + Sync + 'static>(engine: &Eng, name: &str, target: &str) -> bool {
    let Some(state) = dns::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    let owner = dns::canonical_dns_name(name);
    let Some(zone) = dns::service_record_publication::authoritative_public_zone(&store, &owner)
    else {
        return false;
    };
    let key = dns::RecordKey::of(&owner, "CNAME", None);
    let Some([answer]) = zone
        .records
        .get(&key)
        .and_then(|r| r.resource_records.as_deref())
    else {
        return false;
    };
    dns::canonical_dns_name(&answer.value) == dns::canonical_dns_name(target)
}

fn covered<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str, host: &str) -> bool {
    let Some(state) = acm::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    let now = SystemTime::now();
    store.certificates.get(arn).is_some_and(|cert| {
        cert.arn == arn
            && cert.status == "ISSUED"
            && cert.covers(host)
            && cert.not_before.is_some_and(|time| time <= now)
            && cert.not_after.is_some_and(|time| time > now)
    })
}

/// Resolve a snapshot. Mutating a projection keeps the clock state independent of DNS changes.
pub(crate) fn report<Eng: Send + Sync + 'static>(
    engine: &Eng,
    mut domain: AmplifyDomain,
) -> crate::ops::types::DomainAssociation {
    domain.settle();
    let mut row = domain.association;
    if row.domain_status != super::DOMAIN_STATUS_AWAITING_APP_CNAME {
        return row;
    }
    let Some(arn) = row
        .certificate
        .as_ref()
        .and_then(|c| c.custom_certificate_arn.as_deref())
        .filter(|s| s.starts_with("arn:aws:acm:us-east-1:"))
    else {
        return row;
    };
    for sub in &mut row.sub_domains {
        let settings = &sub.sub_domain_setting;
        let name = hostname(&settings.prefix, &row.domain_name);
        sub.verified = domain
            .hosting_targets
            .get(&settings.branch_name)
            .is_some_and(|target| covered(engine, arn, &name) && published(engine, &name, target));
    }
    if !row.sub_domains.is_empty() && row.sub_domains.iter().all(|s| s.verified) {
        row.domain_status = "AVAILABLE".to_owned();
    }
    row
}

/// Hand a unique explicit alias back to the existing branch serving path.
pub(crate) fn route<Eng: Send + Sync + 'static>(
    engine: &Eng,
    address: &HostedSiteAddress<'_>,
) -> Option<(String, String)> {
    let HostedSiteAddress::Host(host) = address else {
        return None;
    };
    let host = hosted_site_host(host);
    let state = super::service_state(engine)?;
    let (id, label, owner, index) = {
        let store = state.lock();
        let mut candidate = None;
        for (id, app) in &store.apps {
            for domain in app.domains.values() {
                let row = &domain.association;
                for (index, sub) in row.sub_domains.iter().enumerate() {
                    let settings = &sub.sub_domain_setting;
                    if hostname(&settings.prefix, &row.domain_name) != host {
                        continue;
                    }
                    if candidate.is_some() {
                        return None;
                    }
                    let branch = app.branches.get(&settings.branch_name)?;
                    let label = &branch.branch.display_name;
                    if domain.hosting_targets.get(&settings.branch_name)?
                        != &super::hosted_branch_host(label, &app.app.default_domain)
                        || app
                            .branches
                            .values()
                            .filter(|b| b.branch.display_name.eq_ignore_ascii_case(label))
                            .count()
                            != 1
                    {
                        return None;
                    }
                    candidate = Some((id.clone(), label.clone(), domain.clone(), index));
                }
            }
        }
        candidate?
    };
    let row = report(engine, owner);
    row.sub_domains.get(index)?.verified.then_some((id, label))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_aliases_include_the_full_domain_and_support_the_zone_apex() {
        assert_eq!(
            hostname("PORTAL", "Review.Example.ORG."),
            "portal.review.example.org"
        );
        assert_eq!(hostname("", "Review.Example.ORG."), "review.example.org");
        assert_ne!(
            hostname("pilot", "example.org"),
            hostname("pilot", "other.example.org")
        );
    }
}
