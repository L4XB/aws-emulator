Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 7db31c36e4f94fcf5f069032f9ee2bde3f94fc36

# The within-request host DNS hostname comparison hand-rolls the rule the crate single-homes in same_dns_name — and the comment above it claims otherwise

_Filed: 2026-12-08T15:44:57Z_
_Operation: CreateEnvironment | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7db31c36e4f94fcf5f069032f9ee2bde3f94fc36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::same_dns_name` is declared to be the single place this crate decides whether two DNS names are the same name, and `CreateEnvironment`'s own comment says BOTH halves of its host-hostname uniqueness rule go through it. Only one half does.

In `create_environment.rs` the store-side half asks `state.host_name_is_taken(host_name)`, which compares through `same_dns_name`. The within-request half immediately beside it instead hand-rolls the same case-insensitive DNS comparison inline, by lower-casing the caller's hostname into a `BTreeSet<String>` (`!named.insert(host_name.to_ascii_lowercase())`). So one rule — "two hostnames that differ only in case are one DNS hostname" — is implemented twice in this crate: once as `left.eq_ignore_ascii_case(right)` in the state module and once as a lower-cased-key set in this handler.

The two copies agree today (both are ASCII case folding over values the modelled `HostName` pattern `^([a-zA-Z0-9\-]*)$` admits), so there is no behavioural difference to report; the defect is that they can drift. Any change to what `same_dns_name` treats as one name — the comparison the crate's own doc says every site makes "whichever member carries them" — silently does not reach this fourth site, and the comment directly above the code would then be false. Folding the within-request half through `same_dns_name` (comparing each entry against the entries already seen) keeps every refusal identical: the first entry to carry a name keeps it, later entries draw the same `is used by another host of this request` clause at the same `hosts[i].hostName` member path, in the same order.

## Evidence

The rule, single-homed, in `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:813-837`:

    /// Whether two DNS names name the SAME thing: a domain name is case-insensitive, so two
    /// spellings that differ only in case are one name.
    ///
    /// The ONE comparison every site in this crate that decides whether two DNS names are
    /// the same name makes, whichever member carries them:
    ...
    /// * a host's DNS hostname, where it is matched against the hosts this service already
    ///   holds ([`...::host_name_is_taken`], [`StoredEnvironment::host`], [`StoredEnvironment::host_mut`]);
    ...
    pub fn same_dns_name(left: &str, right: &str) -> bool {
        left.eq_ignore_ascii_case(right)
    }

The handler's own claim, `src/ops/create_environment.rs:655-657`:

    // Both readings compare the name as a DNS name ([`crate::state::same_dns_name`]):
    // two entries whose hostnames differ only in case name one host, exactly as an
    // entry colliding with a stored host does.

The second reading, which does not call it, `src/ops/create_environment.rs:659-676`:

    let mut named: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    ...
        let clause = if state.host_name_is_taken(host_name) {          // <- goes through same_dns_name
            "is already used by a host of an Amazon EVS environment; host DNS \
             hostnames must be unique across environments"
        } else if !named.insert(host_name.to_ascii_lowercase()) {       // <- hand-rolled copy of the same rule
            "is used by another host of this request; host DNS hostnames must be \
             unique across environments"

and the store-side half it is supposed to match, `src/state.rs:3974-3981`:

    pub fn host_name_is_taken(&self, host_name: &str) -> bool {
        self.environments.values().any(|environment| {
            environment.is_live()
                && environment
                    .live_hosts()
                    .any(|host| same_dns_name(&host.host_name, host_name))

Test coverage that pins the behaviour a fix must not change: `tests/all/host_name_case.rs::a_create_may_not_name_two_hosts_whose_names_are_one_dns_hostname` (rows "the third entry repeats the first in upper case" -> `hosts[2].hostName`, "the last entry repeats the first in mixed case" -> `hosts[3].hostName`, "two disjoint pairs of entries differ only in case" -> `hosts[2].hostName, hosts[3].hostName`, "the first entry names a host another environment holds, in upper case" -> `hosts[0].hostName`), plus `tests/all/vcf_hostname_uniqueness.rs` and `tests/all/create_environment_validation.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs` at line 813 and read the doc of `same_dns_name`: it declares itself "The ONE comparison every site in this crate that decides whether two DNS names are the same name makes" and enumerates the sites, the host-hostname ones among them.
2. Open `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs` at line 655 and read the comment: "Both readings compare the name as a DNS name ([`crate::state::same_dns_name`])".
3. Read the code under that comment, lines 658-676: the store-side reading calls `state.host_name_is_taken(...)` (which uses `same_dns_name`), while the within-request reading instead folds case itself with `named.insert(host_name.to_ascii_lowercase())` — a second implementation of the same rule, and a site the state module's list does not cover.
4. Confirm the copies are only incidentally in agreement: changing `same_dns_name` (for example to normalise anything beyond ASCII case) leaves line 671 behaving as before, so two `hosts` entries the rest of the crate would call one name would be admitted by this create.
5. Confirm the responses under test are unaffected by folding line 671 through `same_dns_name`: `tests/all/host_name_case.rs::a_create_may_not_name_two_hosts_whose_names_are_one_dns_hostname` asserts the member paths and the clause, both of which an entry-against-earlier-entries comparison reproduces exactly.
