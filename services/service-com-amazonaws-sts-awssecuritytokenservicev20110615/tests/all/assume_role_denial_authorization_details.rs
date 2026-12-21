// SPDX-License-Identifier: CC0-1.0

//! What an `AssumeRole` this service will not perform SAYS: the refusal sentence, and — for one
//! class of refusal — the pointer at the detail of the decision that refused it.
//!
//! RULE: an assume refused on the policies in force is answered with HTTP 403 `AccessDenied`
//! whose message opens with the one sentence naming the principal that signed, the action it
//! asked to perform and the ARN the request addressed. That sentence CLOSES the message, unless
//! a statement in force was ABOUT this very call and the call was refused anyway — the
//! caller's own identity-based documents state an `Allow` SPELLING the action asked for, or the
//! role's trust policy grants this very call to this very caller and a `Condition` on that
//! grant did not hold for what the request carried. Such a refusal says the decision a second
//! time, in the pointer at its authorization detail — the console address of the record and the
//! API to read it from, both naming the same authorization id, minted for that one refused
//! request — because the sentence alone does not say what withheld a call something in force
//! was about. Where no readable statement was about the call — a trust policy naming another
//! principal or another action with nothing on the caller spelling it, an explicit `Deny`, a
//! role ARN the account holds nothing for — there is no such detail to point at and the message
//! stops at the sentence.
//!
//! The rows differ along what the rule generalises over: WHICH condition key the trust policy's
//! grant was narrowed by (the global multi-factor key, the external id, the session name, the
//! calling principal's ARN, a tag the mint would set), WHICH operator wrote the clause (an
//! equality, a pattern, a boolean), WHICH action the refusal is about (the assume itself and
//! the separate grant of carrying session tags), WHAT the caller's own documents say about the
//! action (an `Allow` spelling it, one reaching it through a namespace wildcard, none at all),
//! WHICH credential signed the refused request (an IAM user's own long-term key, a session of a
//! role), and — for the rows that state their sentence alone — WHY nothing in force was about
//! the call (a service principal in the trust policy, another principal of the account, another
//! action only, an explicit `Deny` beside an unconditioned `Allow`, an ARN the account holds
//! nothing for).
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: every
//! role and its trust policy are written through IAM's own operations, so each decision reads
//! what those calls stored.

use std::collections::BTreeSet;

use super::sts_sessions::{
    call, denial_pointing_at_its_detail, denial_sentence_alone, element, emulator_account,
    emulator_with_iam, member, LONG_TERM_KEY,
};

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORDETAILS1";

/// The service the service-linked role of one row is linked to, and the suffix its name
/// carries: a custom suffix "is combined with the service-provided prefix to form the complete
/// role name" (`CreateServiceLinkedRoleRequest$CustomSuffix`).
const LINKED_SERVICE: &str = "autoscaling.amazonaws.com";
const LINKED_SUFFIX: &str = "emulatorprobe";

/// The roles the session-signed rows assume FROM, and the session name they assume them under:
/// one whose own inline policy SPELLS the assume, one whose policy reaches it through a
/// namespace wildcard, and one carrying no identity-based document at all.
const GRANTED_CALLER_ROLE: &str = "AssumeDetailGrantedCaller";
const WILDCARD_CALLER_ROLE: &str = "AssumeDetailWildcardCaller";
const CALLER_ROLE: &str = "AssumeDetailCaller";
const CALLER_SESSION: &str = "detail-probe";

/// The inline policy the two granted caller roles carry: one SPELLING the assume, one reaching
/// it through a wildcard over this service's namespace.
const SPELLED_ASSUME_GRANT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeRole","Resource":"*"}]}"#;
const WILDCARD_ASSUME_GRANT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:*","Resource":"*"}]}"#;

/// The session name every refused assume of the table carries, which one row's clause tests.
const SESSION_NAME: &str = "chained";

/// The external id one row's clause demands, and the one its request carries instead.
const DEMANDED_EXTERNAL_ID: &str = "shared-secret-1";
const PRESENTED_EXTERNAL_ID: &str = "shared-secret-2";

/// The session tag one row's request sets, and the value the grant of carrying it demands.
const TAG_KEY: &str = "team";
const PRESENTED_TAG_VALUE: &str = "research";
const DEMANDED_TAG_VALUE: &str = "platform";

/// The two actions a trust policy grants beside each other here: "an administrator must grant
/// you the permissions necessary to pass session tags" (`AssumeRole`), so carrying tags is its
/// own grant and its own refusal.
const ASSUME: &str = "sts:AssumeRole";
const TAG_SESSION: &str = "sts:TagSession";

/// One IAM awsQuery call as the account, which must succeed.
async fn iam_fixture(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    super::sts_sessions::iam_fixture(router, ACCOUNT_KEY, case, action, params).await
}

/// One trust-policy statement: `actions` granted or denied to the principal `principal` — the
/// JSON object the `Principal` element carries, so a row can name an AWS principal or a service
/// one — under `condition` where a row writes one.
fn statement(effect: &str, principal: &str, actions: &[&str], condition: Option<&str>) -> String {
    let actions = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    let condition = condition
        .map(|clause| format!(",\"Condition\":{clause}"))
        .unwrap_or_default();
    format!(
        "{{\"Effect\":\"{effect}\",\"Principal\":{principal},\"Action\":[{actions}]{condition}}}"
    )
}

/// A trust policy holding `statements`.
fn document(statements: &[String]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// One `AssumeRole` of `role_arn`, signed with `access_key_id` and carrying `extra` beside the
/// role and the session name.
async fn assume(
    router: &smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    role_arn: &str,
    extra: &[(&'static str, String)],
) -> (u16, String) {
    let mut params = vec![
        ("RoleArn", role_arn.to_string()),
        ("RoleSessionName", SESSION_NAME.to_string()),
    ];
    params.extend(extra.iter().cloned());
    call(router, access_key_id, "AssumeRole", &params).await
}

/// Which credential signs a row's refused assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signer {
    /// An IAM user's own long-term access key — the account's published credential, which no
    /// identity-based document bounds, so nothing in force on it is about any call.
    LongTermKey,
    /// A session of a role whose own inline policy SPELLS `sts:AssumeRole`.
    GrantedRoleSession,
    /// A session of a role whose inline policy reaches the assume through a wildcard over this
    /// service's namespace, spelling no action of it.
    WildcardRoleSession,
    /// A session of a role carrying no identity-based document at all.
    RoleSession,
}

/// What a row expects of its assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The documents in force admit it, so a session is minted.
    Minted,
    /// Refused, naming `action`, with the message CLOSING at the pointer at the detail of the
    /// decision: a statement granted this very call and a `Condition` on it withheld it.
    PointsAtItsDetail(&'static str),
    /// Refused, naming `action`, with the message stopping at the sentence: no readable grant
    /// of the call stood behind the decision.
    SentenceAlone(&'static str),
}

/// One row: the trust policy the role carries, what the assume carries, who signs it and what
/// it answers.
struct Row {
    case: &'static str,
    /// The role's trust policy, or `None` for a row that assumes an ARN the account holds
    /// nothing for.
    trust: Option<String>,
    extra: Vec<(&'static str, String)>,
    signer: Signer,
    expect: Expect,
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_refused_assume_points_at_its_detail_only_where_a_condition_withheld_the_grant() {
    let (router, _engine) = emulator_with_iam();
    let setup = "the roles an assume of this account is decided on";
    let account = emulator_account();
    let root = format!("{{\"AWS\":\"arn:aws:iam::{account}:root\"}}");
    let absent_user = format!("arn:aws:iam::{account}:user/does-not-exist");

    // The service-linked role, whose trust admits only the service it is linked to: a document
    // IAM writes itself, which no row of the table states.
    let created = iam_fixture(
        &router,
        setup,
        "CreateServiceLinkedRole",
        &[
            ("AWSServiceName", LINKED_SERVICE.to_string()),
            ("CustomSuffix", LINKED_SUFFIX.to_string()),
        ],
    )
    .await;
    let service_linked_arn = member(setup, &created, "Arn");

    // A user of the account, so the row whose role trusts ANOTHER principal names one the
    // account holds.
    iam_fixture(
        &router,
        setup,
        "CreateUser",
        &[("UserName", "somebody-else".to_string())],
    )
    .await;

    // The CALLERS of the session-signed rows: three roles this account's own principals may
    // assume, telling apart what the caller's OWN documents say about the assume.
    let mut sessions = Vec::new();
    for (role_name, grant) in [
        (GRANTED_CALLER_ROLE, Some(SPELLED_ASSUME_GRANT)),
        (WILDCARD_CALLER_ROLE, Some(WILDCARD_ASSUME_GRANT)),
        (CALLER_ROLE, None),
    ] {
        let created = iam_fixture(
            &router,
            setup,
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    document(&[statement("Allow", &root, &[ASSUME], None)]),
                ),
            ],
        )
        .await;
        let caller_role_arn = member(setup, &created, "Arn");
        if let Some(grant) = grant {
            iam_fixture(
                &router,
                setup,
                "PutRolePolicy",
                &[
                    ("RoleName", role_name.to_string()),
                    ("PolicyName", "in-force".to_string()),
                    ("PolicyDocument", grant.to_string()),
                ],
            )
            .await;
        }
        let (status, body) = call(
            &router,
            LONG_TERM_KEY,
            "AssumeRole",
            &[
                ("RoleArn", caller_role_arn),
                ("RoleSessionName", CALLER_SESSION.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {setup:?}: assuming {role_name} must succeed, got {status}: {body}"
        );
        sessions.push((
            member(setup, &body, "AccessKeyId"),
            member(setup, &body, "Arn"),
        ));
    }
    let [granted_session, wildcard_session, plain_session] = <[(String, String); 3]>::try_from(
        sessions,
    )
    .expect("three caller sessions were minted");

    // The IAM user the account's own long-term key speaks for, read back from this emulator
    // rather than written down here: it is the principal those rows' refusals name, and the
    // value one clause is written over.
    let (status, identity) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let user_arn = member(setup, &identity, "Arn");

    let rows: Vec<Row> = vec![
        // The recorded case: the trust policy admits this caller to assume the role and
        // narrows that grant to a request backed by multi-factor authentication, which a
        // long-term key presenting no challenge is not.
        Row {
            case: "the assume gated on multi-factor authentication, which the key does not \
                   present",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[ASSUME],
                Some("{\"Bool\":{\"aws:MultiFactorAuthPresent\":\"true\"}}"),
            )])),
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The same shape over the external id, under an equality: the request carries a value,
        // and it is not the one the clause names.
        Row {
            case: "the assume gated on an external id the request contradicts",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[ASSUME],
                Some(&format!(
                    "{{\"StringEquals\":{{\"sts:ExternalId\":\"{DEMANDED_EXTERNAL_ID}\"}}}}"
                )),
            )])),
            extra: vec![("ExternalId", PRESENTED_EXTERNAL_ID.to_string())],
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // ... and over the session name, under a PATTERN, signed by a session of a role: the
        // class of the credential does not change which refusals carry the pointer.
        Row {
            case: "the assume gated on a session-name pattern a session's request does not match",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[ASSUME],
                Some("{\"StringLike\":{\"sts:RoleSessionName\":\"ops-*\"}}"),
            )])),
            extra: Vec::new(),
            signer: Signer::RoleSession,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // ... and over the ARN of the calling principal, naming a principal of this account
        // that is not the caller.
        Row {
            case: "the assume gated on a calling principal the session is not",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[ASSUME],
                Some(&format!(
                    "{{\"StringEquals\":{{\"aws:PrincipalArn\":\"{absent_user}\"}}}}"
                )),
            )])),
            extra: Vec::new(),
            signer: Signer::RoleSession,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The grant of CARRYING SESSION TAGS, narrowed to one tag value: the assume itself is
        // admitted and the refusal is the tag grant's, so the rule is about whichever action
        // the mint had to be allowed to perform.
        Row {
            case: "carrying a session tag gated on a value the request does not set",
            trust: Some(document(&[
                statement("Allow", &root, &[ASSUME], None),
                statement(
                    "Allow",
                    &root,
                    &[TAG_SESSION],
                    Some(&format!(
                        "{{\"StringEquals\":{{\"aws:RequestTag/{TAG_KEY}\":\
                         \"{DEMANDED_TAG_VALUE}\"}}}}"
                    )),
                ),
            ])),
            extra: vec![
                ("Tags.member.1.Key", TAG_KEY.to_string()),
                ("Tags.member.1.Value", PRESENTED_TAG_VALUE.to_string()),
            ],
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(TAG_SESSION),
        },
        // The recorded trust-MISMATCH class: the document admits a SERVICE principal, so no
        // statement of it is about this caller at all — and nothing in force on the caller
        // spells the assume either, so there is no decision detail to read.
        Row {
            case: "a trust policy admitting a service principal and not the caller",
            trust: Some(document(&[statement(
                "Allow",
                "{\"Service\":\"lambda.amazonaws.com\"}",
                &[ASSUME],
                None,
            )])),
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // The same document, assumed by a caller whose OWN inline policy spells the assume: the
        // caller was granted the call and the role's document refused it, which is the other
        // way a refusal has a detail worth reading.
        Row {
            case: "a service principal's role assumed by a caller whose own policy spells the \
                   assume",
            trust: Some(document(&[statement(
                "Allow",
                "{\"Service\":\"lambda.amazonaws.com\"}",
                &[ASSUME],
                None,
            )])),
            extra: Vec::new(),
            signer: Signer::GrantedRoleSession,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // ... and by a caller whose policy reaches the assume only through a wildcard over this
        // service's namespace: a grant about everything the holder may do is not one about this
        // call, so that refusal states its sentence alone.
        Row {
            case: "a service principal's role assumed by a caller granted the namespace by \
                   wildcard",
            trust: Some(document(&[statement(
                "Allow",
                "{\"Service\":\"lambda.amazonaws.com\"}",
                &[ASSUME],
                None,
            )])),
            extra: Vec::new(),
            signer: Signer::WildcardRoleSession,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // The same class with the principal naming another USER of this account, signed by a
        // session carrying no identity-based document: nothing in force is about the call.
        Row {
            case: "a trust policy admitting another principal of the account",
            trust: Some(document(&[statement(
                "Allow",
                &format!("{{\"AWS\":\"arn:aws:iam::{account}:user/somebody-else\"}}"),
                &[ASSUME],
                None,
            )])),
            extra: Vec::new(),
            signer: Signer::RoleSession,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // A document about ANOTHER ACTION only: it names the caller and grants nothing it
        // asked for.
        Row {
            case: "a trust policy listing only another action",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[TAG_SESSION],
                None,
            )])),
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // An explicit `Deny` beside an UNCONDITIONED `Allow`: the deny refuses the call on its
        // own, so no clause withheld a grant and the refusal states its sentence alone.
        Row {
            case: "an explicit deny beside an unconditioned allow",
            trust: Some(document(&[
                statement("Allow", &root, &[ASSUME], None),
                statement("Deny", &root, &[ASSUME], None),
            ])),
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // A role ARN the account holds nothing for: no document was read at all, and this
        // service does not disclose non-existence, so it is worded as the refusals above are.
        Row {
            case: "a role ARN the account holds nothing for",
            trust: None,
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // The positive control: the same gate, SATISFIED — the request carries the external id
        // the clause names, so the assume is served and nothing is filed for it.
        Row {
            case: "the assume gated on an external id the request carries",
            trust: Some(document(&[statement(
                "Allow",
                &root,
                &[ASSUME],
                Some(&format!(
                    "{{\"StringEquals\":{{\"sts:ExternalId\":\"{DEMANDED_EXTERNAL_ID}\"}}}}"
                )),
            )])),
            extra: vec![("ExternalId", DEMANDED_EXTERNAL_ID.to_string())],
            signer: Signer::LongTermKey,
            expect: Expect::Minted,
        },
    ];

    // Every authorization id the table was handed, so no two refusals share a record.
    let mut minted: Vec<String> = Vec::new();

    // The service-linked role is its own row: IAM writes its trust policy, so it is driven
    // beside the table rather than inside it.
    let service_linked = (
        "a service-linked role, whose trust admits only the service it is linked to",
        service_linked_arn,
    );

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            trust,
            extra,
            signer,
            expect,
        } = row;
        let role_name = format!("AssumeDetail{index}");
        let role_arn = match &trust {
            Some(trust) => {
                let created = iam_fixture(
                    &router,
                    case,
                    "CreateRole",
                    &[
                        ("RoleName", role_name.clone()),
                        ("AssumeRolePolicyDocument", trust.clone()),
                    ],
                )
                .await;
                member(case, &created, "Arn")
            }
            None => format!("arn:aws:iam::{account}:role/{role_name}"),
        };
        let (signing_key, principal) = match signer {
            Signer::LongTermKey => (LONG_TERM_KEY, user_arn.as_str()),
            Signer::GrantedRoleSession => {
                (granted_session.0.as_str(), granted_session.1.as_str())
            }
            Signer::WildcardRoleSession => {
                (wildcard_session.0.as_str(), wildcard_session.1.as_str())
            }
            Signer::RoleSession => (plain_session.0.as_str(), plain_session.1.as_str()),
        };

        let (status, body) = assume(&router, signing_key, &role_arn, &extra).await;
        let Some(action) = refused_action(expect) else {
            assert_eq!(
                status, 200,
                "case {case:?}: the satisfied gate must admit the assume, got {status}: {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_some(),
                "case {case:?}: an admitted assume must mint a credential, got {body}"
            );
            continue;
        };
        assert_eq!(
            status, 403,
            "case {case:?}: the assume must be refused, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        let message = member(case, &body, "Message");
        let head = format!(
            "User: {principal} is not authorized to perform: {action} on resource: {role_arn}"
        );
        let expected = match expect {
            Expect::PointsAtItsDetail(_) => denial_pointing_at_its_detail(case, &head, &message),
            _ => denial_sentence_alone(&head, &message),
        };
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to name the principal, the action and the role, \
             and to point at the detail of its decision only where a condition withheld the \
             grant, got {message:?}"
        );
        if let Expect::PointsAtItsDetail(_) = expect {
            minted.push(
                message
                    .rsplit("authorization id: ")
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused assume must mint nothing, got {body}"
        );
    }

    // The role IAM itself wrote the trust policy of: it admits the service the role is linked
    // to and nothing else. Assumed by a session whose role's own policy SPELLS the assume, the
    // refusal points at the detail of that decision — the caller was granted the call and the
    // role's own document refused it; assumed with the account's own long-term key, which no
    // identity-based document bounds, nothing in force is about the call and the same refusal
    // states its sentence alone.
    let (case, role_arn) = service_linked;
    for (signer, signing_key, principal, points_at_its_detail) in [
        (
            "a caller whose own policy spells the assume",
            granted_session.0.as_str(),
            granted_session.1.as_str(),
            true,
        ),
        (
            "the account's own long-term key",
            LONG_TERM_KEY,
            user_arn.as_str(),
            false,
        ),
    ] {
        let case = &format!("{case}, assumed by {signer}");
        let (status, body) = assume(&router, signing_key, &role_arn, &[]).await;
        assert_eq!(
            status, 403,
            "case {case:?}: the assume must be refused, got {status}: {body}"
        );
        let message = member(case, &body, "Message");
        let head = format!(
            "User: {principal} is not authorized to perform: {ASSUME} on resource: {role_arn}"
        );
        let expected = if points_at_its_detail {
            minted.push(
                message
                    .rsplit("authorization id: ")
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            );
            denial_pointing_at_its_detail(case, &head, &message)
        } else {
            denial_sentence_alone(&head, &message)
        };
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to point at the detail of its decision only \
             where a statement in force was about the call, got {message:?}"
        );
    }

    // Each refusal that pointed at a detail was pointed at a record of its OWN: the id is
    // minted per refused request, so no two of them name one record.
    assert!(
        minted.len() >= 2,
        "the table must refuse at least two requests on a condition, got {minted:?}"
    );
    let distinct: BTreeSet<&String> = minted.iter().collect();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "expected every refusal to be pointed at its own authorization id, got {minted:?}"
    );
}

/// The action a row's refusal names, or `None` for a row the documents in force admit.
fn refused_action(expect: Expect) -> Option<&'static str> {
    match expect {
        Expect::Minted => None,
        Expect::PointsAtItsDetail(action) | Expect::SentenceAlone(action) => Some(action),
    }
}
