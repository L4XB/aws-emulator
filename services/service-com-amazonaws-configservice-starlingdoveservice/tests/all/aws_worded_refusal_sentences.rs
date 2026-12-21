// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusals a request-validation failure and an unresolvable
//! identifier answer, on the wire.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded call:
//!
//! 1. a clause about a member carrying a Config RULE NAME advertises this service's own
//!    rendering of the `@pattern` that shape declares (`.*\S.*`) and never the model's
//!    spelling of it (`\S`), wherever such a member travels — directly on an input and
//!    inside a filter — while the ELEMENT set of a list of those names nests the character
//!    rule (`[A-Za-z0-9_-]+`) instead;
//! 2. a refusal of the STORED QUERY surface — the one Config states from its own request
//!    validation — names each member as the MODEL declares it (`MaxResults`, `Tags`,
//!    `QueryName`), never the lowerCamel path the protocol boundary reports;
//! 3. a clause of that surface quotes a list of modelled structures element by element, each
//!    element printed as the AWS SDKs print a modelled structure
//!    (`Tag(key=<key>, value=<value>)`) over the members the request SET, so the caller reads
//!    back the tags it sent;
//! 4. an operation that models NO not-found error refuses a `ResourceEvaluationId` it cannot
//!    resolve as an id that is not valid, with a fixed sentence that does not echo the id,
//!    while the operation that models one still reports the missing execution and quotes it;
//! 5. the service's own fixed sentences are the ones it states: for a resource-ID filter sent
//!    without the resource-TYPE filter, for an external evaluation whose resource type is not
//!    the account type, for a compliance type a delivery may not carry, and for a call on a
//!    Config rule an AWS service owns.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::ComAmazonawsConfigserviceStarlingdoveserviceState as ConfigState;

use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, Emulator};
use crate::external_evaluation::put_process_check_rule;

/// The expression Config advertises at a MEMBER carrying a Config rule name: its own
/// rendering of the `@pattern` the shape declares (`smithy_query(query="shape",
/// shape="ConfigRuleName")`: `@length` 1..128 and `@pattern` `\S`), which is why this suite
/// pins both halves — the expression stated, and the model's own spelling never stated.
const RULE_NAME_EXPRESSION: &str = r".*\S.*";

/// The expression the ELEMENT set of a collection of those names nests instead: the
/// characters Config writes rule names with.
const RULE_NAME_ELEMENT_EXPRESSION: &str = "[A-Za-z0-9_-]+";

/// The spelling that same shape declares, which no clause advertises.
const RULE_NAME_PLACEHOLDER: &str = "\\S";

/// The one `ComplianceResourceType` an external evaluation may name
/// (`ExternalEvaluation$ComplianceResourceType`: "Config accepts `AWS::::Account` resource
/// type").
const ACCOUNT: &str = "AWS::::Account";

/// The `ComplianceType` Config derives for a rule it could not evaluate and never accepts
/// from a delivery (`Evaluation$ComplianceType`).
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// The only `EvaluationMode` a resource evaluation runs in
/// (`StartResourceEvaluationRequest$EvaluationMode`).
const PROACTIVE: &str = "PROACTIVE";

/// The status, error code and message of a refused call.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation}: expected the refusal to carry a message, got {parsed}"))
        .to_string();
    (status, code, message)
}

#[tokio::test]
async fn a_rule_name_clause_advertises_configs_rendering_of_the_shapes_pattern() {
    // Rows differ along where the member carrying a rule name sits — directly on an input,
    // inside a filter structure, inside the wrapper a write takes, and as an element of a
    // list of them — along which operation refuses it, and along the value sent: one that
    // breaks the pattern alone and one that breaks the length bound with it. The element of
    // a LIST is stated as the whole set an element has to satisfy, which nests the character
    // rule rather than the member's own rendering.
    let cases: [(&str, &str, Value, &str); 6] = [
        (
            "a filter naming a rule, empty",
            "DescribeAggregateComplianceByConfigRules",
            json!({
                "ConfigurationAggregatorName": "org-wide",
                "Filters": { "ConfigRuleName": "" },
            }),
            RULE_NAME_EXPRESSION,
        ),
        (
            "a filter naming a rule, whitespace only",
            "DescribeAggregateComplianceByConfigRules",
            json!({
                "ConfigurationAggregatorName": "org-wide",
                "Filters": { "ConfigRuleName": " " },
            }),
            RULE_NAME_EXPRESSION,
        ),
        (
            "a delete naming the rule directly",
            "DeleteConfigRule",
            json!({ "ConfigRuleName": " " }),
            RULE_NAME_EXPRESSION,
        ),
        (
            "a delivery naming the rule directly",
            "PutExternalEvaluation",
            json!({
                "ConfigRuleName": "  ",
                "ExternalEvaluation": {
                    "ComplianceResourceType": ACCOUNT,
                    "ComplianceResourceId": emulator_server::emulator_account_id(),
                    "ComplianceType": "COMPLIANT",
                    "OrderingTimestamp": 1_767_225_600,
                },
            }),
            RULE_NAME_EXPRESSION,
        ),
        (
            "a remediation read naming the rule directly",
            "DescribeRemediationExecutionStatus",
            json!({ "ConfigRuleName": " " }),
            RULE_NAME_EXPRESSION,
        ),
        (
            "an element of a list of rule names",
            "DescribeComplianceByConfigRule",
            json!({ "ConfigRuleNames": [" ", "well-formed"] }),
            RULE_NAME_ELEMENT_EXPRESSION,
        ),
    ];

    let emulator = Emulator::new();
    for (case, operation, body, advertised) in cases {
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException from {operation}, got {status} \
             {code:?} with {message:?}"
        );
        let expected = format!("Member must satisfy regular expression pattern: {advertised}");
        assert!(
            message.contains(&expected),
            "case {case:?}: expected the clause to state {expected:?}, got {message:?}"
        );
        let placeholder = format!("Member must satisfy regular expression pattern: {RULE_NAME_PLACEHOLDER}");
        assert!(
            !message.contains(&placeholder),
            "case {case:?}: the model's own spelling is not what a clause advertises, got \
             {message:?}"
        );
    }

    // The control: a well-formed rule name is not refused for its characters, so the rows
    // above are refused for what they carried.
    let (status, _, message) = refusal(
        &emulator,
        "DeleteConfigRule",
        &json!({ "ConfigRuleName": "well-formed_rule-1" }),
    )
    .await;
    assert!(
        !message.contains("regular expression pattern"),
        "case \"a well-formed name\": expected no pattern clause, got {status} {message:?}"
    );
}

#[tokio::test]
async fn the_stored_query_surface_names_members_as_the_model_declares_them() {
    // Rows differ along which stored-query operation refuses, which of its members the
    // request broke (a page size, a name, a tag list), and which bound it broke. The
    // declared names come from `smithy_query(query="operation",
    // operation="ListStoredQueries,GetStoredQuery,DeleteStoredQuery,PutStoredQuery")`.
    let cases: [(&str, &str, Value, &str, &str); 6] = [
        (
            "a page size one past the ceiling",
            "ListStoredQueries",
            json!({ "MaxResults": 101 }),
            "Value '101' at 'MaxResults'",
            "Member must have value less than or equal to 100",
        ),
        (
            "a page size far past the ceiling",
            "ListStoredQueries",
            json!({ "MaxResults": 1000 }),
            "Value '1000' at 'MaxResults'",
            "Member must have value less than or equal to 100",
        ),
        (
            "a page size below the floor",
            "ListStoredQueries",
            json!({ "MaxResults": -1 }),
            "Value '-1' at 'MaxResults'",
            "Member must have value greater than or equal to 0",
        ),
        (
            "a read naming a query the pattern does not admit",
            "GetStoredQuery",
            json!({ "QueryName": "not a query name" }),
            "Value 'not a query name' at 'QueryName'",
            "Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_]+$",
        ),
        (
            "a delete naming a query past the length maximum",
            "DeleteStoredQuery",
            json!({ "QueryName": "q".repeat(65) }),
            "at 'QueryName'",
            "Member must have length less than or equal to 64",
        ),
        (
            "a write whose wrapped query name is empty",
            "PutStoredQuery",
            json!({ "StoredQuery": { "QueryName": "" } }),
            "Value '' at 'QueryName'",
            "Member must have length greater than or equal to 1",
        ),
    ];

    let emulator = Emulator::new();
    for (case, operation, body, subject, requirement) in cases {
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException from {operation}, got {status} \
             {code:?} with {message:?}"
        );
        let clause = format!("{subject} failed to satisfy constraint: {requirement}");
        assert!(
            message.contains(&clause),
            "case {case:?}: expected the clause {clause:?}, got {message:?}"
        );
        // The boundary's lowerCamel spelling of the same member names nothing the caller
        // sent, so it appears nowhere.
        for lower_camel in ["'maxResults'", "'queryName'", "'tags'", "'storedQuery."] {
            assert!(
                !message.contains(lower_camel),
                "case {case:?}: expected the declared member name rather than {lower_camel}, \
                 got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_stored_query_tag_clause_quotes_the_tags_the_request_sent() {
    // Rows differ along how many tags past the maximum the write carried and along what the
    // keys and values are, because the clause prints the tags THEMSELVES: the bound is the
    // model's (`smithy_query(query="shape", shape="TagsList")`: `@length` 0..50).
    let cases: [(&str, usize, &str, &str); 3] = [
        ("one tag past the maximum", 51, "label", "value"),
        ("ten tags past the maximum", 60, "k", "v"),
        ("one past it, with empty values", 51, "label", ""),
    ];

    let emulator = Emulator::new();
    for (case, count, key_prefix, value) in cases {
        let tags: Vec<Value> = (0..count)
            .map(|index| json!({ "Key": format!("{key_prefix}-{index:02}"), "Value": value }))
            .collect();
        let body = json!({
            "StoredQuery": { "QueryName": "tagged-query", "Expression": "SELECT resourceId" },
            "Tags": tags,
        });
        let (status, code, message) = refusal(&emulator, "PutStoredQuery", &body).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code:?} with \
             {message:?}"
        );
        let printed: Vec<String> = (0..count)
            .map(|index| format!("Tag(key={key_prefix}-{index:02}, value={value})"))
            .collect();
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'Tags' failed to satisfy constraint: \
             Member must have length less than or equal to 50",
            printed.join(", ")
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the submitted tags quoted, got {message:?}"
        );
        // The object identity Config prints for an element refused at the protocol boundary
        // is not what this surface's own validation prints.
        assert!(
            !message.contains("com.amazonaws"),
            "case {case:?}: expected the tags themselves rather than internal shape \
             identifiers, got {message:?}"
        );
    }

    // The control: a tag list INSIDE the bound is stored, so the rows above are refused for
    // how many tags they carried.
    let within: Vec<Value> = (0..50)
        .map(|index| json!({ "Key": format!("k-{index:02}"), "Value": "v" }))
        .collect();
    let stored = emulator
        .ok(
            "PutStoredQuery",
            &json!({
                "StoredQuery": { "QueryName": "tagged-query", "Expression": "SELECT resourceId" },
                "Tags": within,
            }),
        )
        .await;
    assert!(
        stored["QueryArn"].as_str().is_some_and(|arn| arn.contains("stored-query/tagged-query/")),
        "case \"a tag list inside the bound\": expected the query to be stored, got {stored}"
    );
}

#[tokio::test]
async fn an_unresolvable_resource_evaluation_id_is_refused_as_invalid() {
    // Rows span the ids the member admits (`ResourceEvaluationId`: `@length` 1..128, no
    // pattern): the shortest one, one of the length maximum, one of another form entirely,
    // and a well-formed uuid no execution was started under.
    let ids: [(&str, String); 4] = [
        ("the shortest id the member admits", "e".to_string()),
        ("an id of the length maximum", "e".repeat(128)),
        ("an id of another form", "no-such-evaluation".to_string()),
        (
            "a well-formed id nothing holds",
            "11111111-2222-4333-8444-555555555555".to_string(),
        ),
    ];

    /// The fixed sentence the read that models no not-found error answers, written out here
    /// rather than read from the crate's own constant so this suite PINS it.
    const NOT_VALID: &str =
        "The provided Resource Evaluation ID is not valid. Provide a valid request and try again.";

    let emulator = Emulator::new();
    for (case, id) in &ids {
        let (status, code, message) = refusal(
            &emulator,
            "GetComplianceDetailsByResource",
            &json!({ "ResourceEvaluationId": id }),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "InvalidParameterValueException", NOT_VALID),
            "case {case:?}: expected the invalid-id refusal, got {status} {code:?} with \
             {message:?}"
        );
        // The sentence is the same for every id, so it carries none of them: a caller
        // reading it back finds nothing of what it sent.

        // The read that DOES model a not-found error reports the missing execution instead,
        // and quotes the id the request carried.
        let (status, code, message) = refusal(
            &emulator,
            "GetResourceEvaluationSummary",
            &json!({ "ResourceEvaluationId": id }),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "ResourceNotFoundException",
                format!("Provided ResourceEvaluationId {id} not found.").as_str()
            ),
            "case {case:?}: expected the not-found refusal, got {status} {code:?} with \
             {message:?}"
        );
    }

    // The control: the id of an execution this account DID start is served, so the refusals
    // above are about the id resolving to nothing.
    let started = emulator
        .ok(
            "StartResourceEvaluation",
            &json!({
                "ResourceDetails": {
                    "ResourceId": "bucket-under-test",
                    "ResourceType": "AWS::S3::Bucket",
                    "ResourceConfiguration": json!({ "BucketName": "bucket-under-test" }).to_string(),
                },
                "EvaluationMode": PROACTIVE,
            }),
        )
        .await;
    let id = started["ResourceEvaluationId"]
        .as_str()
        .unwrap_or_else(|| panic!("a started execution must be reported under an id, got {started}"))
        .to_string();
    let served = emulator
        .ok(
            "GetComplianceDetailsByResource",
            &json!({ "ResourceEvaluationId": id }),
        )
        .await;
    assert!(
        served["EvaluationResults"].is_array(),
        "case \"an execution this account started\": expected the read to be served, got {served}"
    );
}

#[tokio::test]
async fn the_services_own_fixed_sentences_are_the_ones_it_states() {
    /// The sentence a resource-ID filter sent without the resource-TYPE filter is refused
    /// with, written out here rather than read from the crate's own constant.
    const RESOURCE_TYPE_FILTER: &str = "Resource type filter is mandatory to use resource ID filter";
    /// The sentence an external evaluation naming another resource type is refused with.
    const NOT_THE_ACCOUNT_TYPE: &str = "The compliance resource type provided in the external \
                                        evaluation does not match with the AWS Account type";
    /// The sentence a delivery carrying a compliance type it may not carry is refused with.
    const TYPE_NOT_ALLOWED: &str = "The provided compliance type is not allowed. The valid values \
                                    allowed are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. \
                                    Provide a valid compliance type.";

    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    put_process_check_rule(&emulator, "process-check").await;
    emulator.ok("PutConfigRule", &managed_rule("owned-rule")).await;
    {
        // A rule an AWS service created, seeded through the crate's own store seam: no
        // operation of this API mints `CreatedBy` for a caller.
        let state = emulator.engine.state::<ConfigState>();
        let mut store = state.lock();
        let rule = store
            .config_rules
            .get_mut("owned-rule")
            .expect("the rule was created through PutConfigRule");
        rule.created_by = Some("config-conforms.amazonaws.com".to_string());
    }

    // Rows differ along which refusal they ask for and along what varies within it: how
    // many resource ids a filter carries, which resource type an evaluation names, where in
    // a delivery the disallowed compliance type sits, and which call acts on an owned rule.
    let cases: [(&str, &str, Value, &str, &str); 9] = [
        (
            "one resource id with no type filter",
            "GetConformancePackComplianceDetails",
            json!({
                "ConformancePackName": "any-pack",
                "Filters": { "ResourceIds": ["bucket-1"] },
            }),
            "InvalidParameterValueException",
            RESOURCE_TYPE_FILTER,
        ),
        (
            "three resource ids with no type filter",
            "GetConformancePackComplianceDetails",
            json!({
                "ConformancePackName": "any-pack",
                "Filters": { "ResourceIds": ["bucket-1", "bucket-2", "bucket-3"] },
            }),
            "InvalidParameterValueException",
            RESOURCE_TYPE_FILTER,
        ),
        (
            "resource ids beside a rule-name filter, with no type filter",
            "GetConformancePackComplianceDetails",
            json!({
                "ConformancePackName": "any-pack",
                "Filters": { "ResourceIds": ["bucket-1"], "ConfigRuleNames": ["only-rule"] },
            }),
            "InvalidParameterValueException",
            RESOURCE_TYPE_FILTER,
        ),
        (
            "an evaluation of a bucket",
            "PutExternalEvaluation",
            external_evaluation("AWS::S3::Bucket", "bucket-1", "COMPLIANT"),
            "InvalidParameterValueException",
            NOT_THE_ACCOUNT_TYPE,
        ),
        (
            "an evaluation of a volume",
            "PutExternalEvaluation",
            external_evaluation("AWS::EC2::Volume", "vol-0123456789abcdef0", "NON_COMPLIANT"),
            "InvalidParameterValueException",
            NOT_THE_ACCOUNT_TYPE,
        ),
        (
            "a delivery whose only evaluation carries the derived type",
            "PutEvaluations",
            delivery(&[INSUFFICIENT_DATA], false),
            "InvalidParameterValueException",
            TYPE_NOT_ALLOWED,
        ),
        (
            "a delivery carrying it after an accepted one",
            "PutEvaluations",
            delivery(&["COMPLIANT", INSUFFICIENT_DATA], false),
            "InvalidParameterValueException",
            TYPE_NOT_ALLOWED,
        ),
        (
            "a TEST delivery carrying it",
            "PutEvaluations",
            delivery(&[INSUFFICIENT_DATA], true),
            "InvalidParameterValueException",
            TYPE_NOT_ALLOWED,
        ),
        (
            "a delete of the verdicts of a rule a service owns",
            "DeleteEvaluationResults",
            json!({ "ConfigRuleName": "owned-rule" }),
            "AccessDeniedException",
            "An AWS service owns ServiceLinkedConfigRule. You do not have permissions to take \
             action on this rule.",
        ),
    ];

    for (case, operation, body, expected_code, expected_message) in cases {
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, expected_code, expected_message),
            "case {case:?}: expected 400 {expected_code} with {expected_message:?}, got \
             {status} {code:?} with {message:?}"
        );
    }

    // The controls: the same filter WITH its resource type, an evaluation of the account,
    // and a delivery of an accepted compliance type are all served — so each refusal above
    // is about the one thing its row varied.
    let (status, code, message) = refusal(
        &emulator,
        "GetConformancePackComplianceDetails",
        &json!({
            "ConformancePackName": "any-pack",
            "Filters": { "ResourceIds": ["bucket-1"], "ResourceType": "AWS::S3::Bucket" },
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "NoSuchConformancePackException"),
        "case \"a complete filter\": expected the read to get past the filter check, got \
         {status} {code:?} with {message:?}"
    );
    emulator
        .ok(
            "PutExternalEvaluation",
            &external_evaluation(
                ACCOUNT,
                emulator_server::emulator_account_id(),
                "NON_COMPLIANT",
            ),
        )
        .await;
    let answered = emulator
        .ok("PutEvaluations", &delivery(&["COMPLIANT"], true))
        .await;
    assert_eq!(
        answered["FailedEvaluations"],
        json!([]),
        "case \"a delivery of an accepted type\": expected it to be served, got {answered}"
    );
}

/// A `PutExternalEvaluation` body delivering `compliance` for the resource `resource_type`
/// and `resource_id` of the process check rule this suite creates.
fn external_evaluation(resource_type: &str, resource_id: &str, compliance: &str) -> Value {
    json!({
        "ConfigRuleName": "process-check",
        "ExternalEvaluation": {
            "ComplianceResourceType": resource_type,
            "ComplianceResourceId": resource_id,
            "ComplianceType": compliance,
            "OrderingTimestamp": 1_767_225_600,
        },
    })
}

/// A `PutEvaluations` body carrying one evaluation per compliance type in `types`.
fn delivery(types: &[&str], test_mode: bool) -> Value {
    let evaluations: Vec<Value> = types
        .iter()
        .enumerate()
        .map(|(index, compliance)| {
            json!({
                "ComplianceResourceType": "AWS::S3::Bucket",
                "ComplianceResourceId": format!("bucket-{index}"),
                "ComplianceType": compliance,
                "OrderingTimestamp": 1_767_225_600,
            })
        })
        .collect();
    json!({
        "Evaluations": evaluations,
        "ResultToken": "a-token-config-did-not-mint",
        "TestMode": test_mode,
    })
}
