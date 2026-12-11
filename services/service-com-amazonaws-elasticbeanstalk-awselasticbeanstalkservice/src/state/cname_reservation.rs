// SPDX-License-Identifier: CC0-1.0

//! The CNAME reservation rule.
//!
//! A CNAME PREFIX is RESERVED by at most one live environment
//! ([`environment_holding_cname_prefix`]): the one whose own launch took it, from
//! that call onwards — which is why the launching call can answer with the address
//! the name it forms is served at, and what every later launch asking for the same
//! prefix is refused for and `CheckDNSAvailability` reports it as unavailable for.
//!
//! A reservation is RELEASED by the termination of the environment holding it, and
//! by a `SwapEnvironmentCNAMEs`: the swap exchanges the two environments' NAMES
//! without transferring either prefix's reservation, so afterwards both prefixes
//! are available again while each name goes on being served by the environment
//! that now carries it. WHICH environment answers at a name is therefore a
//! different question from who reserves its prefix
//! ([`environment_serving_cname_prefix`] against this one), and the two are kept
//! apart. A prefix that cannot be a host name label reserves nothing at all.
//!
//! All of it lives here, together, because `CheckDNSAvailability` reports on
//! exactly the claim `CreateEnvironment` enforces, and the two must not disagree.

use super::*;

/// Whether `prefix` can be the leftmost label of an environment CNAME at all.
///
/// A CNAME prefix is a host name label, so it carries the label syntax every
/// host name obeys (RFC 1123 2.1): ASCII letters, digits and hyphens only, and
/// no leading or trailing hyphen. The model's own `CreateEnvironment$
/// EnvironmentName` doc states the same rule for the value that becomes the
/// prefix when the caller supplies none — "The name can contain only letters,
/// numbers, and hyphens. It can't start or end with a hyphen." The 4..63 length
/// bound is the `DNSCnamePrefix` length trait, which the boundary validator
/// refuses a request's own prefix outside of and
/// [`stated_cname_prefix_refusal`] holds a prefix a manifest declared to, so it
/// is not re-checked here.
pub fn is_legal_cname_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && !prefix.starts_with('-')
        && !prefix.ends_with('-')
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The CNAME PREFIX a launch takes: the one the request supplied, and otherwise
/// the one generated for a launch that named none.
///
/// "If not specified, the CNAME is generated automatically by appending a random
/// alphanumeric string to the environment name"
/// (`CreateEnvironmentMessage$CNAMEPrefix`) — and the PREFIX such a launch ends up
/// holding is the environment's own NAME: that prefix is what a client reads back
/// out of the name the prefix forms and what `CheckDNSAvailability` then reports as
/// taken, so nothing of this service's own may be appended to it.
///
/// Two live environments cannot reserve one prefix
/// ([`environment_holding_cname_prefix`]), so a launch whose environment name is a
/// prefix another one already reserves takes it with its own id body appended
/// — the one case where the generated prefix is not the environment name alone.
///
/// A name the caller never chose as a prefix is held to the prefix SYNTAX where it
/// is used rather than here: the name the prefix forms carries it folded into one
/// DNS label (`::service_common::data_plane_addressing::dns_label`, which
/// [`fully_qualified_cname`] applies), and that label is what the store compares
/// and `CheckDNSAvailability` reports on, so a name no host label could carry still
/// names one prefix and one environment.
pub fn launch_cname_prefix(
    store: &ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    region: &str,
    environment_name: &str,
    environment_id: &str,
    supplied: Option<&str>,
) -> String {
    if let Some(supplied) = supplied {
        return supplied.to_string();
    }
    // Compared as the LABEL the name a prefix forms carries it as, which is what
    // the store holds a prefix as ([`fully_qualified_cname`] folds it).
    let label = ::service_common::data_plane_addressing::dns_label(environment_name);
    if environment_holding_cname_prefix(store, region, &label).is_none() {
        return environment_name.to_string();
    }
    format!(
        "{environment_name}-{}",
        environment_id.trim_start_matches(ENVIRONMENT_ID_PREFIX)
    )
}

/// The live environment in `store` that RESERVES the CNAME prefix `cname_prefix`
/// in `region` — the one whose own launch took it, which is both what a later
/// launch asking for that prefix is refused for and what `CheckDNSAvailability`
/// reports the prefix as unavailable for: two environments cannot reserve one
/// prefix.
///
/// The reservation is the environment's OWN prefix and not the name it happens to
/// be serving: a `SwapEnvironmentCNAMEs` exchanges two environments' names without
/// transferring either reservation, so after one neither prefix is reserved by
/// anybody — WHICH environment a name reaches is
/// [`environment_serving_cname_prefix`]. A terminated environment reserves
/// nothing either, so a prefix it held is free again.
///
/// The CNAME that environment PUBLISHES is the one to name in a refusal
/// ([`Environment::published_cname`]): the value every read of it reports, so
/// the name a caller is refused for is the name it reads back off the
/// environment holding it.
pub fn environment_holding_cname_prefix<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    region: &str,
    cname_prefix: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        if environment.is_terminated() {
            return false;
        }
        let Some(reserved) = environment.reserved_cname_prefix.as_deref() else {
            return false;
        };
        reserves(environment, region, reserved, cname_prefix)
    })
}

/// Whether `environment` reserves the prefix `cname_prefix` of `region` by holding
/// the reservation `reserved`: the same Region, and the same prefix compared the
/// way DNS compares a label — case-insensitively, and as the LABEL the name it
/// forms carries ([`fully_qualified_cname`] folds it), so `TAKEN-PREFIX` and a
/// value no label could carry each name the one prefix they form.
fn reserves(
    environment: &Environment,
    region: &str,
    reserved: &str,
    cname_prefix: &str,
) -> bool {
    use ::service_common::data_plane_addressing::dns_label;

    let region = ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION);
    ::service_common::arn::region_label(&environment.region)
        .unwrap_or(DEFAULT_REGION)
        .eq_ignore_ascii_case(region)
        && dns_label(reserved).eq_ignore_ascii_case(&dns_label(cname_prefix))
}

/// The live environment in `store` whose own NAME IS `cname` — the one answering
/// at that DNS name, whether it took the name at its own launch or in a swap. Two
/// environments do not carry one name. DNS names are case-insensitive, so the
/// comparison is too.
pub fn environment_serving_cname<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    cname: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated() && environment.cname.eq_ignore_ascii_case(cname)
    })
}

/// The live environment in `store` CARRYING the name the CNAME prefix
/// `cname_prefix` forms in `region` — the one a request to that name, or to the
/// address this emulator answers it at, is served by.
///
/// The PREFIX inside its Region is what identifies the name
/// ([`fully_qualified_cname`]): it is the first label and the Region is the
/// second, so this is the same question [`environment_serving_cname`] answers,
/// asked by a request rather than by a whole name. DELIBERATELY not the question
/// [`environment_holding_cname_prefix`] answers: a `SwapEnvironmentCNAMEs` moves
/// the name to the other environment and releases both reservations, so after one
/// the name is served by an environment that reserves nothing.
pub fn environment_serving_cname_prefix<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    region: &str,
    cname_prefix: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated() && addresses(&environment.cname, region, cname_prefix)
    })
}

/// The live environment in `store` the plane path that names an ENVIRONMENT
/// addresses ([`environment_own_plane_path`]), which names it by its
/// `EnvironmentId`.
///
/// DELIBERATELY not the question [`environment_serving_cname_prefix`] answers: a
/// `SwapEnvironmentCNAMEs` moves the NAMES between two environments and moves
/// neither environment, so after a swap the name is answered by the environment
/// that received it while each environment's own address goes on reaching its own
/// application. Keep the two predicates apart.
pub fn environment_at_own_address<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    region: &str,
    environment_id: &str,
) -> Option<&'store Environment> {
    store
        .environments
        .get(environment_id)
        .filter(|environment| {
            !environment.is_terminated()
                && ::service_common::arn::region_label(&environment.region)
                    .unwrap_or(DEFAULT_REGION)
                    .eq_ignore_ascii_case(
                        ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION),
                    )
        })
}

/// Whether the published address `cname` is the one the prefix `cname_prefix`
/// forms in `region`: the Region and the prefix it carries
/// ([`environment_address_parts`]), compared the way DNS compares names —
/// case-insensitively, since a CNAME prefix is a host name label and
/// `TAKEN-PREFIX` names the name `taken-prefix` names.
///
/// The Region is read through the same label grammar the address was built with,
/// so a request's Region and the stored name cannot disagree about which Region
/// the name sits in.
fn addresses(cname: &str, region: &str, cname_prefix: &str) -> bool {
    let region = ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION);
    environment_address_parts(cname).is_some_and(|(named_region, named_prefix)| {
        named_region.eq_ignore_ascii_case(region) && named_prefix.eq_ignore_ascii_case(cname_prefix)
    })
}

/// The live environment in `store` the load balancer `load_balancer` in `region`
/// fronts — the one a request naming that load balancer's host
/// ([`load_balancer_host`], the form Amazon Web Services publishes one in) is
/// served by, for a client that resolved such a name to this emulator.
///
/// An environment's own address, not a name: a `SwapEnvironmentCNAMEs` moves the
/// NAMES and moves neither environment, so a load balancer goes on reaching the
/// environment it fronts — the same question [`environment_at_own_address`]
/// answers for the plane path, asked by a host instead. The comparison is against
/// the published LABEL of the load balancer in the environment's own stored
/// inventory, so nothing but a load balancer this service provisioned answers
/// here.
pub fn environment_behind_load_balancer<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    region: &str,
    load_balancer: &str,
) -> Option<&'store Environment> {
    let region = ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION);
    store.environments.values().find(|environment| {
        !environment.is_terminated()
            && ::service_common::arn::region_label(&environment.region).unwrap_or(DEFAULT_REGION)
                .eq_ignore_ascii_case(region)
            && environment
                .resources
                .as_ref()
                .and_then(|resources| resources.load_balancer.as_deref())
                .is_some_and(|provisioned| {
                    ::service_common::data_plane_addressing::dns_label(provisioned)
                        .eq_ignore_ascii_case(load_balancer)
                })
    })
}
