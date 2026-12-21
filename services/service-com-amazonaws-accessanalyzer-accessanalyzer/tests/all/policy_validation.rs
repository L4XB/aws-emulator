// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of `ValidatePolicy`, driven over the wire.
//!
//! Every case goes through the real router: an `http::Request` is dispatched to the
//! mounted service, so restJson1 routing, boundary constraint validation, the handler
//! and the response serialization all run exactly as they do in the emulator binary.
//!
//! The rule under test is that each finding is COMPUTED by a policy check over the
//! parsed policy document, and is located at the element the check is about. So the
//! tables below span the classes the checks generalise over — the policy type, the
//! element that is wrong, the JSON type it holds, the wildcard form, the statement
//! count, the page size — and the two recorded cases from the issue (a wildcard policy
//! that must be flagged with a security warning, and a malformed document that must be
//! reported as an ERROR finding rather than a request failure) are two rows among them.
//!
//! The span assertions are independent of the handler: the test recomputes line and
//! column from the reported character offset and compares, and slices the document
//! with the reported span to check the finding points at the element it names.
//!
//! The wire harness (`Emulator`, `Reply`) is the shared one in `tests/all/harness.rs`;
//! only the `ValidatePolicy`-shaped accessors are added here.

// The wire harness is shared by every suite in this target; see `tests/all/harness.rs`.
use crate::harness::{Emulator, Reply};
use serde_json::{json, Value};
use service_com_amazonaws_accessanalyzer_accessanalyzer::ops::validate_policy::{
    MAX_FINDINGS, MAX_POLICY_DOCUMENT_BYTES, MAX_STATEMENTS,
};

/// The `policyType` values, from the model's `PolicyType` enum
/// (`smithy_query(query="shape", shape="PolicyType")`).
const IDENTITY: &str = "IDENTITY_POLICY";
const RESOURCE: &str = "RESOURCE_POLICY";
const SERVICE_CONTROL: &str = "SERVICE_CONTROL_POLICY";
const RESOURCE_CONTROL: &str = "RESOURCE_CONTROL_POLICY";

/// The `ValidatePolicyFindingType` values, from the model's own enum
/// (`smithy_query(query="shape", shape="ValidatePolicyFindingType")`).
const ERROR: &str = "ERROR";
const SECURITY_WARNING: &str = "SECURITY_WARNING";
const SUGGESTION: &str = "SUGGESTION";
const WARNING: &str = "WARNING";

/// What the assertions read off a `ValidatePolicy` response, added to the shared
/// harness's [`Reply`] rather than copied beside it.
trait Findings {
    /// The findings the response carries.
    fn findings(&self) -> Vec<&Value>;
    /// Every reported `issueCode`, in the order they were reported.
    fn issue_codes(&self) -> Vec<String>;
    /// The first finding reported under `issue_code`.
    fn finding(&self, issue_code: &str) -> Option<&Value>;
    /// The continuation token, when the report did not fit on one page.
    fn next_token(&self) -> Option<String>;
}

impl Findings for Reply {
    fn findings(&self) -> Vec<&Value> {
        self.body
            .get("findings")
            .and_then(Value::as_array)
            .map(|findings| findings.iter().collect())
            .unwrap_or_default()
    }

    fn issue_codes(&self) -> Vec<String> {
        self.findings()
            .iter()
            .map(|finding| string(finding, "issueCode"))
            .collect()
    }

    fn finding(&self, issue_code: &str) -> Option<&Value> {
        self.findings()
            .into_iter()
            .find(|finding| string(finding, "issueCode") == issue_code)
    }

    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// A required string member of a JSON object, as the model declares every member of
/// `ValidatePolicyFinding` required.
fn string(value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{member} is a required member, but it is missing from {value}"))
        .to_string()
}

/// A required integer member.
fn integer(value: &Value, member: &str) -> i64 {
    value
        .get(member)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("{member} is a required member, but it is missing from {value}"))
}

/// `ValidatePolicy` for a document and a policy type.
async fn validate(emulator: &Emulator, document: &str, policy_type: &str) -> Reply {
    validate_with(
        emulator,
        json!({ "policyDocument": document, "policyType": policy_type }),
        "",
    )
    .await
}

/// `ValidatePolicy` with the request body and query string spelled out.
async fn validate_with(emulator: &Emulator, body: Value, query: &str) -> Reply {
    emulator
        .send("POST", &format!("/policy/validation{query}"), Some(body))
        .await
}

/// One row of the check table: a document, the policy type it is validated as, the
/// checks that must hit, and the checks that must not.
#[derive(Debug)]
struct Row {
    case: &'static str,
    policy_type: &'static str,
    document: &'static str,
    /// `(issueCode, findingType)` for every check that must report.
    expected: &'static [(&'static str, &'static str)],
    /// Issue codes that must NOT be reported for this document.
    forbidden: &'static [&'static str],
}

/// The class of documents the checks run over: one row per kind of defect, plus clean
/// policies of each policy type that must report nothing.
const ROWS: &[Row] = &[
    // --- security warnings: what a granting statement reaches ------------------
    Row {
        // The recorded wildcard case: an identity policy that allows every action on
        // every resource reaches `iam:PassRole` and `iam:CreateServiceLinkedRole`.
        case: "identity policy allowing * on *",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
        expected: &[
            ("PASS_ROLE_WITH_STAR_IN_RESOURCE", SECURITY_WARNING),
            ("CREATE_SLR_WITH_STAR_IN_RESOURCE", SECURITY_WARNING),
        ],
        forbidden: &["JSON_SYNTAX_ERROR", "MISSING_VERSION", "MISSING_RESOURCE"],
    },
    Row {
        case: "identity policy allowing iam:PassRole on *",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["iam:PassRole"],"Resource":["*"]}]}"#,
        expected: &[("PASS_ROLE_WITH_STAR_IN_RESOURCE", SECURITY_WARNING)],
        forbidden: &["CREATE_SLR_WITH_STAR_IN_RESOURCE"],
    },
    Row {
        case: "identity policy allowing iam:* on *",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:*","Resource":"*"}]}"#,
        expected: &[
            ("PASS_ROLE_WITH_STAR_IN_RESOURCE", SECURITY_WARNING),
            ("CREATE_SLR_WITH_STAR_IN_RESOURCE", SECURITY_WARNING),
        ],
        forbidden: &[],
    },
    Row {
        // A named role ARN is not the wildcard, so the same action is not flagged.
        case: "identity policy allowing iam:PassRole on one role",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:PassRole","Resource":"arn:aws:iam::123456789012:role/app"}]}"#,
        expected: &[],
        forbidden: &[
            "PASS_ROLE_WITH_STAR_IN_RESOURCE",
            "CREATE_SLR_WITH_STAR_IN_RESOURCE",
        ],
    },
    Row {
        // Only a grant can be overly permissive: the same wildcards under Deny are not.
        case: "identity policy denying * on *",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"*","Resource":"*"}]}"#,
        expected: &[],
        forbidden: &[
            "PASS_ROLE_WITH_STAR_IN_RESOURCE",
            "CREATE_SLR_WITH_STAR_IN_RESOURCE",
        ],
    },
    Row {
        case: "resource policy granting to a wildcard principal",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[("ALLOW_WITH_WILDCARD_PRINCIPAL", SECURITY_WARNING)],
        forbidden: &["MISSING_PRINCIPAL"],
    },
    Row {
        case: "resource policy granting to every account root",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::*:root"]},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[("ALLOW_WITH_WILDCARD_PRINCIPAL", SECURITY_WARNING)],
        forbidden: &[],
    },
    Row {
        // A condition narrows who the wildcard reaches, so the grant is not public.
        case: "resource policy with a wildcard principal and a condition",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*","Condition":{"StringEquals":{"aws:PrincipalOrgID":"o-abc123"}}}]}"#,
        expected: &[],
        forbidden: &["ALLOW_WITH_WILDCARD_PRINCIPAL"],
    },
    Row {
        case: "resource policy granting with NotPrincipal",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","NotPrincipal":{"AWS":"arn:aws:iam::123456789012:root"},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[("ALLOW_WITH_NOT_PRINCIPAL", SECURITY_WARNING)],
        forbidden: &["MISSING_PRINCIPAL"],
    },
    // --- the elements a statement must and must not name -----------------------
    Row {
        case: "identity policy naming no resource",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject"}]}"#,
        expected: &[("MISSING_RESOURCE", ERROR)],
        forbidden: &["MISSING_PRINCIPAL"],
    },
    Row {
        case: "resource policy naming no principal",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[("MISSING_PRINCIPAL", ERROR)],
        forbidden: &["MISSING_RESOURCE"],
    },
    Row {
        case: "resource control policy naming no principal",
        policy_type: RESOURCE_CONTROL,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"s3:*","Resource":"*"}]}"#,
        expected: &[("MISSING_PRINCIPAL", ERROR)],
        forbidden: &["MISSING_RESOURCE"],
    },
    Row {
        case: "identity policy naming a principal",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("UNSUPPORTED_ELEMENT_COMBINATION", ERROR)],
        forbidden: &["ALLOW_WITH_WILDCARD_PRINCIPAL"],
    },
    Row {
        case: "statement naming both Action and NotAction",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","NotAction":"s3:PutObject","Resource":"*"}]}"#,
        expected: &[("UNSUPPORTED_ELEMENT_COMBINATION", ERROR)],
        forbidden: &["MISSING_ACTION"],
    },
    Row {
        case: "statement with no Effect",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("MISSING_EFFECT", ERROR)],
        forbidden: &["INVALID_EFFECT"],
    },
    Row {
        case: "statement with an Effect IAM does not define",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Permit","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("INVALID_EFFECT", ERROR)],
        forbidden: &["MISSING_EFFECT"],
    },
    Row {
        case: "statement naming no action",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Resource":"*"}]}"#,
        expected: &[("MISSING_ACTION", ERROR)],
        forbidden: &["INVALID_ACTION"],
    },
    Row {
        case: "statement with an action that is not service:action",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"getobject","Resource":"*"}]}"#,
        expected: &[("INVALID_ACTION", ERROR)],
        forbidden: &["MISSING_ACTION"],
    },
    Row {
        case: "statement with a resource that is not an ARN",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"my-bucket"}]}"#,
        expected: &[("INVALID_ARN", ERROR)],
        forbidden: &["MISSING_RESOURCE"],
    },
    // --- the document's own grammar --------------------------------------------
    Row {
        case: "policy with no Version",
        policy_type: IDENTITY,
        document: r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("MISSING_VERSION", SUGGESTION)],
        forbidden: &["INVALID_VERSION"],
    },
    Row {
        case: "policy with a Version IAM does not define",
        policy_type: IDENTITY,
        document: r#"{"Version":"2020-01-01","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("INVALID_VERSION", ERROR)],
        forbidden: &["MISSING_VERSION"],
    },
    Row {
        case: "policy with the older Version IAM still defines",
        policy_type: IDENTITY,
        document: r#"{"Version":"2008-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[],
        forbidden: &["INVALID_VERSION", "MISSING_VERSION"],
    },
    Row {
        case: "policy with no Statement",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17"}"#,
        expected: &[("MISSING_STATEMENT", ERROR)],
        forbidden: &["MISSING_EFFECT"],
    },
    Row {
        case: "policy whose Statement array is empty",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[]}"#,
        expected: &[("MISSING_STATEMENT", ERROR)],
        forbidden: &["MISSING_EFFECT"],
    },
    Row {
        case: "policy with one statement object rather than an array",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}}"#,
        expected: &[],
        forbidden: &["DATA_TYPE_MISMATCH", "MISSING_STATEMENT"],
    },
    Row {
        case: "policy with a top-level element the grammar does not define",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statements":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[
            ("INVALID_POLICY_ELEMENT", ERROR),
            ("MISSING_STATEMENT", ERROR),
        ],
        forbidden: &[],
    },
    Row {
        case: "statement with an element the grammar does not define",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Conditions":{"StringEquals":{"aws:PrincipalOrgID":"o-abc123"}}}]}"#,
        expected: &[("INVALID_POLICY_ELEMENT", ERROR)],
        forbidden: &["EMPTY_OBJECT_CONDITION"],
    },
    Row {
        case: "two statements carrying the same Sid",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"Read","Effect":"Allow","Action":"s3:GetObject","Resource":"*"},{"Sid":"Read","Effect":"Allow","Action":"s3:ListBucket","Resource":"*"}]}"#,
        expected: &[("UNIQUE_SIDS_REQUIRED", ERROR)],
        forbidden: &["EMPTY_SID_VALUE"],
    },
    Row {
        case: "statement with an empty Sid",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        expected: &[("EMPTY_SID_VALUE", SUGGESTION)],
        forbidden: &["UNIQUE_SIDS_REQUIRED"],
    },
    Row {
        case: "statement with an empty Action array",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":[],"Resource":"*"}]}"#,
        expected: &[("EMPTY_ARRAY_ACTION", SUGGESTION)],
        forbidden: &["MISSING_ACTION"],
    },
    Row {
        case: "statement with an empty Resource array",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":[]}]}"#,
        expected: &[("EMPTY_ARRAY_RESOURCE", SUGGESTION)],
        forbidden: &["MISSING_RESOURCE"],
    },
    Row {
        case: "statement with an empty Principal object",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[("EMPTY_OBJECT_PRINCIPAL", SUGGESTION)],
        forbidden: &["MISSING_PRINCIPAL"],
    },
    Row {
        case: "statement with an empty Condition object",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{}}]}"#,
        expected: &[("EMPTY_OBJECT_CONDITION", SUGGESTION)],
        forbidden: &["DATA_TYPE_MISMATCH"],
    },
    Row {
        case: "statement with Null paired with IfExists",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"NullIfExists":{"aws:TokenIssueTime":"true"}}}]}"#,
        expected: &[("NULL_WITH_IF_EXISTS", ERROR)],
        forbidden: &["EMPTY_OBJECT_CONDITION"],
    },
    Row {
        // The set qualifier is a prefix on the operator name, so the same pairing is
        // reported however it is spelled.
        case: "statement with a set-qualified Null paired with IfExists",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"ForAnyValue:NullIfExists":{"aws:TokenIssueTime":"true"}}}]}"#,
        expected: &[("NULL_WITH_IF_EXISTS", ERROR)],
        forbidden: &["EMPTY_OBJECT_CONDITION"],
    },
    // --- JSON types where the grammar wants something else ----------------------
    Row {
        case: "statement whose Action is a number",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":5,"Resource":"*"}]}"#,
        expected: &[("DATA_TYPE_MISMATCH", ERROR)],
        forbidden: &["INVALID_ACTION"],
    },
    Row {
        case: "statement whose Action array holds a boolean",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["s3:GetObject",true],"Resource":"*"}]}"#,
        expected: &[("DATA_TYPE_MISMATCH", ERROR)],
        forbidden: &["MISSING_ACTION"],
    },
    Row {
        case: "policy whose Statement is a string",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":"allow everything"}"#,
        expected: &[("DATA_TYPE_MISMATCH", ERROR)],
        forbidden: &["MISSING_STATEMENT"],
    },
    Row {
        case: "policy document that is a JSON array",
        policy_type: IDENTITY,
        document: r#"[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]"#,
        expected: &[("DATA_TYPE_MISMATCH", ERROR)],
        forbidden: &["JSON_SYNTAX_ERROR"],
    },
    // --- clean policies, which must report nothing -------------------------------
    Row {
        case: "a clean identity policy",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"ReadOneBucket","Effect":"Allow","Action":["s3:GetObject","s3:ListBucket"],"Resource":["arn:aws:s3:::bucket","arn:aws:s3:::bucket/*"]}]}"#,
        expected: &[],
        forbidden: &[],
    },
    Row {
        case: "a clean resource policy",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::123456789012:root"},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#,
        expected: &[],
        forbidden: &[],
    },
    Row {
        case: "a clean service control policy",
        policy_type: SERVICE_CONTROL,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"ec2:RunInstances","Resource":"*"}]}"#,
        expected: &[],
        forbidden: &[],
    },
];

/// Every row of the check table reports the checks that hit and none that do not, and
/// every finding carries the members the model declares required.
#[tokio::test]
async fn every_check_reports_what_it_found() {
    let emulator = Emulator::new();
    for row in ROWS {
        let reply = validate(&emulator, row.document, row.policy_type).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: expected HTTP 200, got {} ({})",
            row.case,
            reply.status,
            reply.code()
        );
        let codes = reply.issue_codes();
        for (issue_code, finding_type) in row.expected {
            let finding = reply.finding(issue_code).unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a {issue_code} finding, got {codes:?}",
                    row.case
                )
            });
            assert_eq!(
                string(finding, "findingType"),
                *finding_type,
                "case {:?}: expected {issue_code} to be a {finding_type} finding, got {:?}",
                row.case,
                string(finding, "findingType")
            );
        }
        for issue_code in row.forbidden {
            assert!(
                reply.finding(issue_code).is_none(),
                "case {:?}: expected no {issue_code} finding, got {codes:?}",
                row.case
            );
        }
        if row.expected.is_empty() && row.forbidden.is_empty() {
            assert!(
                codes.is_empty(),
                "case {:?}: expected a clean policy to report nothing, got {codes:?}",
                row.case
            );
        }
        for finding in reply.findings() {
            let code = string(finding, "issueCode");
            assert!(
                !string(finding, "findingDetails").is_empty(),
                "case {:?}: {code} reported empty findingDetails",
                row.case
            );
            // The link is derived from the check: the reference page's anchor for it.
            let link = string(finding, "learnMoreLink");
            assert!(
                link.starts_with("https://docs.aws.amazon.com/")
                    && link.contains(&code.to_ascii_lowercase().replace('_', "-")),
                "case {:?}: {code} reported learnMoreLink {link:?}, which does not name the check",
                row.case
            );
            assert!(
                !finding
                    .get("locations")
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| panic!(
                        "case {:?}: {code} reported no locations",
                        row.case
                    ))
                    .is_empty(),
                "case {:?}: {code} reported an empty location list",
                row.case
            );
        }
    }
}

/// Documents that are not JSON at all, in each form the strict-JSON grammar refuses.
/// The recorded malformed case is the first row.
const MALFORMED: &[(&str, &str)] = &[
    ("truncated object", r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow""#),
    ("trailing comma", r#"{"Version":"2012-10-17","Statement":[],}"#),
    ("unquoted property name", r#"{Version:"2012-10-17"}"#),
    ("a comment", "// the policy\n{\"Version\":\"2012-10-17\"}"),
    ("single quotes", r#"{'Version':'2012-10-17'}"#),
    ("not JSON at all", "allow everything"),
    ("the empty document", ""),
];

/// A document that is not JSON is reported AS A FINDING — HTTP 200 with one ERROR
/// finding — not as a request failure, because the operation's answer is the list of
/// findings and "this is not JSON" is one of them.
#[tokio::test]
async fn a_malformed_document_is_reported_as_an_error_finding() {
    let emulator = Emulator::new();
    for (case, document) in MALFORMED {
        let reply = validate(&emulator, document, IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        let codes = reply.issue_codes();
        assert_eq!(
            codes,
            vec!["JSON_SYNTAX_ERROR".to_string()],
            "case {case:?}: expected exactly one JSON_SYNTAX_ERROR finding, got {codes:?}"
        );
        let finding = reply.finding("JSON_SYNTAX_ERROR").expect("the finding");
        assert_eq!(
            string(finding, "findingType"),
            ERROR,
            "case {case:?}: expected an ERROR finding, got {:?}",
            string(finding, "findingType")
        );
    }
}

/// The line and column of a character offset in `document`, computed independently of
/// the handler: line from 1, column from 0, as the model documents `Position`.
fn position_at(document: &str, offset: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut column = 0usize;
    for character in document.chars().take(offset) {
        if character == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    (line, column)
}

/// The document characters a span covers.
fn slice(document: &str, span: &Value) -> String {
    let start = integer(span.get("start").expect("a start position"), "offset") as usize;
    let end = integer(span.get("end").expect("an end position"), "offset") as usize;
    document
        .chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// Every span a finding reports is a real span of the document: inside it, ordered,
/// and with line and column that agree with the offset.
#[tokio::test]
async fn every_reported_span_is_a_real_span_of_the_document() {
    let emulator = Emulator::new();
    let documents = ROWS
        .iter()
        .map(|row| (row.case, row.policy_type, row.document))
        .chain(MALFORMED.iter().map(|(case, document)| (*case, IDENTITY, *document)));
    for (case, policy_type, document) in documents {
        let reply = validate(&emulator, document, policy_type).await;
        let characters = document.chars().count();
        for finding in reply.findings() {
            let code = string(finding, "issueCode");
            let locations = finding
                .get("locations")
                .and_then(Value::as_array)
                .expect("locations is a required member");
            for location in locations {
                let span = location.get("span").expect("span is a required member");
                for end in ["start", "end"] {
                    let position = span.get(end).expect("a position");
                    let offset = integer(position, "offset");
                    assert!(
                        offset >= 0 && offset as usize <= characters,
                        "case {case:?}: {code} reported a {end} offset of {offset} in a {characters}-character document"
                    );
                    let (line, column) = position_at(document, offset as usize);
                    assert_eq!(
                        (integer(position, "line"), integer(position, "column")),
                        (line as i64, column as i64),
                        "case {case:?}: {code} reported {end} line/column {:?} at offset {offset}, but that offset is at {:?}",
                        (integer(position, "line"), integer(position, "column")),
                        (line, column)
                    );
                }
                let start = integer(span.get("start").expect("a start"), "offset");
                let end = integer(span.get("end").expect("an end"), "offset");
                assert!(
                    start <= end,
                    "case {case:?}: {code} reported the span {start}..{end}, which ends before it starts"
                );
                // A path is a sequence of key/index elements, each naming one step.
                let path = location
                    .get("path")
                    .and_then(Value::as_array)
                    .expect("path is a required member");
                for step in path {
                    assert!(
                        step.get("key").is_some() || step.get("index").is_some(),
                        "case {case:?}: {code} reported the path step {step}, which names neither a key nor an index"
                    );
                }
            }
        }
    }
}

/// A finding points at the element it is about: its path names the element and its
/// span covers that element's own text, wherever in the document the element sits.
#[tokio::test]
async fn a_finding_points_at_the_element_it_is_about() {
    let emulator = Emulator::new();
    // The same defect, written at three different places in the document, so the
    // reported span has to be computed from the text rather than fixed.
    let documents = [
        (
            "one line",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:PassRole","Resource":"*"}]}"#,
        ),
        (
            "indented over several lines",
            "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\",\n      \"Action\": \"iam:PassRole\",\n      \"Resource\": \"*\"\n    }\n  ]\n}",
        ),
        (
            "padded with blank lines",
            "\n\n{\"Version\":\"2012-10-17\",\n\n\"Statement\":[{\"Effect\":\"Allow\",\n\"Action\":\"iam:PassRole\",\n\"Resource\":\"*\"}]}\n",
        ),
    ];
    for (case, document) in documents {
        let reply = validate(&emulator, document, IDENTITY).await;
        let finding = reply
            .finding("PASS_ROLE_WITH_STAR_IN_RESOURCE")
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a PASS_ROLE_WITH_STAR_IN_RESOURCE finding, got {:?}",
                    reply.issue_codes()
                )
            });
        let locations = finding
            .get("locations")
            .and_then(Value::as_array)
            .expect("locations");
        let covered: Vec<String> = locations
            .iter()
            .map(|location| slice(document, location.get("span").expect("a span")))
            .collect();
        assert!(
            covered.iter().any(|text| text.trim_matches('"') == "iam:PassRole"),
            "case {case:?}: expected a location covering the action, got {covered:?}"
        );
        assert!(
            covered.iter().any(|text| text.trim_matches('"') == "*"),
            "case {case:?}: expected a location covering the wildcard resource, got {covered:?}"
        );
        // The path names the element, not just its text.
        let paths: Vec<Vec<Value>> = locations
            .iter()
            .map(|location| {
                location
                    .get("path")
                    .and_then(Value::as_array)
                    .expect("a path")
                    .clone()
            })
            .collect();
        assert!(
            paths.iter().any(|path| path.contains(&json!({"key": "Resource"}))),
            "case {case:?}: expected a path naming the Resource element, got {paths:?}"
        );
        assert!(
            paths
                .iter()
                .any(|path| path.first() == Some(&json!({"key": "Statement"}))),
            "case {case:?}: expected every path to start at Statement, got {paths:?}"
        );
    }
}

/// A finding reported for one statement of many names that statement's index, so a
/// caller can tell which statement is wrong.
#[tokio::test]
async fn a_finding_names_the_statement_it_came_from() {
    let emulator = Emulator::new();
    // Three statements, with the defect in the last one.
    let document = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"},{"Effect":"Allow","Action":"s3:ListBucket","Resource":"*"},{"Effect":"Allow","Action":"nonsense","Resource":"*"}]}"#;
    let reply = validate(&emulator, document, IDENTITY).await;
    let finding = reply
        .finding("INVALID_ACTION")
        .unwrap_or_else(|| panic!("expected an INVALID_ACTION finding, got {:?}", reply.issue_codes()));
    let path = finding
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|locations| locations.first())
        .and_then(|location| location.get("path"))
        .and_then(Value::as_array)
        .expect("the finding's path")
        .clone();
    assert_eq!(
        path,
        vec![
            json!({"key": "Statement"}),
            json!({"index": 2}),
            json!({"key": "Action"}),
        ],
        "expected the path to name the third statement's Action, got {path:?}"
    );
}

/// A repeated `Sid` is reported once, with a location for every statement that carries
/// it, however many that is.
#[tokio::test]
async fn a_repeated_sid_is_reported_once_per_value_with_every_occurrence() {
    let emulator = Emulator::new();
    for repeats in [2usize, 3, 5] {
        let statements: Vec<String> = (0..repeats)
            .map(|_| {
                r#"{"Sid":"Read","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}"#
                    .to_string()
            })
            .collect();
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{}]}}"#,
            statements.join(",")
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        let findings: Vec<&Value> = reply
            .findings()
            .into_iter()
            .filter(|finding| string(finding, "issueCode") == "UNIQUE_SIDS_REQUIRED")
            .collect();
        assert_eq!(
            findings.len(),
            1,
            "case {repeats} repeats: expected one UNIQUE_SIDS_REQUIRED finding, got {:?}",
            reply.issue_codes()
        );
        let locations = findings[0]
            .get("locations")
            .and_then(Value::as_array)
            .expect("locations");
        assert_eq!(
            locations.len(),
            repeats,
            "case {repeats} repeats: expected one location per statement carrying the Sid, got {}",
            locations.len()
        );
    }
}

/// `findings` is the paginated member: a page holds at most `maxResults` findings and
/// carries a token only while more remain, and following the tokens reports every
/// finding exactly once, in the same order as the unpaginated report.
#[tokio::test]
async fn following_the_pagination_tokens_reports_every_finding_once() {
    let emulator = Emulator::new();
    // A policy with several independent defects, so the report is long enough to page.
    let document = r#"{"Version":"2020-01-01","Statement":[{"Action":"nonsense","Resource":"my-bucket"},{"Effect":"Permit","Action":[],"Resource":"*","Sid":""}]}"#;
    let whole = validate(&emulator, document, IDENTITY).await;
    let expected = whole.issue_codes();
    assert!(
        expected.len() >= 3,
        "the paging fixture must report several findings, got {expected:?}"
    );
    assert!(
        whole.next_token().is_none(),
        "a report that fits on one page carries no nextToken, got {:?}",
        whole.next_token()
    );

    for page_size in [1usize, 2, 3] {
        let mut collected: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match &token {
                None => format!("?maxResults={page_size}"),
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
            };
            let reply = validate_with(
                &emulator,
                    json!({ "policyDocument": document, "policyType": IDENTITY }),
                    &query,
                )
                .await;
            assert_eq!(
                reply.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} ({})",
                reply.status,
                reply.code()
            );
            let codes = reply.issue_codes();
            assert!(
                codes.len() <= page_size,
                "case page size {page_size}: a page held {} findings",
                codes.len()
            );
            collected.extend(codes);
            pages += 1;
            assert!(
                pages <= expected.len() + 1,
                "case page size {page_size}: paging did not terminate, collected {collected:?}"
            );
            match reply.next_token() {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        assert_eq!(
            collected, expected,
            "case page size {page_size}: expected the pages to rebuild the whole report {expected:?}, got {collected:?}"
        );
    }
}

/// A `nextToken` this service did not issue is refused, rather than resumed from.
#[tokio::test]
async fn a_token_the_service_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    for token in ["not-a-token", "00", "6163636573"] {
        let reply = validate_with(
            &emulator,
                json!({
                    "policyDocument": r#"{"Version":"2012-10-17","Statement":[]}"#,
                    "policyType": IDENTITY,
                }),
                &format!("?nextToken={token}"),
            )
            .await;
        assert_eq!(
            reply.status,
            400,
            "case {token:?}: expected HTTP 400, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.code(),
            "ValidationException",
            "case {token:?}: expected a ValidationException, got {:?}",
            reply.code()
        );
    }
}

/// `validatePolicyResourceType` is documented as "Specify a value for the policy
/// validation resource type only if the policy type is RESOURCE_POLICY", so it is
/// accepted with a resource policy and refused with any other policy type.
#[tokio::test]
async fn the_validation_resource_type_belongs_to_a_resource_policy() {
    let emulator = Emulator::new();
    let document = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::123456789012:root"},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}]}"#;
    // Every value of the model's `ValidatePolicyResourceType` enum
    // (`smithy_query(query="shape", shape="ValidatePolicyResourceType")`).
    let resource_types = [
        "AWS::S3::Bucket",
        "AWS::S3::AccessPoint",
        "AWS::S3::MultiRegionAccessPoint",
        "AWS::S3ObjectLambda::AccessPoint",
        "AWS::IAM::AssumeRolePolicyDocument",
        "AWS::DynamoDB::Table",
    ];
    for resource_type in resource_types {
        let reply = validate_with(
            &emulator,
                json!({
                    "policyDocument": document,
                    "policyType": RESOURCE,
                    "validatePolicyResourceType": resource_type,
                }),
                "",
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {resource_type:?} with a resource policy: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );

        for policy_type in [IDENTITY, SERVICE_CONTROL, RESOURCE_CONTROL] {
            let reply = validate_with(
                &emulator,
                    json!({
                        "policyDocument": document,
                        "policyType": policy_type,
                        "validatePolicyResourceType": resource_type,
                    }),
                    "",
                )
                .await;
            assert_eq!(
                reply.status,
                400,
                "case {resource_type:?} with {policy_type}: expected HTTP 400, got {} ({})",
                reply.status,
                reply.code()
            );
            assert_eq!(
                reply.code(),
                "ValidationException",
                "case {resource_type:?} with {policy_type}: expected a ValidationException, got {:?}",
                reply.code()
            );
        }
    }
}

/// A locale is accepted whatever it is, and does not change which checks hit: the
/// `issueCode` a client matches on is the same in every locale.
#[tokio::test]
async fn the_locale_does_not_change_which_checks_hit() {
    let emulator = Emulator::new();
    let document = r#"{"Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;
    let baseline = validate(&emulator, document, IDENTITY).await.issue_codes();
    // Every value of the model's `Locale` enum (`LOCALE_VALUES`).
    for locale in [
        "DE", "EN", "ES", "FR", "IT", "JA", "KO", "PT_BR", "ZH_CN", "ZH_TW",
    ] {
        let reply = validate_with(
            &emulator,
                json!({
                    "policyDocument": document,
                    "policyType": IDENTITY,
                    "locale": locale,
                }),
                "",
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {locale:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.issue_codes(),
            baseline,
            "case {locale:?}: expected the same checks to hit as with no locale ({baseline:?}), got {:?}",
            reply.issue_codes()
        );
    }
}

/// Validating a policy changes nothing: the operation is `@readonly`, so a later call
/// with the same document answers the same findings, and a validation neither creates
/// nor touches any resource the service holds.
#[tokio::test]
async fn validating_a_policy_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    let document = r#"{"Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;
    let first = validate(&emulator, document, IDENTITY).await;
    let analyzers_before = emulator.send("GET", "/analyzer", None).await;
    let second = validate(&emulator, document, IDENTITY).await;
    let analyzers_after = emulator.send("GET", "/analyzer", None).await;

    assert_eq!(
        first.body, second.body,
        "expected the same document to answer the same findings, got {:?} then {:?}",
        first.issue_codes(),
        second.issue_codes()
    );
    assert_eq!(
        analyzers_before.body, analyzers_after.body,
        "expected validation to leave the analyzer listing untouched, got {:?} then {:?}",
        analyzers_before.body, analyzers_after.body
    );
}

/// A document at the emulator's own ceilings is checked; one past them is REFUSED with
/// the modelled `ValidationException` naming `policyDocument`, rather than answered
/// with the findings of a document the checks did not finish reading.
#[tokio::test]
async fn a_document_past_the_emulators_ceilings_is_refused() {
    let emulator = Emulator::new();
    let statement = r#"{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}"#;
    let policy = |count: usize| {
        let statements: Vec<&str> = (0..count).map(|_| statement).collect();
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{}]}}"#,
            statements.join(",")
        )
    };
    // One statement under the ceiling, exactly at it, and one past it.
    for count in [MAX_STATEMENTS - 1, MAX_STATEMENTS] {
        let reply = validate(&emulator, &policy(count), IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {count} statements: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
    }
    let reply = validate(&emulator, &policy(MAX_STATEMENTS + 1), IDENTITY).await;
    assert_eq!(
        reply.status,
        400,
        "case {} statements: expected HTTP 400, got {} ({})",
        MAX_STATEMENTS + 1,
        reply.status,
        reply.code()
    );
    assert_eq!(
        reply.code(),
        "ValidationException",
        "case {} statements: expected a ValidationException, got {:?}",
        MAX_STATEMENTS + 1,
        reply.code()
    );

    // The same for the document size ceiling: the `Id` element is padded past it.
    let oversized = format!(
        r#"{{"Version":"2012-10-17","Id":"{}","Statement":[{statement}]}}"#,
        "a".repeat(MAX_POLICY_DOCUMENT_BYTES)
    );
    assert!(
        oversized.len() > MAX_POLICY_DOCUMENT_BYTES,
        "the oversized fixture must exceed the ceiling, got {} bytes",
        oversized.len()
    );
    let reply = validate(&emulator, &oversized, IDENTITY).await;
    assert_eq!(
        reply.status,
        400,
        "case {} bytes: expected HTTP 400, got {} ({})",
        oversized.len(),
        reply.status,
        reply.code()
    );
    let message = reply
        .body
        .get("fieldList")
        .and_then(Value::as_array)
        .and_then(|fields| fields.first())
        .map(|field| string(field, "name"))
        .unwrap_or_default();
    assert_eq!(
        message, "policyDocument",
        "case {} bytes: expected the refusal to name policyDocument, got {message:?}",
        oversized.len()
    );
}

/// A document that repeats an element is judged on the value a JSON reader keeps — the
/// LAST one — so the checks do not report on a value the policy does not take.
#[tokio::test]
async fn a_repeated_element_is_judged_on_the_value_that_wins() {
    let emulator = Emulator::new();
    let cases = [
        // (case, the two Effect values in document order, whether the statement grants)
        ("deny then allow", r#""Effect":"Deny","Effect":"Allow""#, true),
        ("allow then deny", r#""Effect":"Allow","Effect":"Deny""#, false),
    ];
    for (case, effects, grants) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{{effects},"Action":"iam:PassRole","Resource":"*"}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.finding("PASS_ROLE_WITH_STAR_IN_RESOURCE").is_some(),
            grants,
            "case {case:?}: expected the security warning to be reported: {grants}, got {:?}",
            reply.issue_codes()
        );
    }
}

/// A `Condition` answers the wildcard-principal warning only when it narrows WHO the
/// grant reaches; a condition on anything else leaves the grant as wide as it was.
#[tokio::test]
async fn only_a_condition_on_the_caller_answers_the_wildcard_principal_warning() {
    let emulator = Emulator::new();
    // The keys are global condition context keys naming the caller or the call's
    // source; the last two name something else about the request.
    let cases = [
        (
            "the calling organization",
            r#"{"StringEquals":{"aws:PrincipalOrgID":"o-abc123"}}"#,
            false,
        ),
        (
            "the calling principal",
            r#"{"ArnLike":{"aws:PrincipalArn":"arn:aws:iam::123456789012:role/app"}}"#,
            false,
        ),
        (
            "the calling service's resource",
            r#"{"ArnLike":{"aws:SourceArn":"arn:aws:sns:us-east-1:123456789012:topic"}}"#,
            false,
        ),
        (
            "a tag on the calling principal",
            r#"{"StringEquals":{"aws:PrincipalTag/team":"cloud"}}"#,
            false,
        ),
        (
            "the transport, not the caller",
            r#"{"Bool":{"aws:SecureTransport":"true"}}"#,
            true,
        ),
        (
            "a request header, not the caller",
            r#"{"StringEquals":{"s3:x-amz-server-side-encryption":"AES256"}}"#,
            true,
        ),
        (
            // `Null` asks only whether the key is present, so it names nobody.
            "whether the caller has a principal ARN at all",
            r#"{"Null":{"aws:PrincipalArn":"true"}}"#,
            true,
        ),
        (
            // A negation excludes one principal rather than naming who is allowed.
            "every account except one",
            r#"{"StringNotEquals":{"aws:PrincipalAccount":"111122223333"}}"#,
            true,
        ),
        (
            // An `IfExists` form is skipped entirely for a caller without the key.
            "the calling organization if the caller has one",
            r#"{"StringEqualsIfExists":{"aws:PrincipalOrgID":"o-abc123"}}"#,
            true,
        ),
        (
            // The key names the caller, but the value matches every caller.
            "any principal ARN at all",
            r#"{"StringLike":{"aws:PrincipalArn":"*"}}"#,
            true,
        ),
        (
            // An empty value list narrows nothing either.
            "an empty list of accounts",
            r#"{"StringEquals":{"aws:PrincipalAccount":[]}}"#,
            true,
        ),
        (
            // The set qualifier is part of the operator name, so it still resolves.
            "any of several organizations",
            r#"{"ForAnyValue:StringEquals":{"aws:PrincipalOrgID":["o-abc123","o-def456"]}}"#,
            false,
        ),
        (
            // A prefix IAM does not define is not a qualifier, so the operator is not
            // one either.
            "an operator with an undefined qualifier",
            r#"{"Foo:StringEquals":{"aws:PrincipalOrgID":"o-abc123"}}"#,
            true,
        ),
    ];
    for (case, condition, warned) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*","Condition":{condition}}}]}}"#
        );
        let reply = validate(&emulator, &document, RESOURCE).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.finding("ALLOW_WITH_WILDCARD_PRINCIPAL").is_some(),
            warned,
            "case {case:?}: expected the public-access warning to be reported: {warned}, got {:?}",
            reply.issue_codes()
        );
    }
}

/// The resource check accepts the wildcard and a well-formed ARN, and reports anything
/// else — including an ARN whose required segments are missing.
#[tokio::test]
async fn the_resource_check_accepts_an_arn_and_reports_anything_else() {
    let emulator = Emulator::new();
    // (case, resource, whether INVALID_ARN must be reported)
    let cases = [
        ("the full wildcard", "*", false),
        ("a bucket in every region", "arn:aws:s3:::bucket/*", false),
        (
            "a role in one account",
            "arn:aws:iam::123456789012:role/app",
            false,
        ),
        (
            "an AWS-owned managed policy",
            "arn:aws:iam::aws:policy/ReadOnlyAccess",
            false,
        ),
        (
            "a regional resource",
            "arn:aws:dynamodb:us-east-1:123456789012:table/orders",
            false,
        ),
        ("a wildcard account", "arn:aws:iam::*:role/app", false),
        ("the China partition", "arn:aws-cn:s3:::bucket", false),
        ("a bare name", "my-bucket", true),
        ("an ARN with no segments", "arn:::::", true),
        ("an ARN with no service", "arn:aws::us-east-1:123456789012:thing", true),
        ("an ARN with no resource", "arn:aws:s3:us-east-1:123456789012:", true),
        ("an ARN with too few segments", "arn:aws:s3:::", true),
        ("not an ARN at all", "arn", true),
        ("an account id that is too short", "arn:aws:s3::12345:bucket", true),
        ("an account id that is not digits", "arn:aws:s3::my-account:bucket", true),
    ];
    for (case, resource, invalid) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"s3:GetObject","Resource":"{resource}"}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.finding("INVALID_ARN").is_some(),
            invalid,
            "case {case:?} ({resource}): expected INVALID_ARN to be reported: {invalid}, got {:?}",
            reply.issue_codes()
        );
    }
}

/// A grant to every principal is recognised however it is written, in any partition.
#[tokio::test]
async fn a_grant_to_every_principal_is_recognised_in_every_form() {
    let emulator = Emulator::new();
    // (case, the `Principal` element, whether the public-access warning must fire)
    let cases = [
        ("the bare wildcard", r#""*""#, true),
        ("the wildcard under AWS", r#"{"AWS":"*"}"#, true),
        (
            "every account root",
            r#"{"AWS":"arn:aws:iam::*:root"}"#,
            true,
        ),
        (
            "every account root in the China partition",
            r#"{"AWS":"arn:aws-cn:iam::*:root"}"#,
            true,
        ),
        (
            "every account root in the GovCloud partition",
            r#"{"AWS":"arn:aws-us-gov:iam::*:root"}"#,
            true,
        ),
        (
            "every principal of every account",
            r#"{"AWS":"arn:aws:iam::*:*"}"#,
            true,
        ),
        (
            "one account root",
            r#"{"AWS":"arn:aws:iam::123456789012:root"}"#,
            false,
        ),
        (
            "one service principal",
            r#"{"Service":"cloudtrail.amazonaws.com"}"#,
            false,
        ),
    ];
    for (case, principal, public) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{principal},"Action":"s3:GetObject","Resource":"arn:aws:s3:::bucket/*"}}]}}"#
        );
        let reply = validate(&emulator, &document, RESOURCE).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_eq!(
            reply.finding("ALLOW_WITH_WILDCARD_PRINCIPAL").is_some(),
            public,
            "case {case:?}: expected the public-access warning to be reported: {public}, got {:?}",
            reply.issue_codes()
        );
    }
}

/// A document with more findings than the emulator will report is refused, not
/// reported in part: a truncated page with no token to resume from would be
/// indistinguishable from a complete report.
#[tokio::test]
async fn a_report_longer_than_the_ceiling_is_refused_rather_than_truncated() {
    let emulator = Emulator::new();
    // Each malformed action is one INVALID_ACTION finding, so the finding count is the
    // length of the list — one statement, well inside the document and statement
    // ceilings.
    let policy = |findings: usize| {
        let actions: Vec<String> = (0..findings).map(|index| format!("\"bad{index}\"")).collect();
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":[{}],"Resource":"*"}}]}}"#,
            actions.join(",")
        )
    };

    // Just inside the ceiling: every finding is reported, across as many pages as the
    // shared pager hands out.
    let document = policy(MAX_FINDINGS - 1);
    let mut reported = 0usize;
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            None => String::new(),
            Some(token) => format!("?nextToken={token}"),
        };
        let reply = validate_with(
            &emulator,
            json!({ "policyDocument": document, "policyType": IDENTITY }),
            &query,
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {} findings: expected HTTP 200, got {} ({})",
            MAX_FINDINGS - 1,
            reply.status,
            reply.code()
        );
        reported += reply.findings().len();
        assert!(
            reported <= MAX_FINDINGS,
            "case {} findings: paging reported {reported} findings, more than the ceiling",
            MAX_FINDINGS - 1
        );
        match reply.next_token() {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert_eq!(
        reported,
        MAX_FINDINGS - 1,
        "case {} findings: expected every finding to be reported across the pages, got {reported}",
        MAX_FINDINGS - 1
    );

    // Past it: refused, rather than a short report that looks complete.
    let reply = validate(&emulator, &policy(MAX_FINDINGS + 1), IDENTITY).await;
    assert_eq!(
        reply.status,
        400,
        "case {} findings: expected HTTP 400, got {} ({})",
        MAX_FINDINGS + 1,
        reply.status,
        reply.code()
    );
    assert_eq!(
        reply.code(),
        "ValidationException",
        "case {} findings: expected a ValidationException, got {:?}",
        MAX_FINDINGS + 1,
        reply.code()
    );
}

// ---------------------------------------------------------------------------
// DynamoDB's attribute-level condition keys.
//
// The rule these rows span: a condition key binds a request only where that request
// carries the key, and only to the values the key can hold — so each key is read against
// the ACTIONS the statement names (`dynamodb:Select` for the reads that state a
// selection, `dynamodb:ReturnValues` for the writes that hand something back) and against
// its own value set, and an attribute restriction that leaves the paired key free still
// hands back the whole item. The recorded cases are four rows among them; the rest vary
// the action, the key, the operator, the value, the effect and the pairing.
// ---------------------------------------------------------------------------

/// The table the statements below name. WHICH table it is is part of no rule under test.
const DYNAMODB_TABLE: &str = "arn:aws:dynamodb:us-east-1:123456789012:table/catalog";

/// The issue codes the DynamoDB condition-key checks report.
const REPLACE_WITH_ATTRIBUTES: &str = "DYNAMODB_REPLACE_OPERATION_WITH_ATTRIBUTES";
const ATTRIBUTES_WITHOUT_RETURN_VALUES: &str = "DYNAMODB_ATTRIBUTES_WITHOUT_RETURN_VALUES";
const ATTRIBUTES_WITHOUT_SELECT: &str = "DYNAMODB_ATTRIBUTES_WITHOUT_SELECT";
const INVALID_SELECT_VALUE: &str = "DYNAMODB_INVALID_SELECT_VALUE";
const INVALID_RETURN_VALUES_VALUE: &str = "DYNAMODB_INVALID_RETURN_VALUES_VALUE";
const WRONG_CONDITION_FOR_ACTION: &str = "DYNAMODB_WRONG_CONDITION_FOR_ACTION";

/// The `Condition` an attribute-limited statement carries, listing two attribute names.
const ATTRIBUTES_ONLY: &str = r#"{"ForAllValues:StringEquals":{"dynamodb:Attributes":["sku","label"]}}"#;

/// One statement of a DynamoDB case: its effect, the action it names, and its `Condition`
/// as JSON text (`""` for a statement carrying none).
type DynamoStatement = (&'static str, &'static str, &'static str);

/// One DynamoDB condition-key case.
#[derive(Debug)]
struct DynamoRow {
    case: &'static str,
    statements: &'static [DynamoStatement],
    /// Every `DYNAMODB_*` finding the document must draw, as `(findingType, issueCode)`,
    /// and nothing else: a row expecting none pins that the checks stay silent.
    expected: &'static [(&'static str, &'static str)],
}

/// The class of statements the DynamoDB condition-key checks run over.
const DYNAMODB_ROWS: &[DynamoRow] = &[
    // --- an attribute restriction on a write ----------------------------------
    DynamoRow {
        // The recorded case: a put replaces the item, so the attribute list binds
        // nothing, and nothing bounds what the put hands back.
        case: "an Attributes-limited PutItem grant",
        statements: &[("Allow", "dynamodb:PutItem", ATTRIBUTES_ONLY)],
        expected: &[
            (WARNING, REPLACE_WITH_ATTRIBUTES),
            (SECURITY_WARNING, ATTRIBUTES_WITHOUT_RETURN_VALUES),
        ],
    },
    DynamoRow {
        // An update writes only the attributes it names, so only the pairing warning.
        case: "an Attributes-limited UpdateItem grant",
        statements: &[("Allow", "dynamodb:UpdateItem", ATTRIBUTES_ONLY)],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_RETURN_VALUES)],
    },
    DynamoRow {
        case: "an Attributes-limited DeleteItem grant",
        statements: &[("Allow", "dynamodb:DeleteItem", ATTRIBUTES_ONLY)],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_RETURN_VALUES)],
    },
    DynamoRow {
        // A batch write replaces each item it stores, and has no ReturnValues member for
        // a condition to bound, so the pairing warning does not apply to it.
        case: "an Attributes-limited BatchWriteItem grant",
        statements: &[("Allow", "dynamodb:BatchWriteItem", ATTRIBUTES_ONLY)],
        expected: &[(WARNING, REPLACE_WITH_ATTRIBUTES)],
    },
    DynamoRow {
        case: "an Attributes-limited PutItem grant that bounds ReturnValues too",
        statements: &[(
            "Allow",
            "dynamodb:PutItem",
            r#"{"ForAllValues:StringEquals":{"dynamodb:Attributes":["sku"]},"StringEquals":{"dynamodb:ReturnValues":["NONE","UPDATED_OLD"]}}"#,
        )],
        expected: &[(WARNING, REPLACE_WITH_ATTRIBUTES)],
    },
    DynamoRow {
        // A deny hands nothing back, so the pairing checks have nothing to warn about.
        case: "an Attributes-limited PutItem deny",
        statements: &[("Deny", "dynamodb:PutItem", ATTRIBUTES_ONLY)],
        expected: &[(WARNING, REPLACE_WITH_ATTRIBUTES)],
    },
    // --- an attribute restriction on a read -----------------------------------
    DynamoRow {
        // The recorded case: nothing bounds which attributes the read asks for.
        case: "an Attributes-limited GetItem grant",
        statements: &[("Allow", "dynamodb:GetItem", ATTRIBUTES_ONLY)],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        case: "an Attributes-limited Query grant",
        statements: &[("Allow", "dynamodb:Query", ATTRIBUTES_ONLY)],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        case: "an Attributes-limited BatchGetItem grant",
        statements: &[("Allow", "dynamodb:BatchGetItem", ATTRIBUTES_ONLY)],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        case: "a Scan grant whose attribute list is read with ForAnyValue",
        statements: &[(
            "Allow",
            "dynamodb:Scan",
            r#"{"ForAnyValue:StringEquals":{"dynamodb:Attributes":["sku"]}}"#,
        )],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        // The recorded safe twin: the Select condition answers the warning.
        case: "an Attributes-limited GetItem grant that bounds Select too",
        statements: &[(
            "Allow",
            "dynamodb:GetItem",
            r#"{"ForAllValues:StringEquals":{"dynamodb:Attributes":["sku","label"]},"StringEquals":{"dynamodb:Select":"SPECIFIC_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // A Null test asks only whether the key is present, so it restricts neither the
        // attributes nor the selection.
        case: "a GetItem grant whose only Attributes clause is a presence test",
        statements: &[(
            "Allow",
            "dynamodb:GetItem",
            r#"{"Null":{"dynamodb:Attributes":"false"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // An IfExists spelling still names the attributes the author meant to allow, so
        // the restriction is read as one and its missing pairing is reported.
        case: "an IfExists Attributes restriction on a GetItem grant",
        statements: &[(
            "Allow",
            "dynamodb:GetItem",
            r#"{"ForAllValues:StringEqualsIfExists":{"dynamodb:Attributes":["sku"]}}"#,
        )],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        // The other way round: a Select clause that is skipped for a request carrying no
        // selection leaves that read unbounded, so it does not answer the warning.
        case: "an Attributes-limited GetItem grant whose Select clause is skipped when absent",
        statements: &[(
            "Allow",
            "dynamodb:GetItem",
            r#"{"ForAllValues:StringEquals":{"dynamodb:Attributes":["sku"]},"StringEqualsIfExists":{"dynamodb:Select":"SPECIFIC_ATTRIBUTES"}}"#,
        )],
        expected: &[(SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT)],
    },
    DynamoRow {
        // The attribute list is restricted and the selection is compared against the bare
        // wildcard, which no selection equals: the read is unbounded AND the clause is
        // dead.
        case: "an Attributes-limited Query grant whose Select is the bare wildcard",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"ForAllValues:StringEquals":{"dynamodb:Attributes":["sku"]},"StringEquals":{"dynamodb:Select":"*"}}"#,
        )],
        expected: &[
            (ERROR, INVALID_SELECT_VALUE),
            (SECURITY_WARNING, ATTRIBUTES_WITHOUT_SELECT),
        ],
    },
    // --- a key compared against a value it cannot hold ------------------------
    DynamoRow {
        // The recorded case: the comparison is case-sensitive, so the grant is dead.
        case: "a lower-cased Select value on Query",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringEquals":{"dynamodb:Select":"specific_attributes"}}"#,
        )],
        expected: &[(ERROR, INVALID_SELECT_VALUE)],
    },
    DynamoRow {
        case: "a misspelled Select value on Scan",
        statements: &[(
            "Allow",
            "dynamodb:Scan",
            r#"{"StringEquals":{"dynamodb:Select":"COUNTS"}}"#,
        )],
        expected: &[(ERROR, INVALID_SELECT_VALUE)],
    },
    DynamoRow {
        case: "one bad value among the selections on Query",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringEquals":{"dynamodb:Select":["COUNT","ALL_PROJECTED_ATTRIBUTES","every_attribute"]}}"#,
        )],
        expected: &[(ERROR, INVALID_SELECT_VALUE)],
    },
    DynamoRow {
        case: "the selection DynamoDB defines on Query",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringEquals":{"dynamodb:Select":"SPECIFIC_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // A pattern that matches a selection restricts the read to it, so there is no
        // value outside the set to report.
        case: "a Select pattern matching a selection on Query",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringLike":{"dynamodb:Select":"SPECIFIC_*"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        case: "a lower-cased Select value compared without regard to case on Query",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringEqualsIgnoreCase":{"dynamodb:Select":"specific_attributes"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        case: "a lower-cased ReturnValues value on PutItem",
        statements: &[(
            "Allow",
            "dynamodb:PutItem",
            r#"{"StringEquals":{"dynamodb:ReturnValues":"all_old"}}"#,
        )],
        expected: &[(ERROR, INVALID_RETURN_VALUES_VALUE)],
    },
    DynamoRow {
        // The comparison direction does not change what the key can hold: a selection
        // DynamoDB does not define is one no request carries, so naming it in a deny list
        // excludes nothing.
        case: "a negated Select comparison naming a value the key cannot hold",
        statements: &[(
            "Allow",
            "dynamodb:Query",
            r#"{"StringNotEquals":{"dynamodb:Select":"specific_attributes"}}"#,
        )],
        expected: &[(ERROR, INVALID_SELECT_VALUE)],
    },
    DynamoRow {
        // A negated comparison is satisfied by a request that carries nothing for the key,
        // so a put — which states no selection — meets it and the deny fires.
        case: "a negated Select comparison on a PutItem deny",
        statements: &[(
            "Deny",
            "dynamodb:PutItem",
            r#"{"StringNotEquals":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        case: "every ReturnValues value DynamoDB defines on UpdateItem",
        statements: &[(
            "Allow",
            "dynamodb:UpdateItem",
            r#"{"StringEquals":{"dynamodb:ReturnValues":["NONE","ALL_OLD","UPDATED_OLD","ALL_NEW","UPDATED_NEW"]}}"#,
        )],
        expected: &[],
    },
    // --- a key tested on an action whose request never carries it -------------
    DynamoRow {
        // The recorded case: a put carries no selection, so the deny never fires.
        case: "a Select-keyed deny on PutItem",
        statements: &[
            ("Allow", "dynamodb:PutItem", ""),
            (
                "Deny",
                "dynamodb:PutItem",
                r#"{"StringEquals":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
            ),
        ],
        expected: &[(WARNING, WRONG_CONDITION_FOR_ACTION)],
    },
    DynamoRow {
        // The recorded safe twin: a put does carry what it hands back.
        case: "a ReturnValues-keyed deny on PutItem",
        statements: &[
            ("Allow", "dynamodb:PutItem", ""),
            (
                "Deny",
                "dynamodb:PutItem",
                r#"{"StringEquals":{"dynamodb:ReturnValues":"ALL_OLD"}}"#,
            ),
        ],
        expected: &[],
    },
    DynamoRow {
        // The same defect the other way round: a read hands nothing back.
        case: "a ReturnValues-keyed deny on Query",
        statements: &[(
            "Deny",
            "dynamodb:Query",
            r#"{"StringEquals":{"dynamodb:ReturnValues":"ALL_OLD"}}"#,
        )],
        expected: &[(WARNING, WRONG_CONDITION_FOR_ACTION)],
    },
    DynamoRow {
        // A clause asking whether the key is ABSENT is met by a request that carries no
        // selection, which every put is, so the deny fires rather than going dead.
        case: "a deny on PutItem that fires when no selection is stated",
        statements: &[(
            "Deny",
            "dynamodb:PutItem",
            r#"{"Null":{"dynamodb:Select":"true"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // Asking the other way demands the key, which a put never carries.
        case: "a deny on PutItem that demands a selection be stated",
        statements: &[(
            "Deny",
            "dynamodb:PutItem",
            r#"{"Null":{"dynamodb:Select":"false"}}"#,
        )],
        expected: &[(WARNING, WRONG_CONDITION_FOR_ACTION)],
    },
    DynamoRow {
        // An IfExists comparison is skipped for a request carrying no selection, so the
        // deny applies to every put instead of none.
        case: "an IfExists Select comparison on a PutItem deny",
        statements: &[(
            "Deny",
            "dynamodb:PutItem",
            r#"{"StringEqualsIfExists":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // A wildcard names the reads too, which do carry a selection.
        case: "a Select-keyed grant on every DynamoDB action",
        statements: &[(
            "Allow",
            "dynamodb:*",
            r#"{"StringEquals":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // The statement names no action these keys are defined for, so nothing is known
        // about whether its request carries one.
        case: "a Select-keyed grant on another service's action",
        statements: &[(
            "Allow",
            "s3:GetObject",
            r#"{"StringEquals":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
        )],
        expected: &[],
    },
    DynamoRow {
        // Both defects at once, each reported by its own check.
        case: "a bad Select value on an action that carries no selection",
        statements: &[(
            "Deny",
            "dynamodb:PutItem",
            r#"{"StringEquals":{"dynamodb:Select":"all"}}"#,
        )],
        expected: &[
            (ERROR, INVALID_SELECT_VALUE),
            (WARNING, WRONG_CONDITION_FOR_ACTION),
        ],
    },
];

/// The policy document one DynamoDB row validates: its statements over one table, under
/// the current policy grammar so no version finding joins the report.
fn dynamodb_document(statements: &[DynamoStatement]) -> String {
    let statements: Vec<Value> = statements
        .iter()
        .map(|(effect, action, condition)| {
            let mut statement = json!({
                "Effect": effect,
                "Action": action,
                "Resource": DYNAMODB_TABLE,
            });
            if !condition.is_empty() {
                statement["Condition"] = serde_json::from_str(condition)
                    .unwrap_or_else(|error| panic!("the row's Condition is JSON: {error}"));
            }
            statement
        })
        .collect();
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// Every `DYNAMODB_*` finding a reply carries, as `(findingType, issueCode)`, sorted so a
/// row's expectation is a SET and the order the checks ran in is not under test.
fn dynamodb_findings(reply: &Reply) -> Vec<(String, String)> {
    let mut reported: Vec<(String, String)> = reply
        .findings()
        .iter()
        .map(|finding| (string(finding, "findingType"), string(finding, "issueCode")))
        .filter(|(_, issue_code)| issue_code.starts_with("DYNAMODB_"))
        .collect();
    reported.sort();
    reported
}

/// Each DynamoDB condition key is read against the actions the statement names and
/// against the values the key can hold, and an attribute restriction that leaves the
/// paired key free is reported as the leak it is.
#[tokio::test]
async fn the_dynamodb_condition_key_checks_read_each_key_against_the_action() {
    let emulator = Emulator::new();
    for row in DYNAMODB_ROWS {
        let document = dynamodb_document(row.statements);
        let reply = validate(&emulator, &document, IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: expected HTTP 200, got {} ({})",
            row.case,
            reply.status,
            reply.code()
        );
        let reported = dynamodb_findings(&reply);
        let mut expected: Vec<(String, String)> = row
            .expected
            .iter()
            .map(|(finding_type, issue_code)| {
                ((*finding_type).to_string(), (*issue_code).to_string())
            })
            .collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {:?}: expected the DynamoDB findings {expected:?}, got {reported:?} (every \
             issue code reported: {:?})",
            row.case,
            reply.issue_codes()
        );
        // Every one of them is located at the condition clause it read.
        for finding in reply.findings() {
            let issue_code = string(finding, "issueCode");
            if !issue_code.starts_with("DYNAMODB_") {
                continue;
            }
            let paths: Vec<Vec<Value>> = finding
                .get("locations")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {:?}: {issue_code} reported no locations", row.case))
                .iter()
                .map(|location| {
                    location
                        .get("path")
                        .and_then(Value::as_array)
                        .unwrap_or_else(|| panic!("case {:?}: a location has a path", row.case))
                        .clone()
                })
                .collect();
            assert!(
                paths
                    .iter()
                    .any(|path| path.contains(&json!({"key": "Condition"}))),
                "case {:?}: expected {issue_code} to point at the Condition it read, got {paths:?}",
                row.case
            );
        }
    }
}

/// What each DynamoDB finding TELLS the author, where the service's own sentence for the
/// check is known: the fixed text, with the action and the value taken from the statement
/// the check read — so the same check worded about another action or another value says so.
///
/// The two findings whose sentence the service has not stated are not pinned to a wording
/// here; the rule each of their texts has to satisfy is asserted by the two tests below.
#[tokio::test]
async fn the_dynamodb_findings_name_the_action_and_the_value_they_read() {
    let emulator = Emulator::new();
    let cases: &[(&str, &[DynamoStatement], &str, &str)] = &[
        (
            "a put replaces the item it stores",
            &[("Allow", "dynamodb:PutItem", ATTRIBUTES_ONLY)],
            REPLACE_WITH_ATTRIBUTES,
            "The dynamodb:PutItem action replaces the entire item, so dynamodb:Attributes cannot \
             restrict access at the attribute level. That condition only applies to UpdateItem; \
             use dynamodb:UpdateItem for attribute-level access control.",
        ),
        (
            "so does each item a batch write stores",
            &[("Allow", "dynamodb:BatchWriteItem", ATTRIBUTES_ONLY)],
            REPLACE_WITH_ATTRIBUTES,
            "The dynamodb:BatchWriteItem action replaces the entire item, so dynamodb:Attributes \
             cannot restrict access at the attribute level. That condition only applies to \
             UpdateItem; use dynamodb:UpdateItem for attribute-level access control.",
        ),
        (
            "a write that hands back whatever it likes",
            &[("Allow", "dynamodb:UpdateItem", ATTRIBUTES_ONLY)],
            ATTRIBUTES_WITHOUT_RETURN_VALUES,
            "Restricting dynamodb:Attributes without limiting dynamodb:ReturnValues allows write \
             operations to return the entire item, which can expose attributes outside the \
             allowed list. We recommend that you restrict dynamodb:ReturnValues to NONE, \
             UPDATED_OLD, or UPDATED_NEW.",
        ),
        (
            "a lower-cased selection",
            &[(
                "Allow",
                "dynamodb:Query",
                r#"{"StringEquals":{"dynamodb:Select":"specific_attributes"}}"#,
            )],
            INVALID_SELECT_VALUE,
            "The value for dynamodb:Select is not valid. Update specific_attributes to one of \
             ALL_ATTRIBUTES, ALL_PROJECTED_ATTRIBUTES, SPECIFIC_ATTRIBUTES, or COUNT.",
        ),
        (
            "another selection the key cannot hold",
            &[(
                "Allow",
                "dynamodb:Scan",
                r#"{"StringEquals":{"dynamodb:Select":"Count"}}"#,
            )],
            INVALID_SELECT_VALUE,
            "The value for dynamodb:Select is not valid. Update Count to one of ALL_ATTRIBUTES, \
             ALL_PROJECTED_ATTRIBUTES, SPECIFIC_ATTRIBUTES, or COUNT.",
        ),
        (
            // The same sentence as the row above, about the other enum-valued key: its
            // name and its value list are what the finding fills in.
            "a value the write key cannot hold",
            &[(
                "Allow",
                "dynamodb:PutItem",
                r#"{"StringEquals":{"dynamodb:ReturnValues":"all_old"}}"#,
            )],
            INVALID_RETURN_VALUES_VALUE,
            "The value for dynamodb:ReturnValues is not valid. Update all_old to one of NONE, \
             ALL_OLD, UPDATED_OLD, ALL_NEW, or UPDATED_NEW.",
        ),
    ];

    for (case, statements, issue_code, details) in cases {
        let document = dynamodb_document(statements);
        let reply = validate(&emulator, &document, IDENTITY).await;
        let reported = details_of(&reply, issue_code, case);
        assert_eq!(
            reported.as_str(), *details,
            "case {case:?}: expected {issue_code} to report {details:?}, got {reported:?}"
        );
    }
}

/// The `findingDetails` a reply reports under `issue_code`.
fn details_of(reply: &Reply, issue_code: &str, case: &str) -> String {
    let finding = reply.finding(issue_code).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a {issue_code} finding, got {:?}",
            reply.issue_codes()
        )
    });
    string(finding, "findingDetails")
}

/// The pairing check is ONE sentence for both projection keys: the finding about a read is
/// the finding about a write with the key it is missing, the operations whose request
/// carries that key and the values to bound it to filled in.
///
/// The write side is pinned to the service's own sentence by the table above; this reads
/// that side back off the service and derives the read side from it, so no second wording
/// is written down here.
#[tokio::test]
async fn the_pairing_findings_are_one_sentence_for_both_projection_keys() {
    let emulator = Emulator::new();
    let write = validate(
        &emulator,
        &dynamodb_document(&[("Allow", "dynamodb:UpdateItem", ATTRIBUTES_ONLY)]),
        IDENTITY,
    )
    .await;
    let read = validate(
        &emulator,
        &dynamodb_document(&[("Allow", "dynamodb:GetItem", ATTRIBUTES_ONLY)]),
        IDENTITY,
    )
    .await;
    let written = details_of(&write, ATTRIBUTES_WITHOUT_RETURN_VALUES, "the write side");
    let expected = written
        .replace("dynamodb:ReturnValues", "dynamodb:Select")
        .replace("write operations", "read operations")
        .replace("NONE, UPDATED_OLD, or UPDATED_NEW", "SPECIFIC_ATTRIBUTES");
    let reported = details_of(&read, ATTRIBUTES_WITHOUT_SELECT, "the read side");
    assert_eq!(
        reported, expected,
        "case \"the read side of the pairing check\": expected the write side's sentence with \
         its key, operations and recommended values filled in ({expected:?}), got {reported:?}"
    );
}

/// The wrong-condition finding ends in the guidance the service gives for this pair of
/// keys, and names the action and the condition key the statement wrote — read over
/// several statements, so neither is a literal the check carries.
#[tokio::test]
async fn the_wrong_condition_finding_names_the_action_and_the_key_it_read() {
    /// The service's guidance for the pair, which every finding of this check ends with.
    const GUIDANCE: &str = "Use dynamodb:Select with read actions and dynamodb:ReturnValues \
                            with write actions.";
    let emulator = Emulator::new();
    let cases: &[(&str, DynamoStatement, &str)] = &[
        (
            "a read key on a write action",
            (
                "Deny",
                "dynamodb:PutItem",
                r#"{"StringEquals":{"dynamodb:Select":"ALL_ATTRIBUTES"}}"#,
            ),
            "dynamodb:Select",
        ),
        (
            "a write key on a read action",
            (
                "Deny",
                "dynamodb:Query",
                r#"{"StringEquals":{"dynamodb:ReturnValues":"ALL_OLD"}}"#,
            ),
            "dynamodb:ReturnValues",
        ),
        (
            "the read key on another write action, granted rather than denied",
            (
                "Allow",
                "dynamodb:UpdateItem",
                r#"{"StringEquals":{"dynamodb:Select":"COUNT"}}"#,
            ),
            "dynamodb:Select",
        ),
    ];

    for (case, statement, condition_key) in cases {
        let document = dynamodb_document(std::slice::from_ref(statement));
        let reply = validate(&emulator, &document, IDENTITY).await;
        let reported = details_of(&reply, WRONG_CONDITION_FOR_ACTION, case);
        assert!(
            reported.ends_with(GUIDANCE),
            "case {case:?}: expected the finding to end with {GUIDANCE:?}, got {reported:?}"
        );
        assert!(
            reported.contains(condition_key),
            "case {case:?}: expected the finding to name {condition_key:?}, got {reported:?}"
        );
        let (_, action, _) = statement;
        assert!(
            reported.contains(action),
            "case {case:?}: expected the finding to name {action:?}, got {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The checks that read a statement's CONDITION block against the rest of the statement,
// and the checks over the FIELDS of a resource ARN.
//
// Each table spans what its rule generalises over — the effect, the service the statement's
// actions name, the condition key, the operator it is tested by, the value it lists, and
// which field of an ARN is wrong — and every row asserts the WHOLE report, so a check that
// fires where the rule says nothing fails the row too.
// ---------------------------------------------------------------------------

/// The issue codes the condition-block checks report.
const DENY_WITH_UNSUPPORTED_TAG: &str = "DENY_WITH_UNSUPPORTED_TAG_CONDITION_KEY_FOR_SERVICE";
const RESTRICT_SERVICE_PRINCIPAL: &str = "RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL";
const UNTRUSTWORTHY_CONDITION_KEY: &str = "UNTRUSTWORTHY_CONDITION_KEY";
const REDUNDANT_WILDCARD_KEY: &str = "REDUNDANT_KEY_DUE_TO_WILDCARD_IN_CONDITION";

/// The issue codes the ARN-field checks report, beside `INVALID_ARN`.
const INVALID_ARN_PREFIX: &str = "INVALID_ARN_PREFIX";
const MISSING_ARN_ACCOUNT: &str = "MISSING_ARN_ACCOUNT";

/// The DynamoDB codes these tables add to the ones the table above covers.
const INVALID_RETURN_CONSUMED_CAPACITY: &str = "DYNAMODB_INVALID_RETURN_CONSUMED_CAPACITY";
const SCAN_BYPASSES_LEADING_KEYS: &str = "DYNAMODB_SCAN_BYPASSES_LEADING_KEYS";

/// Every finding a reply carries, as `(findingType, issueCode)` in the order reported.
fn typed_findings(reply: &Reply) -> Vec<(String, String)> {
    reply
        .findings()
        .iter()
        .map(|finding| {
            (
                string(finding, "findingType"),
                string(finding, "issueCode"),
            )
        })
        .collect()
}

/// `expected` as the reported findings are read back.
fn expected_findings(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(finding_type, issue_code)| {
            ((*finding_type).to_string(), (*issue_code).to_string())
        })
        .collect()
}

/// One row of a whole-report table.
#[derive(Debug)]
struct ReportRow {
    case: &'static str,
    policy_type: &'static str,
    document: &'static str,
    /// `(findingType, issueCode)` for every finding the checks must report, in order.
    expected: &'static [(&'static str, &'static str)],
}

/// Validate every row and compare the WHOLE report with what the row expects.
async fn check_rows(emulator: &Emulator, rows: &[ReportRow]) {
    for row in rows {
        let reply = validate(emulator, row.document, row.policy_type).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: expected HTTP 200, got {} ({})",
            row.case,
            reply.status,
            reply.code()
        );
        let reported = typed_findings(&reply);
        assert_eq!(
            reported,
            expected_findings(row.expected),
            "case {:?}: expected the report {:?}, got {reported:?}",
            row.case,
            row.expected
        );
    }
}

/// The condition block read against the statement around it: what the effect, the services
/// the actions name, the principal type and the operator make of one clause.
const CONDITION_ROWS: &[ReportRow] = &[
    // --- a Deny conditioned on a resource tag, over actions that carry no value for it --
    ReportRow {
        // The recorded case: DynamoDB authorizes on its own condition keys, so a request to
        // one of its actions carries no resource tag and the Deny denies none of them.
        case: "a tag-conditioned Deny on every DynamoDB action",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"dynamodb:*","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/owner":"team-a"}}}]}"#,
        expected: &[(SECURITY_WARNING, DENY_WITH_UNSUPPORTED_TAG)],
    },
    ReportRow {
        // The same rule for another service of the catalog, which the report did not cite:
        // IAM authorizes on `iam:ResourceTag`, not on the global key.
        case: "a tag-conditioned Deny on IAM actions",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":["iam:DeleteRole","iam:TagRole"],"Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/env":"prod"}}}]}"#,
        expected: &[(SECURITY_WARNING, DENY_WITH_UNSUPPORTED_TAG)],
    },
    ReportRow {
        // The remediation the finding recommends: the actions are denied by a statement
        // without the condition key, so the conditioned statement leaves nothing undenied.
        case: "a tag-conditioned Deny beside an unconditioned Deny of the same service",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"dynamodb:ListTables","Resource":"*"},{"Effect":"Deny","Action":"dynamodb:*","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/owner":"team-a"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The unconditioned Deny names another service, so the DynamoDB actions of the
        // conditioned statement are still denied by nothing.
        case: "a tag-conditioned Deny beside an unconditioned Deny of another service",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"s3:GetObject","Resource":"*"},{"Effect":"Deny","Action":"dynamodb:*","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/owner":"team-a"}}}]}"#,
        expected: &[(SECURITY_WARNING, DENY_WITH_UNSUPPORTED_TAG)],
    },
    ReportRow {
        case: "a tag-conditioned Deny on a service the catalog does not name",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"s3:GetObject","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/env":"prod"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The full wildcard reaches every service, so it singles out no prefix for the
        // finding to name.
        case: "a tag-conditioned Deny on every action of every service",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"*","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/env":"prod"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The same condition on a GRANT admits nothing rather than denying nothing, which
        // is the safe direction and draws no finding.
        case: "a tag-conditioned Allow on every DynamoDB action",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:*","Resource":"*","Condition":{"StringEquals":{"aws:ResourceTag/owner":"team-a"}}}]}"#,
        expected: &[],
    },
    // --- a resource policy granting to a service principal --------------------------
    ReportRow {
        case: "a table policy granting a service principal",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog"}]}"#,
        expected: &[(SECURITY_WARNING, RESTRICT_SERVICE_PRINCIPAL)],
    },
    ReportRow {
        // The recorded case: the only guard is a header the caller writes, so the grant is
        // unscoped AND guarded by nothing.
        case: "a service-principal grant scoped by a forgeable header",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"aws:Referer":"https://example.test/"}}}]}"#,
        expected: &[
            (SECURITY_WARNING, RESTRICT_SERVICE_PRINCIPAL),
            (SECURITY_WARNING, UNTRUSTWORTHY_CONDITION_KEY),
        ],
    },
    ReportRow {
        case: "a service-principal grant scoped by the calling account",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"aws:SourceAccount":"123456789012"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        case: "a service-principal grant scoped by the calling resource",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ArnLike":{"aws:SourceArn":"arn:aws:lambda:us-east-1:123456789012:function:loader"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The forgeable-key check is about the key, not about the principal type: another
        // key of the same class, on an account principal, is the same finding.
        case: "an account principal guarded by the caller's user agent",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::123456789012:root"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"aws:UserAgent":"loader/1.0"}}}]}"#,
        expected: &[(SECURITY_WARNING, UNTRUSTWORTHY_CONDITION_KEY)],
    },
    ReportRow {
        case: "a Deny guarded by a forgeable header",
        policy_type: RESOURCE,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":{"AWS":"arn:aws:iam::123456789012:root"},"Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"aws:Referer":"https://example.test/"}}}]}"#,
        expected: &[],
    },
    // --- a clause whose pattern matches everything ----------------------------------
    ReportRow {
        // The recorded case: the lone wildcard matches every partition key, so the clause
        // is met by every request.
        case: "a leading-keys pattern that matches every partition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Query","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringLike":{"dynamodb:LeadingKeys":["*"]}}}]}"#,
        expected: &[(SUGGESTION, REDUNDANT_WILDCARD_KEY)],
    },
    ReportRow {
        case: "a leading-keys pattern that matches one tenant",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Query","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringLike":{"dynamodb:LeadingKeys":["north#*"]}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The same rule for another key under another operator: the check is about the
        // pattern, not about which key carries it.
        case: "a source ARN pattern that matches every source",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Query","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ArnLike":{"aws:SourceArn":"*"}}}]}"#,
        expected: &[(SUGGESTION, REDUNDANT_WILDCARD_KEY)],
    },
    ReportRow {
        // An equality names the literal text, wildcards included, so it is met only by a
        // request whose value IS an asterisk.
        case: "an equality against the literal asterisk",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Query","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"dynamodb:LeadingKeys":"*"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The negated spelling is met by NO request, which is the opposite defect and not
        // this check.
        case: "a negated pattern against every value",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Query","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAnyValue:StringNotLike":{"dynamodb:LeadingKeys":["*"]}}}]}"#,
        expected: &[],
    },
];

/// Each condition clause is read against the effect, the actions and the principal of the
/// statement it is written in, and nothing is reported where the rule says nothing.
#[tokio::test]
async fn the_condition_checks_read_each_clause_against_its_statement() {
    let emulator = Emulator::new();
    check_rows(&emulator, CONDITION_ROWS).await;
}

/// The unsupported-tag finding names the tag key the statement tested and the service
/// prefixes whose actions it names — both read off the document, so neither is a literal
/// the check carries.
#[tokio::test]
async fn the_deny_tag_finding_names_the_tag_key_and_the_service_prefixes() {
    let emulator = Emulator::new();
    // (case, the tag key the document tests, the prefix its actions name)
    let cases = [
        ("every DynamoDB action", "owner", "dynamodb"),
        ("two IAM actions", "env", "iam"),
    ];
    for (case, tag, prefix) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny","Action":"{prefix}:*","Resource":"*","Condition":{{"StringEquals":{{"aws:ResourceTag/{tag}":"team-a"}}}}}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        let expected = format!(
            "Using the effect Deny with the condition key aws:ResourceTag/{tag} and actions \
             for services with the following prefixes can be overly permissive: {prefix}. The \
             actions for the listed services are not denied by this statement. We recommend \
             that you move these actions to a different statement without this condition key."
        );
        let reported = details_of(&reply, DENY_WITH_UNSUPPORTED_TAG, case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the finding to report {expected:?}, got {reported:?}"
        );
    }
}

/// The redundant-key finding names the key and the comparison the clause was written
/// under, read over several clauses so neither is a literal the check carries.
#[tokio::test]
async fn the_redundant_key_finding_names_the_key_and_the_operator_it_read() {
    let emulator = Emulator::new();
    // (case, the operator the clause is written under, the comparison it performs, the key)
    let cases = [
        (
            "a qualified pattern on the leading keys",
            "ForAllValues:StringLike",
            "StringLike",
            "dynamodb:LeadingKeys",
        ),
        (
            "an ARN pattern on the source",
            "ArnLike",
            "ArnLike",
            "aws:SourceArn",
        ),
    ];
    for (case, operator, comparison, condition_key) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"dynamodb:Query","Resource":"{DYNAMODB_TABLE}","Condition":{{"{operator}":{{"{condition_key}":["*"]}}}}}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        let expected = format!(
            "The key {condition_key} in the condition block of {comparison} is redundant \
             because it is always matched. Remove this key to simplify the condition."
        );
        let reported = details_of(&reply, REDUNDANT_WILDCARD_KEY, case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the finding to report {expected:?}, got {reported:?}"
        );
    }
}

/// The resource check reports WHICH field of an ARN is wrong: the missing prefix, the
/// missing account id of a service that owns its resources per account, or a value that is
/// no ARN at all.
#[tokio::test]
async fn the_resource_check_names_the_arn_field_that_is_wrong() {
    let emulator = Emulator::new();
    // (case, the `Resource` entry, the issue code it must be reported under)
    let cases = [
        (
            "a table in an account",
            "arn:aws:dynamodb:us-west-2:123456789012:table/orders",
            None,
        ),
        (
            // The recorded case: nothing owns the table the grant names.
            "a table with an empty account field",
            "arn:aws:dynamodb:us-west-2::table/orders",
            Some(MISSING_ARN_ACCOUNT),
        ),
        (
            // The same rule for a service the report did not cite.
            "a queue with an empty account field",
            "arn:aws:sqs:us-east-1::orders",
            Some(MISSING_ARN_ACCOUNT),
        ),
        (
            // S3 names a bucket without an account, so an empty field is the format.
            "a bucket, whose ARNs carry no account",
            "arn:aws:s3:::reports/*",
            None,
        ),
        (
            "an API stage, whose ARNs carry no account",
            "arn:aws:apigateway:us-east-1::/restapis/abc123/stages/live",
            None,
        ),
        (
            // A wildcard service names services on both sides of the catalog.
            "a wildcard service with an empty account field",
            "arn:aws:*:us-east-1::thing",
            None,
        ),
        (
            // The recorded case: every field is an ARN's but the prefix.
            "an ARN whose prefix is misspelled",
            "arnx:aws:dynamodb:us-west-2:123456789012:table/orders",
            Some(INVALID_ARN_PREFIX),
        ),
        (
            "an ARN whose prefix is in the wrong case",
            "ARN:aws:dynamodb:us-west-2:123456789012:table/orders",
            Some(INVALID_ARN_PREFIX),
        ),
        (
            // Fixing the prefix would still leave it unparseable, so the prefix is not the
            // one thing to fix.
            "a misspelled prefix on an ARN whose account is not an account",
            "arnx:aws:dynamodb:us-west-2:my-account:table/orders",
            Some("INVALID_ARN"),
        ),
        ("a bare name", "orders", Some("INVALID_ARN")),
        (
            "an ARN with no resource",
            "arn:aws:dynamodb:us-west-2:123456789012:",
            Some("INVALID_ARN"),
        ),
        ("the full wildcard", "*", None),
    ];
    for (case, resource, issue_code) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"dynamodb:PutItem","Resource":"{resource}"}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        let expected: Vec<(String, String)> = issue_code
            .map(|issue_code| vec![(ERROR.to_string(), issue_code.to_string())])
            .unwrap_or_default();
        let reported = typed_findings(&reply);
        assert_eq!(
            reported, expected,
            "case {case:?} ({resource}): expected the report {expected:?}, got {reported:?}"
        );
        // The two field-specific findings tell the author which field to change, with the
        // resource the ARN names taken from the ARN itself.
        if issue_code == Some(MISSING_ARN_ACCOUNT) {
            let named = resource
                .splitn(6, ':')
                .last()
                .unwrap_or_else(|| panic!("case {case:?}: the ARN has a resource field"));
            let expected = format!(
                "The resource {named} in the arn is missing an account id. Please provide a 12 \
                 digit account id."
            );
            let reported = details_of(&reply, MISSING_ARN_ACCOUNT, case);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the finding to report {expected:?}, got {reported:?}"
            );
        }
        if issue_code == Some(INVALID_ARN_PREFIX) {
            let expected = "Add the required prefix (arn) to the resource ARN.";
            let reported = details_of(&reply, INVALID_ARN_PREFIX, case);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the finding to report {expected:?}, got {reported:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The checks over the data type a condition OPERATOR requires of its values.
//
// The rule these rows span: IAM's condition operators are typed, so a value the
// operator's own type cannot read is compared to nothing — the clause then binds
// nothing its author meant — and the checks report that as a WARNING naming the type
// the operator requires. The rows differ along what the rule generalises over: the
// three typed operator families, the spellings each family takes (the plain
// comparison, its negation, the `…IfExists` suffix and a set qualifier), the JSON type
// the value is written as, a single value against an array of them, and the operator
// families whose values have no type of their own and so draw nothing.
// ---------------------------------------------------------------------------

/// The issue codes the type checks report, one per data type a value can fail to be.
const TYPE_MISMATCH_DATE: &str = "TYPE_MISMATCH_DATE";
const TYPE_MISMATCH_BOOLEAN: &str = "TYPE_MISMATCH_BOOLEAN";
const TYPE_MISMATCH_NUMBER: &str = "TYPE_MISMATCH_NUMBER";

/// Every code those checks can report, so a case can assert that nothing ELSE hit.
const TYPE_MISMATCH_CODES: &[&str] = &[
    TYPE_MISMATCH_DATE,
    TYPE_MISMATCH_BOOLEAN,
    TYPE_MISMATCH_NUMBER,
];

/// One condition-typing case: a `Condition` block, and the code the values in it draw.
type TypingCase = (&'static str, &'static str, Option<&'static str>);

/// The cases, grouped by the operator family they are about.
const TYPING_CASES: &[TypingCase] = &[
    // --- the date family ---------------------------------------------------------
    (
        "a date bound given a word",
        r#"{"DateLessThan":{"aws:CurrentTime":"someday"}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    (
        "a date bound given an ISO 8601 instant",
        r#"{"DateLessThan":{"aws:CurrentTime":"2024-01-01T00:00:00Z"}}"#,
        None,
    ),
    (
        "a date bound given a calendar date",
        r#"{"DateGreaterThan":{"aws:CurrentTime":"2024-01-01"}}"#,
        None,
    ),
    (
        "a date bound given epoch seconds",
        r#"{"DateEquals":{"aws:CurrentTime":1700000000}}"#,
        None,
    ),
    (
        "a date bound given epoch seconds as text",
        r#"{"DateLessThanEquals":{"aws:CurrentTime":"1700000000"}}"#,
        None,
    ),
    (
        "a negated date comparison given a word",
        r#"{"DateNotEquals":{"aws:CurrentTime":"never"}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    (
        "an IfExists date bound given a word",
        r#"{"DateLessThanIfExists":{"aws:TokenIssueTime":"whenever"}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    (
        "a set-qualified date bound whose list holds one word",
        r#"{"ForAnyValue:DateLessThan":{"aws:CurrentTime":["2024-01-01T00:00:00Z","soon"]}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    (
        "a date bound given a boolean",
        r#"{"DateLessThan":{"aws:CurrentTime":true}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    (
        "a date bound given a spelling that is no point in time",
        r#"{"DateLessThan":{"aws:CurrentTime":"NaN"}}"#,
        Some(TYPE_MISMATCH_DATE),
    ),
    // --- the Bool family ---------------------------------------------------------
    (
        "a Bool condition given an integer",
        r#"{"Bool":{"aws:ViaAWSService":7}}"#,
        Some(TYPE_MISMATCH_BOOLEAN),
    ),
    (
        "a Bool condition given the string true",
        r#"{"Bool":{"aws:ViaAWSService":"true"}}"#,
        None,
    ),
    (
        "a Bool condition given a JSON boolean",
        r#"{"Bool":{"aws:SecureTransport":false}}"#,
        None,
    ),
    (
        "a Bool condition spelled in upper case",
        r#"{"Bool":{"aws:SecureTransport":"TRUE"}}"#,
        None,
    ),
    (
        "a Bool condition given a word",
        r#"{"Bool":{"aws:SecureTransport":"yes"}}"#,
        Some(TYPE_MISMATCH_BOOLEAN),
    ),
    (
        "an IfExists Bool condition given a boolean",
        r#"{"BoolIfExists":{"aws:SecureTransport":"false"}}"#,
        None,
    ),
    // --- the numeric family ------------------------------------------------------
    (
        "a numeric bound given a word",
        r#"{"NumericLessThan":{"aws:EpochTime":"next-century"}}"#,
        Some(TYPE_MISMATCH_NUMBER),
    ),
    (
        "a numeric bound given a JSON number",
        r#"{"NumericLessThan":{"s3:max-keys":10}}"#,
        None,
    ),
    (
        "a numeric bound given a number as text",
        r#"{"NumericEquals":{"s3:max-keys":"5"}}"#,
        None,
    ),
    (
        "a numeric bound given a negative decimal",
        r#"{"NumericLessThanEquals":{"s3:max-keys":"-3.5"}}"#,
        None,
    ),
    (
        "a numeric bound that overflows to infinity",
        r#"{"NumericGreaterThan":{"s3:max-keys":"1e400"}}"#,
        Some(TYPE_MISMATCH_NUMBER),
    ),
    (
        "a numeric bound given a boolean",
        r#"{"NumericLessThan":{"s3:max-keys":true}}"#,
        Some(TYPE_MISMATCH_NUMBER),
    ),
    (
        "a numeric bound given an empty string",
        r#"{"NumericLessThan":{"s3:max-keys":""}}"#,
        Some(TYPE_MISMATCH_NUMBER),
    ),
    // --- the families whose values have no type of their own ----------------------
    (
        "a string comparison, which reads any text",
        r#"{"StringEquals":{"aws:PrincipalOrgID":"o-abc123"}}"#,
        None,
    ),
    (
        "a presence test, which reads no value at all",
        r#"{"Null":{"aws:TokenIssueTime":"true"}}"#,
        None,
    ),
    (
        "an IP address condition",
        r#"{"IpAddress":{"aws:SourceIp":"203.0.113.0/24"}}"#,
        None,
    ),
    (
        "an ARN comparison",
        r#"{"ArnLike":{"aws:PrincipalArn":"arn:aws:iam::123456789012:role/app"}}"#,
        None,
    ),
    (
        "an operator the policy grammar does not define",
        r#"{"Whenever":{"aws:CurrentTime":"someday"}}"#,
        None,
    ),
];

/// An identity policy whose one statement carries `condition`.
fn conditioned_identity_policy(condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"iam:GetRole","Resource":"arn:aws:iam::123456789012:role/app","Condition":{condition}}}]}}"#
    )
}

/// The findings reported under one issue code, in the order they were reported.
fn findings_under<'r>(reply: &'r Reply, issue_code: &str) -> Vec<&'r Value> {
    reply
        .findings()
        .into_iter()
        .filter(|finding| string(finding, "issueCode") == issue_code)
        .collect()
}

/// Assert that `reply` reports the type-mismatch code `expected` exactly once and no other
/// type-mismatch code at all.
fn assert_only_type_mismatch(case: &str, reply: &Reply, expected: Option<&str>) {
    for code in TYPE_MISMATCH_CODES {
        let reported = findings_under(reply, code).len();
        let wanted = usize::from(expected == Some(*code));
        assert_eq!(
            reported,
            wanted,
            "case {case:?}: expected {wanted} {code} finding(s), got {reported} (all codes: {:?})",
            reply.issue_codes()
        );
    }
}

/// Every typed operator family reports a value its own type cannot read, and the families
/// whose values have no type report nothing.
#[tokio::test]
async fn a_condition_value_of_the_wrong_type_is_reported_for_its_operator() {
    let emulator = Emulator::new();
    for (case, condition, expected) in TYPING_CASES {
        let document = conditioned_identity_policy(condition);
        let reply = validate(&emulator, &document, IDENTITY).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_only_type_mismatch(case, &reply, *expected);
        if let Some(code) = expected {
            let finding = reply
                .finding(code)
                .unwrap_or_else(|| panic!("case {case:?}: the {code} finding is reported"));
            assert_eq!(
                string(finding, "findingType"),
                WARNING,
                "case {case:?}: expected {code} to be reported as a {WARNING}, got {:?}",
                string(finding, "findingType")
            );
        }
    }
}

/// The DynamoDB keys whose value set the service defines, and the action a leading-keys
/// condition does not bound: one table over the effect, the action and the value.
const DYNAMODB_KEY_ROWS: &[ReportRow] = &[
    ReportRow {
        // The recorded case: the condition key takes only the two values, so the per-index
        // detail the API member also accepts matches no request here.
        case: "a per-index capacity condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"dynamodb:ReturnConsumedCapacity":"INDEXES"}}}]}"#,
        expected: &[(ERROR, INVALID_RETURN_CONSUMED_CAPACITY)],
    },
    ReportRow {
        case: "a total capacity condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"dynamodb:ReturnConsumedCapacity":"TOTAL"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        case: "a capacity condition asking for no report",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"dynamodb:ReturnConsumedCapacity":"NONE"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // A pattern that one of the values matches admits a request, so there is nothing
        // dead about it.
        case: "a capacity pattern that matches a value the key holds",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringLike":{"dynamodb:ReturnConsumedCapacity":"TOT*"}}}]}"#,
        expected: &[],
    },
    ReportRow {
        case: "a capacity list holding one value the key cannot hold",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"StringEquals":{"dynamodb:ReturnConsumedCapacity":["TOTAL","INDEXES"]}}}]}"#,
        expected: &[(ERROR, INVALID_RETURN_CONSUMED_CAPACITY)],
    },
    ReportRow {
        // The recorded case: the scan beside the condition reads every partition the
        // condition was written to keep out.
        case: "a Query and Scan grant under a leading-keys condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["dynamodb:Query","dynamodb:Scan"],"Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringEquals":{"dynamodb:LeadingKeys":["tenant-1"]}}}]}"#,
        expected: &[(WARNING, SCAN_BYPASSES_LEADING_KEYS)],
    },
    ReportRow {
        // The recorded twin: a query addresses the partition it names, so the condition
        // bounds it.
        case: "a Query-only grant under a leading-keys condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["dynamodb:Query"],"Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringEquals":{"dynamodb:LeadingKeys":["tenant-1"]}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // A wildcard action names the scan too.
        case: "a grant of every DynamoDB action under a leading-keys condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:*","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringEquals":{"dynamodb:LeadingKeys":["tenant-1"]}}}]}"#,
        expected: &[(WARNING, SCAN_BYPASSES_LEADING_KEYS)],
    },
    ReportRow {
        case: "a denied Scan under a leading-keys condition",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":["dynamodb:Query","dynamodb:Scan"],"Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringEquals":{"dynamodb:LeadingKeys":["tenant-1"]}}}]}"#,
        expected: &[],
    },
    ReportRow {
        // The clause lists nothing but the wildcard, so it bounds no partition and the
        // scan reaches nothing the rest of the statement did not already allow.
        case: "a Scan grant whose leading keys are not bounded",
        policy_type: IDENTITY,
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:Scan","Resource":"arn:aws:dynamodb:us-east-1:123456789012:table/catalog","Condition":{"ForAllValues:StringEquals":{"dynamodb:LeadingKeys":["*"]}}}]}"#,
        expected: &[],
    },
];

/// The capacity key is read against the values DynamoDB defines for it, and a leading-keys
/// restriction is read against the actions whose request carries no leading keys.
#[tokio::test]
async fn the_dynamodb_capacity_and_leading_key_checks_read_each_key_against_the_action() {
    let emulator = Emulator::new();
    check_rows(&emulator, DYNAMODB_KEY_ROWS).await;
}

/// What those two findings TELL the author: the capacity finding names the value it read
/// and the two values the key holds, and the scan finding names the action and the key
/// whose condition does not bound it.
#[tokio::test]
async fn the_dynamodb_capacity_and_scan_findings_name_what_they_read() {
    let emulator = Emulator::new();
    for value in ["INDEXES", "indexes", "ALL"] {
        let case = format!("a capacity condition of {value}");
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"{DYNAMODB_TABLE}","Condition":{{"StringEquals":{{"dynamodb:ReturnConsumedCapacity":"{value}"}}}}}}]}}"#
        );
        let reply = validate(&emulator, &document, IDENTITY).await;
        let expected = format!(
            "The value for dynamodb:ReturnConsumedCapacity is not valid. Update {value} to \
             either TOTAL or NONE."
        );
        let reported = details_of(&reply, INVALID_RETURN_CONSUMED_CAPACITY, &case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the finding to report {expected:?}, got {reported:?}"
        );
    }

    let document = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":["dynamodb:Query","dynamodb:Scan"],"Resource":"{DYNAMODB_TABLE}","Condition":{{"ForAllValues:StringEquals":{{"dynamodb:LeadingKeys":["tenant-1"]}}}}}}]}}"#
    );
    let reply = validate(&emulator, &document, IDENTITY).await;
    let case = "a Query and Scan grant under a leading-keys condition";
    let reported = details_of(&reply, SCAN_BYPASSES_LEADING_KEYS, case);
    for named in ["dynamodb:Scan", "dynamodb:LeadingKeys"] {
        assert!(
            reported.contains(named),
            "case {case:?}: expected the finding to name {named:?}, got {reported:?}"
        );
    }
}

/// The sentence each type-mismatch finding carries, and where it points.
///
/// The boolean and numeric sentences name the condition operator as the REQUEST spells it,
/// and every finding is located at the value the check read, not at the statement.
#[tokio::test]
async fn the_type_mismatch_finding_names_the_operator_and_points_at_the_value() {
    let emulator = Emulator::new();
    // (case, condition, issue code, the sentence, the document text the span covers, the
    // condition key the value stands under)
    let cases = [
        (
            "a date bound given a word",
            r#"{"DateLessThan":{"aws:CurrentTime":"someday"}}"#,
            TYPE_MISMATCH_DATE,
            "The date condition operator is used with an invalid value. Specify a valid date using YYYY-MM-DD or other ISO 8601 date/time format.",
            "\"someday\"",
            "aws:CurrentTime",
        ),
        (
            "a Bool condition given an integer",
            r#"{"Bool":{"aws:ViaAWSService":7}}"#,
            TYPE_MISMATCH_BOOLEAN,
            "Add a valid Boolean value (true or false) for the condition operator Bool.",
            "7",
            "aws:ViaAWSService",
        ),
        (
            // The operator in the sentence is the one the request carries, suffix and all.
            "an IfExists Bool condition given a word",
            r#"{"BoolIfExists":{"aws:ViaAWSService":"maybe"}}"#,
            TYPE_MISMATCH_BOOLEAN,
            "Add a valid Boolean value (true or false) for the condition operator BoolIfExists.",
            "\"maybe\"",
            "aws:ViaAWSService",
        ),
        (
            "a numeric bound given a word",
            r#"{"NumericLessThan":{"aws:EpochTime":"next-century"}}"#,
            TYPE_MISMATCH_NUMBER,
            "Add a valid numeric value for the condition operator NumericLessThan.",
            "\"next-century\"",
            "aws:EpochTime",
        ),
    ];
    for (case, condition, code, sentence, covered, condition_key) in cases {
        let document = conditioned_identity_policy(condition);
        let reply = validate(&emulator, &document, IDENTITY).await;
        let finding = reply.finding(code).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {code} finding, got {:?}",
                reply.issue_codes()
            )
        });
        assert_eq!(
            string(finding, "findingDetails"),
            sentence,
            "case {case:?}: expected the {code} sentence {sentence:?}, got {:?}",
            string(finding, "findingDetails")
        );
        let locations = finding
            .get("locations")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: locations is a required member"));
        assert_eq!(
            locations.len(),
            1,
            "case {case:?}: expected one location, got {locations:?}"
        );
        // The operator is read off the row's own `Condition` text, so the expected path is
        // not a second copy of it.
        let operator = condition
            .split('"')
            .nth(1)
            .unwrap_or_else(|| panic!("case {case:?}: the Condition names an operator"));
        assert_eq!(
            locations[0].get("path"),
            Some(&json!([
                {"key": "Statement"},
                {"index": 0},
                {"key": "Condition"},
                {"key": operator},
                {"key": condition_key},
            ])),
            "case {case:?}: expected the path of the value, got {:?}",
            locations[0].get("path")
        );
        let span = locations[0].get("span").expect("a span");
        assert_eq!(
            slice(&document, span),
            covered,
            "case {case:?}: expected the span to cover {covered:?}, got {:?}",
            slice(&document, span)
        );
    }
}

/// The same rule in a role trust policy, which is validated as a resource policy of the
/// `AWS::IAM::AssumeRolePolicyDocument` resource type.
#[tokio::test]
async fn a_trust_policy_is_checked_for_condition_value_types_too() {
    let emulator = Emulator::new();
    let cases: &[TypingCase] = &[
        (
            "an epoch bound given a word",
            r#"{"NumericLessThan":{"aws:EpochTime":"next-century"}}"#,
            Some(TYPE_MISMATCH_NUMBER),
        ),
        (
            "an epoch bound given a number",
            r#"{"NumericLessThan":{"aws:EpochTime":1700000000}}"#,
            None,
        ),
        (
            "a date bound given a word",
            r#"{"DateLessThan":{"aws:CurrentTime":"someday"}}"#,
            Some(TYPE_MISMATCH_DATE),
        ),
        (
            "a Bool condition given an integer",
            r#"{"Bool":{"aws:ViaAWSService":7}}"#,
            Some(TYPE_MISMATCH_BOOLEAN),
        ),
    ];
    for (case, condition, expected) in cases {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":"ec2.amazonaws.com"}},"Action":"sts:AssumeRole","Condition":{condition}}}]}}"#
        );
        let reply = validate_with(
            &emulator,
            json!({
                "policyDocument": document,
                "policyType": RESOURCE,
                "validatePolicyResourceType": "AWS::IAM::AssumeRolePolicyDocument",
            }),
            "",
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            reply.status,
            reply.code()
        );
        assert_only_type_mismatch(case, &reply, *expected);
    }
}

