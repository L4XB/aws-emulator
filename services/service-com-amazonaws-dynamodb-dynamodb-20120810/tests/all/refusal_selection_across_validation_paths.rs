// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a request that breaks several rules at once earns, and what each of those
//! sentences states — six rules, each over a TABLE of inputs rather than one recorded request.
//!
//! RULE 1 — the legacy member that COMBINES the entries of a condition map says how that map
//! is read ("A logical operator to apply to the conditions" — `ConditionalOperator`, whose
//! only values are `AND` and `OR`:
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")`), so a
//! request that sends it beside a map holding ONE condition has given it nothing to combine
//! and is refused by that arity rule — in preference to a value-set finding about the
//! parameters the rule is about (the member's own value, and the comparator of one of the
//! map's entries), because those are the parameters the caller has to change whatever values
//! they carry. The rows span the five operations that carry the member, which map each
//! combines, and which of the condition parameters is out of its set; the contrasts are a map
//! with entries to combine (where the member's own value is what is reported) and a value-set
//! finding about a member this rule says nothing about (where the validator's clause stands).
//!
//! RULE 2 — a key attribute of a SECONDARY index that `AttributeDefinitions` declares nothing
//! for is reported as the undefined key it is, ahead of a definition no schema of the table
//! uses: the schema is what the index could not be built from, while an unused definition is a
//! declaration the caller may simply drop. The rows span both index kinds, which element of
//! the index key is undefined, and whether the same request also leaves a definition unused;
//! the contrast is a declaration whose index keys are all defined and whose definitions are
//! not all used, which earns the unused-definition sentence.
//!
//! RULE 3 — a table created in the ON-DEMAND capacity mode starts at the throughput the
//! Developer Guide's "on-demand capacity mode" page states for a new table (12,000 read units
//! per second and 4,000 write units per second —
//! `crate::DEFAULT_WARM_READ_UNITS_PER_SECOND`/`..._WRITE_...`), so a `WarmThroughput` member
//! asking for less than that is refused as an invalid parameter value, before any table is
//! minted. The rows span which member is below, the member left out, both bounds of the pair
//! and the provisioned capacity mode, which keeps its own capacity warm instead.
//!
//! RULE 4 — a numeric literal a statement spells whose magnitude falls outside the stored
//! number range is refused as the VALUE rule it breaks, with the document path of the literal
//! behind it — at both ends of that range, and never as a parse defect: the statement reads
//! perfectly well, it merely spells a number this service cannot store. The rows span both
//! ends of the range and where the literal stands (a top-level value, a value nested in a
//! document, an element of a list, the operand of a `WHERE` comparison).
//!
//! RULE 5 — a single-item PartiQL write addresses the ONE item its key names, so its `WHERE`
//! clause may state at most ONE condition on each key attribute; a second is refused, naming
//! that attribute. The rows span the verb, which key attribute is stated twice and the FORM
//! the second condition takes; the contrast is a clause stating one condition per key and
//! several on a non-key attribute, which is served.
//!
//! RULE 6 — the sentence a text that denotes no number earns names that text behind the one
//! separator the template carries, on every surface that reads one: the sentence and the `: `
//! separator are the fixed half and the text is the variable half, so a request that sent no
//! characters at all leaves the message ending in that separator. The rows span the forms the
//! text takes and the batched and transactional surfaces it arrives through.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and every rule carries a control that is SERVED, so none of them passes by
//! refusing everything.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{
    DEFAULT_WARM_READ_UNITS_PER_SECOND, DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
};

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, reported_lists, sorted_names,
};
use crate::table_items::create_active_table;

/// The envelope the single-item WRITES state a clause inside, and the reads state none.
const ENVELOPE: &str = "1 validation error detected: ";

/// The lead-in every parameter-value refusal of this service carries.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// The message `request` is refused with, asserted a 400 `ValidationException` first so any
/// other answer is reported as itself.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected a 400 ValidationException, got {status} with \
         {body}"
    );
    message(&body)
}

// ===========================================================================
// RULE 1 — the map the combining member was sent with
// ===========================================================================

/// The table rule 1 drives: a composite key, plus the non-key attributes its condition maps
/// name.
const CONDITIONS_TABLE: &str = "RefusalSelectionConditions";

/// The arity sentence a map of exactly one condition earns, which is fixed text.
const NEEDS_TWO: &str =
    "ConditionalOperator can only be used when Filter or Expected has two or more elements";

/// One `ExpectedAttributeValue`/`Condition` entry per attribute named, each asking that the
/// attribute be ABSENT, with `comparator` naming the comparison where the row states one.
fn condition_entries(names: &[&str], comparator: Option<&str>) -> Value {
    let mut map = serde_json::Map::new();
    for name in names {
        let entry = match comparator {
            Some(comparator) => json!({"ComparisonOperator": comparator}),
            None => json!({"Exists": false}),
        };
        map.insert((*name).to_string(), entry);
    }
    Value::Object(map)
}

/// One `Condition` entry per attribute named, for the filter maps of the two paged reads,
/// whose entries state a comparison rather than an expectation.
fn filter_entries(names: &[&str], comparator: &str) -> Value {
    let mut map = serde_json::Map::new();
    for name in names {
        map.insert(
            (*name).to_string(),
            json!({"ComparisonOperator": comparator}),
        );
    }
    Value::Object(map)
}

#[tokio::test]
async fn the_combining_member_is_refused_by_the_map_it_combines_before_any_value_set() {
    let router = emulator();
    create_active_table(
        &router,
        CONDITIONS_TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "S")],
    )
    .await;

    let enveloped = format!("{ENVELOPE}{NEEDS_TWO}");
    // Each row: the case, the operation, the request, and the whole message it earns. The
    // rows vary the operation, the map the member would have combined, which condition
    // parameter is outside its set (the member itself, one entry's comparator, or both) and
    // the envelope the operation states its clause in.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a DeleteItem whose operator is outside its set beside one expectation",
            "DeleteItem",
            json!({"TableName": CONDITIONS_TABLE,
                   "Key": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
                   "ConditionalOperator": "Q",
                   "Expected": condition_entries(&["a"], None)}),
            enveloped.clone(),
        ),
        (
            "a PutItem whose operator and whose one expectation's comparator are both outside",
            "PutItem",
            json!({"TableName": CONDITIONS_TABLE,
                   "Item": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
                   "ConditionalOperator": "Q",
                   "Expected": condition_entries(&["a"], Some("LIKE"))}),
            enveloped.clone(),
        ),
        (
            "a PutItem whose one expectation's comparator alone is outside",
            "PutItem",
            json!({"TableName": CONDITIONS_TABLE,
                   "Item": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
                   "ConditionalOperator": "AND",
                   "Expected": condition_entries(&["a"], Some("LIKE"))}),
            enveloped.clone(),
        ),
        (
            "an UpdateItem whose operator is outside its set beside one expectation",
            "UpdateItem",
            json!({"TableName": CONDITIONS_TABLE,
                   "Key": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
                   "AttributeUpdates": {"c": {"Action": "PUT", "Value": {"S": "z"}}},
                   "ConditionalOperator": "Q",
                   "Expected": condition_entries(&["a"], None)}),
            enveloped,
        ),
        (
            "a Query whose operator is outside its set beside one filter condition",
            "Query",
            json!({"TableName": CONDITIONS_TABLE,
                   "KeyConditions": {
                       "pk": {"ComparisonOperator": "EQ",
                              "AttributeValueList": [{"S": "k1"}]},
                   },
                   "ConditionalOperator": "Q",
                   "QueryFilter": filter_entries(&["a"], "NOT_NULL")}),
            NEEDS_TWO.to_string(),
        ),
        (
            "a Scan whose one filter condition's comparator is outside its set",
            "Scan",
            json!({"TableName": CONDITIONS_TABLE,
                   "ConditionalOperator": "AND",
                   "ScanFilter": filter_entries(&["a"], "LIKE")}),
            NEEDS_TWO.to_string(),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let stated = refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE FIRST CONTRAST: a map with entries to combine gives the member work to do, so a
    // value outside its set is what such a request is told about.
    let combining = refusal(
        &router,
        "a DeleteItem whose operator is outside its set beside two expectations",
        "DeleteItem",
        json!({"TableName": CONDITIONS_TABLE,
               "Key": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
               "ConditionalOperator": "Q",
               "Expected": condition_entries(&["a", "b"], None)}),
    )
    .await;
    assert!(
        combining.contains("Member must satisfy enum value set") && !combining.contains(NEEDS_TWO),
        "case a map with entries to combine: expected the value-set clause, got {combining:?}"
    );

    // THE SECOND CONTRAST: a value outside the set of a member this rule says nothing about
    // is the validating walk's own finding, and the walk is what answers for it.
    let unrelated = refusal(
        &router,
        "a DeleteItem whose capacity report is outside its set beside one expectation",
        "DeleteItem",
        json!({"TableName": CONDITIONS_TABLE,
               "Key": {"pk": {"S": "k1"}, "sk": {"S": "s1"}},
               "ConditionalOperator": "AND",
               "ReturnConsumedCapacity": "Y",
               "Expected": condition_entries(&["a"], None)}),
    )
    .await;
    assert!(
        unrelated.contains("at 'returnConsumedCapacity'") && !unrelated.contains(NEEDS_TWO),
        "case a capacity report outside its set: expected the walk's clause about that member, \
         got {unrelated:?}"
    );

    // THE CONTROL: the same write with a map of two entries to combine is served, so the rows
    // above are about the map's count and not about the members they carry.
    let served = ok(
        &router,
        "DeleteItem",
        json!({"TableName": CONDITIONS_TABLE,
               "Key": {"pk": {"S": "nothing"}, "sk": {"S": "stored"}},
               "ConditionalOperator": "AND",
               "Expected": condition_entries(&["a", "b"], None)}),
    )
    .await;
    assert!(
        served.get("Attributes").is_none(),
        "case a map with two expectations: the delete is served and replaced nothing, got \
         {served}"
    );
}

// ===========================================================================
// RULE 2 — an index key attribute with no definition
// ===========================================================================

/// The sentence a declaration whose index key names an attribute it defines nothing for
/// earns, up to the first of the two lists it reports.
const UNDEFINED_INDEX_KEYS: &str = "Some index key attributes are not defined in \
                                    AttributeDefinitions. Keys: [";

/// One `CreateTable` request: the table's own key on `pk`, the definitions the row declares,
/// and the secondary index it declares.
fn declaration(name: &str, definitions: &[(&str, &str)], index: Value) -> Value {
    let declared: Vec<Value> = definitions
        .iter()
        .map(|(attribute, kind)| json!({"AttributeName": attribute, "AttributeType": kind}))
        .collect();
    let mut body = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": declared,
        "BillingMode": "PAY_PER_REQUEST",
    });
    for (member, value) in index.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    body
}

/// One global secondary index over `keys`, each `(attribute, key type)`.
fn global_index(keys: &[(&str, &str)]) -> Value {
    json!({"GlobalSecondaryIndexes": [{
        "IndexName": "ByIndexKeys",
        "KeySchema": keys.iter()
            .map(|(attribute, kind)| json!({"AttributeName": attribute, "KeyType": kind}))
            .collect::<Vec<Value>>(),
        "Projection": {"ProjectionType": "ALL"},
    }]})
}

/// One local secondary index over the table's own partition key and `sort`.
fn local_index(sort: &str) -> Value {
    json!({"LocalSecondaryIndexes": [{
        "IndexName": "ByLocalKeys",
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": sort, "KeyType": "RANGE"},
        ],
        "Projection": {"ProjectionType": "ALL"},
    }]})
}

#[tokio::test]
async fn an_undefined_index_key_attribute_is_reported_before_an_unused_definition() {
    let router = emulator();

    // Each row: the case, the declaration, the key attributes the index is built on, and the
    // attribute names the request defined — the two lists the sentence reports. The rows vary
    // the index kind, which element of the index key has no definition, and whether the same
    // request also defines an attribute no schema uses.
    let rows: Vec<(&str, Value, Vec<&str>, Vec<&str>)> = vec![
        (
            "a global index's sort key undefined beside an unused definition",
            declaration(
                "UndefinedGlobalSort",
                &[("zz", "S"), ("gh", "S"), ("pk", "S")],
                global_index(&[("gh", "HASH"), ("gr", "RANGE")]),
            ),
            vec!["gh", "gr"],
            vec!["zz", "gh", "pk"],
        ),
        (
            "a global index's partition key undefined",
            declaration(
                "UndefinedGlobalPartition",
                &[("pk", "S"), ("gr", "S")],
                global_index(&[("gh", "HASH"), ("gr", "RANGE")]),
            ),
            vec!["gh", "gr"],
            vec!["pk", "gr"],
        ),
        (
            "a local index's sort key undefined",
            declaration(
                "UndefinedLocalSort",
                &[("pk", "S"), ("spare", "S")],
                local_index("lr"),
            ),
            vec!["pk", "lr"],
            vec!["pk", "spare"],
        ),
    ];

    for (case, request, keys, defined) in rows {
        let stated = refusal(&router, case, "CreateTable", request).await;
        let lead_in = format!("{INVALID_PARAMETER}: {UNDEFINED_INDEX_KEYS}");
        assert!(
            stated.starts_with(&lead_in) && stated.contains("], AttributeDefinitions: ["),
            "case {case:?}: expected the undefined-key sentence {lead_in:?}…, got {stated:?}"
        );
        // The two lists the sentence reports, compared as SETS: WHICH order they are rendered
        // in is its own rule, pinned where that rule is the subject
        // (`tests/all/emulator::reported_lists` is the one reading of the message).
        let (reported_keys, reported_definitions) = reported_lists(&stated);
        assert_eq!(
            (reported_keys, reported_definitions),
            (sorted_names(&keys), sorted_names(&defined)),
            "case {case:?}: expected the index's keys and the declared names, got {stated:?}"
        );
    }

    // THE CONTRAST: a declaration whose index keys are ALL defined and whose definitions are
    // not all used is told about the definition it may drop, which is the converse sentence.
    let unused = refusal(
        &router,
        "every index key defined and one definition unused",
        "CreateTable",
        declaration(
            "UnusedDefinition",
            &[("pk", "S"), ("gh", "S"), ("spare", "S")],
            global_index(&[("gh", "HASH")]),
        ),
    )
    .await;
    assert!(
        unused.starts_with(&format!(
            "{INVALID_PARAMETER}: Some AttributeDefinitions are not used."
        )),
        "case every index key defined: expected the unused-definition sentence, got {unused:?}"
    );

    // THE CONTROL: the same declaration with every definition used is served.
    let created = ok(
        &router,
        "CreateTable",
        declaration(
            "EveryDefinitionUsed",
            &[("pk", "S"), ("gh", "S"), ("gr", "S")],
            global_index(&[("gh", "HASH"), ("gr", "RANGE")]),
        ),
    )
    .await;
    assert_eq!(
        created["TableDescription"]["TableStatus"],
        json!("CREATING"),
        "case every definition used: the declaration is served, got {created}"
    );
}

// ===========================================================================
// RULE 3 — the warm throughput an on-demand table starts with
// ===========================================================================

/// The sentence a `WarmThroughput` member below that initial throughput earns, over the
/// member that was too low. Fixed text, the documentation link included.
fn below_initial(member: &str) -> String {
    format!(
        "{INVALID_PARAMETER}: Requested {member} for WarmThroughput for table is lower than \
         initial throughput for OnDemand. See: https://docs.aws.amazon.com/amazondynamodb/\
         latest/developerguide/on-demand-capacity-mode.html#on-demand-capacity-mode-initial"
    )
}

/// A `CreateTable` body for `name` in `mode`, with the warm pair the row names.
fn warm_declaration(name: &str, mode: &str, warm: Value) -> Value {
    let mut body = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "BillingMode": mode,
        "WarmThroughput": warm,
    });
    if mode == "PROVISIONED" {
        body["ProvisionedThroughput"] =
            json!({"ReadCapacityUnits": 5, "WriteCapacityUnits": 5});
    }
    body
}

#[tokio::test]
async fn an_on_demand_warm_throughput_below_the_initial_pair_is_refused_before_the_table_exists() {
    let router = emulator();
    let (read, write) = (
        DEFAULT_WARM_READ_UNITS_PER_SECOND,
        DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
    );

    // Each row: the case, the table name, the warm pair the create names, and the member the
    // refusal states. The rows vary which member is below the initial throughput, how far
    // below it is, and whether the other member is named at all; a pair below it in BOTH
    // dimensions is told about the read member, which is the one the model declares first.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the write member one unit below",
            "WarmBelowWriteByOne",
            json!({"ReadUnitsPerSecond": read, "WriteUnitsPerSecond": write - 1}),
            "WriteUnitsPerSecond",
        ),
        (
            "the write member alone, far below",
            "WarmBelowWriteAlone",
            json!({"WriteUnitsPerSecond": 1}),
            "WriteUnitsPerSecond",
        ),
        (
            "both members below",
            "WarmBelowBoth",
            json!({"ReadUnitsPerSecond": 1, "WriteUnitsPerSecond": 1}),
            "ReadUnitsPerSecond",
        ),
        (
            "the read member one unit below",
            "WarmBelowReadByOne",
            json!({"ReadUnitsPerSecond": read - 1, "WriteUnitsPerSecond": write}),
            "ReadUnitsPerSecond",
        ),
        (
            "the read member alone, far below",
            "WarmBelowReadAlone",
            json!({"ReadUnitsPerSecond": 2}),
            "ReadUnitsPerSecond",
        ),
    ];

    for (case, name, warm, member) in rows {
        let expected = below_initial(member);
        let stated = refusal(
            &router,
            case,
            "CreateTable",
            warm_declaration(name, "PAY_PER_REQUEST", warm),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The refused create minted nothing: the table it named is not there.
        let (status, described) =
            call(&router, "DescribeTable", json!({"TableName": name})).await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: the refused create left no table, got {status} with {described}"
        );
    }

    // THE CONTROLS: the initial pair itself, a pair above it, and a PROVISIONED table — which
    // keeps the capacity it is provisioned for warm and has no on-demand initial throughput to
    // be held to — are all served.
    for (case, name, mode, warm) in [
        (
            "the initial pair itself",
            "WarmAtInitial",
            "PAY_PER_REQUEST",
            json!({"ReadUnitsPerSecond": read, "WriteUnitsPerSecond": write}),
        ),
        (
            "a pair above the initial one",
            "WarmAboveInitial",
            "PAY_PER_REQUEST",
            json!({"ReadUnitsPerSecond": read + 1, "WriteUnitsPerSecond": write + 1}),
        ),
        (
            "a low pair on a provisioned table",
            "WarmOnProvisioned",
            "PROVISIONED",
            json!({"ReadUnitsPerSecond": 1, "WriteUnitsPerSecond": 1}),
        ),
    ] {
        let created = ok(
            &router,
            "CreateTable",
            warm_declaration(name, mode, warm.clone()),
        )
        .await;
        assert_eq!(
            (
                created["TableDescription"]["WarmThroughput"]["ReadUnitsPerSecond"].clone(),
                created["TableDescription"]["WarmThroughput"]["WriteUnitsPerSecond"].clone(),
            ),
            (
                warm["ReadUnitsPerSecond"].clone(),
                warm["WriteUnitsPerSecond"].clone()
            ),
            "case {case:?}: expected the pair the create named to be kept warm, got {created}"
        );
    }
}

// ===========================================================================
// RULES 4 AND 5 — what a statement's own literals and key conditions state
// ===========================================================================

/// The table the statement rules drive.
const STATEMENT_TABLE: &str = "RefusalSelectionStatements";

/// An emulator holding that table with one item, so a statement that is SERVED has something
/// to address.
async fn statement_router() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(
        &router,
        STATEMENT_TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": STATEMENT_TABLE,
               "Item": {"pk": {"S": "k1"}, "sk": {"N": "1"}, "v": {"N": "7"}}}),
    )
    .await;
    router
}

#[tokio::test]
async fn a_statement_literal_outside_the_number_range_states_the_rule_and_the_path() {
    let router = statement_router().await;

    // The two ends of the stored range, each with the sentence it earns — the magnitudes are
    // outside the documented exponent range (-130 .. 126) either way.
    let underflow = "Number underflow. Attempting to store a number with magnitude smaller \
                     than supported range";
    let overflow = "Number overflow. Attempting to store a number with magnitude larger than \
                    supported range";

    // Each row: the case, the statement, and the whole message it earns — the sentence and
    // the document path of the literal behind it. The rows vary which end of the range the
    // literal left and WHERE in what the statement writes it stands.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a top-level value below the range",
            format!(
                "INSERT INTO \"{STATEMENT_TABLE}\" VALUE \
                 {{'pk': 'k2', 'sk': 2, 'n': 1e-200}}"
            ),
            format!("{underflow} under root"),
        ),
        (
            "a top-level value above the range",
            format!(
                "INSERT INTO \"{STATEMENT_TABLE}\" VALUE \
                 {{'pk': 'k2', 'sk': 2, 'n': 1e200}}"
            ),
            format!("{overflow} under root"),
        ),
        (
            "a value nested in a document below the range",
            format!(
                "INSERT INTO \"{STATEMENT_TABLE}\" VALUE \
                 {{'pk': 'k2', 'sk': 2, 'doc': {{'inner': 1e-200}}}}"
            ),
            format!("{underflow} under root.inner"),
        ),
        (
            "an element of a list below the range",
            format!(
                "INSERT INTO \"{STATEMENT_TABLE}\" VALUE \
                 {{'pk': 'k2', 'sk': 2, 'list': [1e-200]}}"
            ),
            format!("{underflow} under root[0]"),
        ),
        (
            "the operand of a WHERE comparison below the range",
            format!("SELECT * FROM \"{STATEMENT_TABLE}\" WHERE pk = 1e-200"),
            format!("{underflow} under root"),
        ),
        (
            "the value a SET clause assigns below the range",
            format!(
                "UPDATE \"{STATEMENT_TABLE}\" SET v = 1e-200 WHERE pk = 'k1' AND sk = 1"
            ),
            format!("{underflow} under root"),
        ),
    ];

    for (case, statement, expected) in rows {
        let stated = refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({statement:?}): expected {expected:?}, got {stated:?}"
        );
    }

    // THE CONTROL: a literal INSIDE the range is served, so the rows above are about the
    // magnitude and not about the statements that carry it.
    let served = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "INSERT INTO \"{STATEMENT_TABLE}\" VALUE {{'pk': 'k9', 'sk': 9, 'n': 1e-100}}"
        )}),
    )
    .await;
    assert_eq!(
        served["Items"],
        json!([]),
        "case a literal inside the range: the insert is served, got {served}"
    );
}

#[tokio::test]
async fn a_where_clause_states_at_most_one_condition_per_key_attribute() {
    let router = statement_router().await;

    /// The sentence a clause that states one key attribute twice earns, over that attribute.
    fn multiple_conditions(attribute: &str) -> String {
        format!(
            "Multiple conditions on same key {attribute}. Only single item Update/Insert/Delete \
             are supported"
        )
    }

    // Each row: the case, the statement, and the attribute the refusal names. The rows vary
    // the verb, which key attribute is stated twice and the form the second condition takes
    // (another equality, a range comparison, a membership test).
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "an UPDATE stating the sort key twice by equality",
            format!(
                "UPDATE \"{STATEMENT_TABLE}\" SET v = 2 WHERE pk = 'k1' AND sk = 1 AND sk = 2"
            ),
            "sk",
        ),
        (
            "an UPDATE stating the partition key twice by equality",
            format!(
                "UPDATE \"{STATEMENT_TABLE}\" SET v = 2 \
                 WHERE pk = 'k1' AND pk = 'k2' AND sk = 1"
            ),
            "pk",
        ),
        (
            "a DELETE stating the sort key twice by equality",
            format!(
                "DELETE FROM \"{STATEMENT_TABLE}\" WHERE pk = 'k1' AND sk = 1 AND sk = 1"
            ),
            "sk",
        ),
        (
            "a DELETE narrowing the sort key beside its equality",
            format!(
                "DELETE FROM \"{STATEMENT_TABLE}\" WHERE pk = 'k1' AND sk = 1 AND sk > 0"
            ),
            "sk",
        ),
        (
            "an UPDATE testing the partition key beside its equality",
            format!(
                "UPDATE \"{STATEMENT_TABLE}\" SET v = 2 \
                 WHERE pk = 'k1' AND sk = 1 AND pk IN ['k1', 'k2']"
            ),
            "pk",
        ),
    ];

    for (case, statement, attribute) in rows {
        let expected = multiple_conditions(attribute);
        let stated = refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({statement:?}): expected {expected:?}, got {stated:?}"
        );
    }

    // THE CONTROL: one condition per key attribute, with several conditions on a NON-key
    // attribute beside them, is served — the rule is the KEY's.
    let served = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "UPDATE \"{STATEMENT_TABLE}\" SET v = 8 \
             WHERE pk = 'k1' AND sk = 1 AND v = 7 AND v > 1"
        )}),
    )
    .await;
    assert_eq!(
        served["Items"],
        json!([]),
        "case one condition per key: the update is served, got {served}"
    );
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": STATEMENT_TABLE,
               "Key": {"pk": {"S": "k1"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"N": "8"}),
        "case one condition per key: the served update changed the item, got {read}"
    );
}

// ===========================================================================
// RULE 6 — the text the numeric-conversion sentence names
// ===========================================================================

/// The table the batched and transactional surfaces address.
const NUMBERS_TABLE: &str = "RefusalSelectionNumbers";

/// The fixed text of the numeric-conversion class, which the text the request sent follows
/// behind a `: ` separator — the separator belonging to the SENTENCE, so a request that sent no
/// text at all is named behind it as the nothing it is.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

#[tokio::test]
async fn the_numeric_conversion_sentence_names_the_text_behind_its_separator() {
    let router = emulator();
    create_active_table(
        &router,
        NUMBERS_TABLE,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;

    // The forms a text that denotes no number takes — the text of NO characters among them,
    // which is the one that shows the separator belongs to the SENTENCE.
    for text in ["", " ", "abc", "-", "1.2.3", "0x10", "e2", "1,000"] {
        let expected = format!("{NOT_NUMERIC}: {text}");
        // Each surface reads the same numeric domain, and each states the clause on its own.
        let surfaces: Vec<(&str, &str, Value)> = vec![
            (
                "a key of a batched read",
                "BatchGetItem",
                json!({"RequestItems": {
                    NUMBERS_TABLE: {"Keys": [{"pk": {"S": "a"}, "sk": {"N": text}}]},
                }}),
            ),
            (
                "a key a transaction deletes",
                "TransactWriteItems",
                json!({"TransactItems": [{"Delete": {
                    "TableName": NUMBERS_TABLE,
                    "Key": {"pk": {"S": "a"}, "sk": {"N": text}},
                }}]}),
            ),
            (
                "an item attribute a transaction stores",
                "TransactWriteItems",
                json!({"TransactItems": [{"Put": {
                    "TableName": NUMBERS_TABLE,
                    "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": text}},
                }}]}),
            ),
        ];
        for (position, operation, request) in surfaces {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // THE CONTROL: a text that IS a number is served on the same surfaces.
    let served = ok(
        &router,
        "BatchGetItem",
        json!({"RequestItems": {
            NUMBERS_TABLE: {"Keys": [{"pk": {"S": "a"}, "sk": {"N": "1"}}]},
        }}),
    )
    .await;
    assert_eq!(
        served["Responses"][NUMBERS_TABLE],
        json!([]),
        "case a number as a batched key: the read is served and holds nothing, got {served}"
    );
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": [{"Put": {
            "TableName": NUMBERS_TABLE,
            "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": "2"}},
        }}]}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": NUMBERS_TABLE,
               "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"N": "2"}),
        "case a number as a transaction's attribute: the write is served, got {read}"
    );
}

/// The ROUND TRIP of the declaration rule 2's control serves: a table created with a secondary
/// index whose keys are all defined settles ACTIVE and is read back carrying that index.
#[tokio::test]
async fn a_served_declaration_settles_active() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        declaration(
            "RefusalSelectionSettles",
            &[("pk", "S"), ("gh", "S")],
            global_index(&[("gh", "HASH")]),
        ),
    )
    .await;
    let described =
        describe_when_active(&router, "the served declaration", "RefusalSelectionSettles").await;
    assert_eq!(
        (
            described["TableStatus"].clone(),
            described["GlobalSecondaryIndexes"][0]["IndexName"].clone(),
        ),
        (json!("ACTIVE"), json!("ByIndexKeys")),
        "case the served declaration: expected it ACTIVE carrying its index, got {described}"
    );
}
