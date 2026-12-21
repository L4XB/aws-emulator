// SPDX-License-Identifier: CC0-1.0

//! What an access point over a DIRECTORY bucket is, beside one over a general
//! purpose bucket.
//!
//! One model, two endpoints: "Creates an access point and associates it to a
//! specified bucket. For more information, see Managing access to shared
//! datasets with access points or Managing access to shared datasets in
//! directory buckets with access points" (`CreateAccessPoint`). The access point
//! itself is the same resource either way — this service's own
//! [`crate::state::AccessPointRecord`], created, reported and removed by the
//! same operations — and what the bucket's KIND decides is held here, in one
//! place, rather than branched on inside each handler:
//!
//! * the NAMESPACE the access point is named in. An S3 Express One Zone resource
//!   is named in the `s3express` namespace, not in `s3`
//!   ([`crate::state::S3_EXPRESS_ARN_NAMESPACE`], which is also the namespace
//!   `S3ResourceArn`'s own pattern admits beside `s3` for exactly these two
//!   resources), so the ARN reported for an access point over a directory bucket
//!   is `arn:<partition>:s3express:<region>:<account>:accesspoint/<name>` and its
//!   alias is the access point's own name — a directory bucket's access point is
//!   addressed by that name, so the service assigns no second identity for it,
//!   unlike the `<name>-<suffix>-s3alias` alias a general purpose access point
//!   carries ([`crate::state::access_point_alias`]);
//! * the SCOPE it may carry. "Scope is only supported for access points attached
//!   to directory buckets" (`CreateAccessPointRequest$Scope`), so a scope asked
//!   of an access point over a general purpose bucket is a request this service
//!   will not carry out ([`scope_unsupported`]);
//! * what a scope may CONTAIN. "You can specify any amount of prefixes, but the
//!   total length of characters of all prefixes must be less than 256 bytes in
//!   size" (`Scope$Prefixes`) — the one bound that documentation states, held
//!   against the whole scope before any of it is stored
//!   ([`scope_refusal`]).
//!
//! * the NAME a request may ADDRESS it by. A general purpose access point is
//!   reached at an alias host of its own, so its name is held to S3's rules for
//!   that host before the path is parsed at all
//!   ([`crate::state::addressable_access_point_name`]); an access point of a
//!   directory bucket carries no such alias — "a base name that you provide and
//!   suffix that includes the `ZoneID` … followed by `--xa-s3`"
//!   (`CreateAccessPointRequest$Name`) is its own, longer form — so on the SCOPE
//!   routes the name the path carries is RESOLVED against this service's state
//!   rather than held to a shape: whatever its text, it either names an access
//!   point the account owns or it names none ([`no_such_access_point`]).
//!
//! The refusal the SCOPE surface answers for an access point that is not there
//! lives here too ([`no_such_access_point`]): it names both identities the
//! request addressed the access point by, the account and the name.

use crate::ops::types::Scope;

/// The ARN of an access point, in the namespace the bucket it fronts publishes
/// its resources in: `s3express` for a directory bucket, this service's own `s3`
/// for a general purpose one.
///
/// The account segment comes from [`::emulator_server::emulator_arn`] either
/// way, the single source of truth for the canonical emulator account.
pub fn reported_arn(directory_bucket: bool, region: &str, name: &str) -> String {
    if directory_bucket {
        return ::emulator_server::emulator_arn(
            crate::state::S3_EXPRESS_ARN_NAMESPACE,
            region,
            &format!("accesspoint/{name}"),
        );
    }
    crate::state::access_point_arn(region, name)
}

/// The alias an access point reports: its own NAME for one over a directory
/// bucket, and the service-assigned `<name>-<suffix>-s3alias` form for one over
/// a general purpose bucket ([`crate::state::access_point_alias`]).
pub fn reported_alias(directory_bucket: bool, account_id: &str, name: &str) -> String {
    if directory_bucket {
        return name.to_string();
    }
    crate::state::access_point_alias(account_id, name)
}

/// The longest the prefixes of ONE scope may be, taken together: "the total
/// length of characters of all prefixes must be less than 256 bytes in size"
/// (`Scope$Prefixes`), so 256 bytes is one past the longest a scope may carry.
pub const MAX_SCOPE_PREFIX_BYTES: usize = 255;

/// The most API operations one scope may name: "you can include one or more API
/// operations as permissions" (`Scope$Permissions`), each one of the published
/// `ScopePermission` values
/// (`smithy_query(query="shape", shape="ScopePermission")`, which is what
/// [`crate::ops::types::SCOPE_PERMISSION_VALUES`] carries), so a list longer than
/// that set names no further operation.
pub fn max_scope_permissions() -> usize {
    crate::ops::types::SCOPE_PERMISSION_VALUES.len()
}

/// Why `scope` cannot be stored, or `None` when it can.
///
/// The bounds the scope's own documentation states: the total length of its
/// prefixes, measured over the WHOLE scope rather than over any one prefix — so
/// it is the same answer however the caller splits the prefixes up — and the
/// operations it may name, of which the published set is the whole supply. Held
/// before anything is written, so a refused scope leaves the access point
/// carrying the scope it already had, and so a caller cannot grow this process's
/// state by sending a longer scope.
pub fn scope_refusal<E>(scope: &Scope) -> Option<crate::scaffolded::Scaffolded<E>> {
    let prefix_bytes: usize = scope
        .prefixes
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|prefix| prefix.len())
        .sum();
    let permissions = scope.permissions.as_deref().unwrap_or_default().len();
    (prefix_bytes > MAX_SCOPE_PREFIX_BYTES || permissions > max_scope_permissions())
        .then(crate::state::request_invalid)
}

/// `InvalidRequest` (HTTP 400): a scope was asked of an access point that is not
/// attached to a directory bucket.
///
/// "Scope is only supported for access points attached to directory buckets"
/// (`CreateAccessPointRequest$Scope`), so there is no scope for this service to
/// store or to report. The message is this service's fixed sentence for a
/// request it will not carry out ([`crate::state::REQUEST_INVALID_MESSAGE`]),
/// naming neither the access point nor the bucket: the caller addressed one
/// access point and the answer is about that same one.
pub fn scope_unsupported<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::state::request_invalid()
}

/// `NoSuchAccessPoint` (HTTP 404), as the SCOPE surface answers it: no access
/// point of that name is owned by the account the request names.
///
/// The same code, status and fixed message as
/// [`crate::state::no_such_access_point`] — the message states the class and
/// names no access point — with both identities the request addressed the access
/// point by beside it: the account, which every operation of this service binds
/// from the `x-amz-account-id` header and the host prefix, and the name, which
/// the path carries. A client reads the offending identity out of those members
/// rather than out of the request it sent.
pub fn no_such_access_point<E>(
    account_id: &str,
    name: &str,
) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_failure_naming(
        crate::state::NO_SUCH_ACCESS_POINT_CODE,
        crate::state::NO_SUCH_ACCESS_POINT_STATUS,
        crate::state::NO_SUCH_ACCESS_POINT_MESSAGE,
        vec![
            crate::scaffolded::ErrorDetail::new(&super::ACCOUNT_ID_MEMBER, account_id),
            crate::scaffolded::ErrorDetail::new(&super::ACCESS_POINT_NAME_MEMBER, name),
        ],
    )
}

#[cfg(test)]
mod tests {
    //! The rules read off values. The crate's integration suite drives the same
    //! rules end to end over HTTP.

    use super::*;

    #[test]
    fn a_directory_bucket_access_point_is_named_in_the_s3_express_namespace() {
        let account = ::emulator_server::emulator_account_id();
        let cases = [
            (
                "a directory bucket's access point",
                true,
                format!("arn:aws:s3express:us-west-2:{account}:accesspoint/reports--usw2-az1--xa-s3"),
            ),
            (
                "a general purpose bucket's access point",
                false,
                format!("arn:aws:s3:us-west-2:{account}:accesspoint/reports--usw2-az1--xa-s3"),
            ),
        ];
        for (case, directory, expected) in cases {
            let arn = reported_arn(directory, "us-west-2", "reports--usw2-az1--xa-s3");
            assert_eq!(
                arn, expected,
                "case {case:?}: expected the ARN {expected:?}, got {arn:?}"
            );
        }
    }

    #[test]
    fn a_directory_bucket_access_point_is_its_own_alias() {
        let name = "reports--usw2-az1--xa-s3";
        let alias = reported_alias(true, "123456789012", name);
        assert_eq!(
            alias, name,
            "case \"a directory bucket's access point\": expected the alias to be the name, \
             got {alias:?}"
        );
        let assigned = reported_alias(false, "123456789012", "reports-ap");
        assert!(
            assigned.ends_with("-s3alias") && assigned != "reports-ap",
            "case \"a general purpose bucket's access point\": expected a service-assigned \
             alias, got {assigned:?}"
        );
    }

    #[test]
    fn a_scope_is_refused_only_past_the_published_total_prefix_length() {
        // (case, the prefixes, whether the scope is refused): the published
        // bound, one byte inside it, and one byte past it — counted over the
        // whole scope, so the split into prefixes cannot change the answer.
        let cases: [(&str, Vec<String>, bool); 5] = [
            ("no prefixes at all", vec![], false),
            (
                "one byte inside the bound",
                vec!["p".repeat(MAX_SCOPE_PREFIX_BYTES - 1)],
                false,
            ),
            ("at the bound", vec!["p".repeat(MAX_SCOPE_PREFIX_BYTES)], false),
            (
                "one byte past the bound",
                vec!["p".repeat(MAX_SCOPE_PREFIX_BYTES + 1)],
                true,
            ),
            (
                "past the bound across several prefixes",
                vec!["p".repeat(200), "q".repeat(56)],
                true,
            ),
        ];
        for (case, prefixes, refused) in cases {
            let scope = Scope {
                prefixes: Some(prefixes),
                permissions: None,
            };
            let answer = scope_refusal::<()>(&scope);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }
    }

    #[test]
    fn a_scope_names_no_more_operations_than_the_published_set_holds() {
        let published = crate::ops::types::SCOPE_PERMISSION_VALUES;
        // (case, how many entries the list carries, whether it is refused): the
        // whole published set, one short of it, and one entry past it.
        let cases: [(&str, usize, bool); 4] = [
            ("no permissions at all", 0, false),
            ("one short of the published set", published.len() - 1, false),
            ("the whole published set", published.len(), false),
            ("one entry past the published set", published.len() + 1, true),
        ];
        for (case, entries, refused) in cases {
            let permissions: Vec<String> = (0..entries)
                .map(|at| published[at % published.len()].to_string())
                .collect();
            let scope = Scope {
                prefixes: None,
                permissions: Some(permissions),
            };
            let answer = scope_refusal::<()>(&scope);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }
    }
}
