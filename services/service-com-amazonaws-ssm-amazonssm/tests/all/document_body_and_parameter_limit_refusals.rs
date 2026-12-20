// SPDX-License-Identifier: CC0-1.0

//! The refusals a parameter write, a parameter read's filters and a document body carry when
//! they ask for something the service does not serve, and the state a refused call leaves.
//!
//! The rules under test:
//!
//! 1. **A resource carries at most the tags its type publishes, however they got there**: a
//!    `PutParameter` carrying more tags than a parameter may hold is refused 400
//!    `ValidationException` stating that maximum, and creates no parameter — so the name it
//!    asked for reads back as an invalid one rather than as a live parameter. The tags are
//!    counted as the SET the write would attach, a key submitted twice being one tag, which is
//!    how the tag plane's own merge counts them.
//! 2. **A filter value outside the closed value set the attribute its key names can hold is
//!    `InvalidFilterValue`**, whatever comparison the filter asks for: where the service
//!    publishes that set as a modelled enum the sentence quotes it, and where it closes the set
//!    without publishing one the sentence states the offending value alone. A key naming a
//!    free-form attribute closes nothing and narrows normally.
//! 3. **Every step of a caller-supplied body declares the members a step is read by** — the
//!    action it performs and the name it is addressed by — and a body carrying one that does
//!    not is `InvalidDocumentContent` naming the member and the position in the submitted
//!    content the step's declaration ended at.
//! 4. **A document body in the frozen schema generation gains no version**: an update of a
//!    document written in it, and an update carrying a body written in it, are refused
//!    `InvalidDocumentSchemaVersion` naming the document's type and that schema version, and
//!    so is a move of its default version — while every READ of it is served and a document in
//!    a current generation is versioned normally.
//! 5. **A schema version a body declares that names no published document schema at all is
//!    `InvalidDocumentContent`**, stating the value and where the body's reading had reached
//!    when it judged it, while a version that IS published but not for the body's own document
//!    type is `InvalidDocumentSchemaVersion`.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>`, dispatched through the crate's one test harness
//! (`all/parameter_store.rs`) — and each rule is exercised on inputs it is SERVED for beside
//! the ones it refuses, so no row passes against a handler that refuses everything.

use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, error_message, router};

/// How many tags one parameter may carry ("Most resources can have a maximum of 50 tags",
/// `AddTagsToResource`'s own doc; `crate::state::tagging::MAX_TAGS_PER_RESOURCE` carries the
/// same number).
const MAX_PARAMETER_TAGS: usize = 50;

/// The sentence a put carrying more tags than a parameter may hold is refused with.
fn too_many_tags() -> String {
    format!(
        "The parameter includes too many tags. A parameter can have a maximum of \
         {MAX_PARAMETER_TAGS} tags."
    )
}

/// `count` tags whose keys are all different.
fn distinct_tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("k{index}"), "Value": format!("v{index}") }))
            .collect(),
    )
}

/// RULE 1: a parameter carries at most the tags its type publishes; a put carrying more is
/// refused with that maximum and creates nothing, while one carrying up to it is served and
/// reads back with exactly those tags.
///
/// The rows differ along what the rule generalises over: how many tags the put carries (none,
/// one, half the maximum, the maximum itself, one past it and far past it) and whether two of
/// them share a key, which makes one tag of the two.
#[tokio::test]
async fn a_parameter_carries_at_most_the_tags_its_type_publishes() {
    let router = router();

    // (case, the tags the put carries, how many tags the parameter would then hold)
    let rows: Vec<(&str, Value, usize)> = vec![
        ("no tags at all", json!([]), 0),
        ("one tag", distinct_tags(1), 1),
        ("half the maximum", distinct_tags(MAX_PARAMETER_TAGS / 2), MAX_PARAMETER_TAGS / 2),
        ("one below the maximum", distinct_tags(MAX_PARAMETER_TAGS - 1), MAX_PARAMETER_TAGS - 1),
        ("exactly the maximum", distinct_tags(MAX_PARAMETER_TAGS), MAX_PARAMETER_TAGS),
        ("one past the maximum", distinct_tags(MAX_PARAMETER_TAGS + 1), MAX_PARAMETER_TAGS + 1),
        ("far past the maximum", distinct_tags(MAX_PARAMETER_TAGS + 25), MAX_PARAMETER_TAGS + 25),
        (
            "one past the maximum with a key submitted twice, which is one tag",
            {
                let mut tags = distinct_tags(MAX_PARAMETER_TAGS);
                tags.as_array_mut()
                    .expect("the tags are a list")
                    .push(json!({ "Key": "k0", "Value": "again" }));
                tags
            },
            MAX_PARAMETER_TAGS,
        ),
    ];

    for (index, (case, tags, held)) in rows.into_iter().enumerate() {
        let name = format!("/tagged/parameter{index}");
        let body = json!({ "Name": name, "Type": "String", "Value": "v", "Tags": tags });
        let (status, response) = call(&router, "PutParameter", &body).await;
        let served = held <= MAX_PARAMETER_TAGS;
        if served {
            assert_eq!(
                (status, response["Version"].as_i64()),
                (200, Some(1)),
                "case {case:?}: a put carrying {held} tags must be served, got {status} {response}"
            );
            let (status, listed) = call(
                &router,
                "ListTagsForResource",
                &json!({ "ResourceType": "Parameter", "ResourceId": name }),
            )
            .await;
            let attached = listed["TagList"].as_array().map(Vec::len).unwrap_or(0);
            assert_eq!(
                (status, attached),
                (200, held),
                "case {case:?}: the parameter must hold {held} tags, got {status} {listed}"
            );
        } else {
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (400, "ValidationException".to_string(), too_many_tags()),
                "case {case:?}: a put carrying {held} tags must be refused, got {status} \
                 {response}"
            );
        }

        // A refused put creates NOTHING: the name it asked for is reported as an invalid
        // parameter rather than read back, while a served one reads back at version 1.
        let (status, read) = call(&router, "GetParameters", &json!({ "Names": [name] })).await;
        let found = read["Parameters"].as_array().map(Vec::len).unwrap_or(0);
        let invalid = read["InvalidParameters"]
            .as_array()
            .map(|names| names.iter().filter_map(Value::as_str).any(|held| held == name))
            .unwrap_or(false);
        assert_eq!(
            (status, found, invalid),
            (200, usize::from(served), !served),
            "case {case:?}: a {} put must leave the name {}, got {status} {read}",
            if served { "served" } else { "refused" },
            if served { "readable" } else { "invalid" }
        );
    }
}

/// RULE 2: a filter value the attribute its key names cannot hold is `InvalidFilterValue` —
/// quoting the modelled vocabulary where the service publishes one and stating the value
/// alone where it does not — while a value the attribute can hold narrows normally.
///
/// The rows differ along what the rule generalises over: the filter key (an attribute the
/// model closes as an enum, one the service closes without publishing a list, and the
/// free-form ones), the comparison the filter names, and whether the value is a member of the
/// set, a prefix of one, one in the wrong case or one nothing serves.
#[tokio::test]
async fn a_filter_value_outside_its_attributes_value_set_is_refused() {
    let router = router();
    let (status, created) = call(
        &router,
        "PutParameter",
        &json!({ "Name": "/filtered/one", "Type": "String", "Value": "v" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter the filters are applied to must be created, got {status} {created}"
    );

    // The data types this service serves (`crate::state::parameter_data_types`:
    // `SUPPORTED_DATA_TYPES` beside the ones `PutParameter`'s own doc lists) and the values
    // the modelled `ParameterType` and `ParameterTier` enums declare.
    //
    // (case, the filter key, the option it names, the value, the refusal it draws)
    type FilterRow<'a> = (&'a str, &'a str, Option<&'a str>, &'a str, Option<String>);
    let rows: Vec<FilterRow<'_>> = vec![
        (
            "a data type nothing serves",
            "DataType",
            Some("Equals"),
            "number",
            Some("The following filter value is not valid: number.".to_string()),
        ),
        (
            "a served data type in the wrong case",
            "DataType",
            None,
            "Text",
            Some("The following filter value is not valid: Text.".to_string()),
        ),
        (
            "a prefix of a served data type",
            "DataType",
            Some("BeginsWith"),
            "aws:ec2",
            Some("The following filter value is not valid: aws:ec2.".to_string()),
        ),
        ("the data type every plain value carries", "DataType", Some("Equals"), "text", None),
        ("a data type the documentation lists", "DataType", None, "aws:ec2:image", None),
        ("a data type the service serves beside those", "DataType", None, "integer", None),
        (
            "a type nothing models",
            "Type",
            Some("Equals"),
            "Secret",
            Some(
                "The following filter value is not valid: Secret. Valid values include: \
                 [String, StringList, SecureString]."
                    .to_string(),
            ),
        ),
        ("a modelled type", "Type", Some("Equals"), "String", None),
        (
            "a tier nothing models",
            "Tier",
            None,
            "Premium",
            Some(
                "The following filter value is not valid: Premium. Valid values include: \
                 [Standard, Advanced, Intelligent-Tiering]."
                    .to_string(),
            ),
        ),
        ("a modelled tier", "Tier", None, "Standard", None),
        ("a free-form name, which closes nothing", "Name", Some("Contains"), "filtered", None),
        ("a free-form key id, which closes nothing", "KeyId", Some("Equals"), "whatever", None),
    ];

    for (case, key, option, value, refusal) in rows {
        let mut filter = json!({ "Key": key, "Values": [value] });
        if let Some(option) = option {
            filter["Option"] = json!(option);
        }
        let (status, response) =
            call(&router, "DescribeParameters", &json!({ "ParameterFilters": [filter] })).await;
        match refusal {
            Some(expected) => assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (400, "InvalidFilterValue".to_string(), expected.clone()),
                "case {case:?}: a {key} filter on {value:?} must be refused with {expected:?}, \
                 got {status} {response}"
            ),
            None => assert_eq!(
                (status, response["Parameters"].is_array()),
                (200, true),
                "case {case:?}: a {key} filter on {value:?} must be served, got {status} \
                 {response}"
            ),
        }
    }
}

/// A body whose one step declares `members`, as a single-line JSON `Command` document,
/// together with the 1-based column that step's declaration ends at.
fn body_with_step(description: &str, members: &str) -> (String, usize) {
    let head = format!(r#"{{"schemaVersion": "2.2", "description": "{description}", "mainSteps": ["#);
    let step = format!("{{{members}}}");
    // The step's declaration ends at its closing brace, which is the last character of the
    // step this body carries.
    let column = head.len() + step.len();
    (format!("{head}{step}]}}"), column)
}

/// RULE 3: every step of a supplied body declares the members a step is read by, and a body
/// carrying one that does not is refused naming the member and where that step's declaration
/// ended — at the create and at the update alike.
///
/// The rows differ along what the rule generalises over: which member is missing, what else
/// the step declares, and how far into the body the step lies.
#[tokio::test]
async fn a_step_of_a_supplied_body_declares_the_members_a_step_is_read_by() {
    let router = router();
    let existing = "StepDetailDocument";
    let (whole, _) = body_with_step(
        "the document an update aims at",
        r#""name": "theStep", "action": "aws:runShellScript""#,
    );
    let (status, created) = call(
        &router,
        "CreateDocument",
        &json!({ "Name": existing, "Content": whole, "DocumentType": "Command" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a body whose step declares both members must be taken, got {status} {created}"
    );

    // (case, what the step declares, the member the refusal must name)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("a step with a name and nothing else", r#""name": "theStep""#, "action"),
        (
            "a step with a name and inputs but no action",
            r#""name": "theStep", "inputs": {"runCommand": ["echo hi"]}"#,
            "action",
        ),
        ("a step with an action and no name", r#""action": "aws:runShellScript""#, "name"),
        ("a step that declares nothing at all", "", "action"),
        (
            "a step whose declaration lies further into the body",
            r#""precondition": {"StringEquals": ["platformType", "Linux"]}, "name": "theStep""#,
            "action",
        ),
    ];

    for (index, (case, members, member)) in rows.into_iter().enumerate() {
        let (content, column) = body_with_step(&format!("refused body {index}"), members);
        let expected =
            format!("Missing \"{member}\" in step detail. at Line: 1, Column: {column}");
        for (operation, request) in [
            (
                "CreateDocument",
                json!({
                    "Name": format!("StepDetailCreate{index}"),
                    "Content": content,
                    "DocumentType": "Command",
                }),
            ),
            ("UpdateDocument", json!({ "Name": existing, "Content": content })),
        ] {
            let (status, response) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (400, "InvalidDocumentContent".to_string(), expected.clone()),
                "case {case:?} at {operation}: expected {expected:?}, got {status} {response}"
            );
        }
    }

    // The document the refused updates aimed at still holds the one version its create
    // minted: a body this rule refuses appends nothing.
    let (status, described) =
        call(&router, "DescribeDocument", &json!({ "Name": existing })).await;
    assert_eq!(
        (status, described["Document"]["LatestVersion"].as_str()),
        (200, Some("1")),
        "the refused updates must append no version, got {status} {described}"
    );
}

/// The body of a schema 1.2 `Command` document, whose steps are its `runtimeConfig` plugin
/// entries, parameterised so two bodies never hash alike.
fn legacy_body(description: &str) -> String {
    format!(
        r#"{{"schemaVersion": "1.2", "description": "{description}",
        "runtimeConfig": {{"aws:runShellScript": {{"properties": []}}}}}}"#
    )
}

/// RULE 4: a document in the frozen schema generation gains no version and its default
/// version does not move, while every read of it is served and a document in a current
/// generation is versioned and retargeted normally.
#[tokio::test]
async fn a_document_in_the_frozen_schema_generation_gains_no_version() {
    let router = router();
    let frozen = "FrozenGenerationDocument";
    let current = "CurrentGenerationDocument";
    let refusal = "Update is not allowed for documentType: Command, schemaVersion: 1.2";

    for (name, content) in [
        (frozen, legacy_body("the frozen generation")),
        (current, body_with_step(
            "the current generation",
            r#""name": "theStep", "action": "aws:runShellScript""#,
        ).0),
    ] {
        let (status, created) = call(
            &router,
            "CreateDocument",
            &json!({ "Name": name, "Content": content, "DocumentType": "Command" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "a body of either generation must be CREATED, got {status} {created}"
        );
    }

    // (case, the operation, the request, the refusal it draws)
    let rows: Vec<(&str, &str, Value, Option<&str>)> = vec![
        (
            "an update of a document written in the frozen generation",
            "UpdateDocument",
            json!({ "Name": frozen, "Content": legacy_body("a further version") }),
            Some(refusal),
        ),
        (
            "a move of that document's default version",
            "UpdateDocumentDefaultVersion",
            json!({ "Name": frozen, "DocumentVersion": "1" }),
            Some(refusal),
        ),
        (
            "an update carrying a body written in the frozen generation",
            "UpdateDocument",
            json!({ "Name": current, "Content": legacy_body("a legacy body") }),
            Some(refusal),
        ),
        (
            "a read of the frozen document",
            "DescribeDocument",
            json!({ "Name": frozen }),
            None,
        ),
        (
            "a read of its content",
            "GetDocument",
            json!({ "Name": frozen }),
            None,
        ),
        (
            "an update of the document in the current generation",
            "UpdateDocument",
            json!({
                "Name": current,
                "Content": body_with_step(
                    "a further version",
                    r#""name": "theStep", "action": "aws:runShellScript""#,
                ).0,
            }),
            None,
        ),
        (
            "a move of that document's default version",
            "UpdateDocumentDefaultVersion",
            json!({ "Name": current, "DocumentVersion": "2" }),
            None,
        ),
    ];

    for (case, operation, request, refused) in rows {
        let (status, response) = call(&router, operation, &request).await;
        match refused {
            Some(expected) => assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidDocumentSchemaVersion".to_string(),
                    expected.to_string()
                ),
                "case {case:?} at {operation}: expected {expected:?}, got {status} {response}"
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?} at {operation}: must be served, got {status} {response}"
            ),
        }
    }

    // What the served calls left: the frozen document still holds its one version, and the
    // current one holds the version its update appended and reports it as the default.
    for (name, latest, default) in [(frozen, "1", "1"), (current, "2", "2")] {
        let (status, described) = call(&router, "DescribeDocument", &json!({ "Name": name })).await;
        assert_eq!(
            (
                status,
                described["Document"]["LatestVersion"].as_str(),
                described["Document"]["DefaultVersion"].as_str()
            ),
            (200, Some(latest), Some(default)),
            "document {name} must hold version {latest} with default {default}, got {status} \
             {described}"
        );
    }
}

/// RULE 5: a schema version naming no published document schema is refused as content, with
/// the value and the position the body's reading had reached when it judged it; one that is
/// published but not for the body's own document type is the schema-version refusal.
///
/// The rows differ along what the rule generalises over: the document type, whether the
/// declared version names a published schema at all, and where in the body the member lies.
#[tokio::test]
async fn a_schema_version_no_schema_is_published_for_is_refused_as_content() {
    let router = router();

    // (case, the document type, the declared version, whether a schema is published for it)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("a version no schema is published for", "Command", "9.9", false),
        ("a version past every published one", "Command", "3.0", false),
        ("a version below every published one", "Automation", "0.1", false),
        ("a published version of another type", "Command", "0.3", true),
        ("another published version of another type", "Automation", "2.2", true),
    ];

    for (index, (case, document_type, declared, published)) in rows.into_iter().enumerate() {
        // The member that follows the declared schema version: the position the body's
        // reading had reached once that version was read is where this member begins.
        let next_member = r#""description""#;
        let content = format!(
            r#"{{"schemaVersion": "{declared}", {next_member}: "body {index}", "mainSteps": []}}"#
        );
        let column = content
            .find(next_member)
            .expect("the body carries the member after its schema version")
            + 1;
        let (status, response) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": format!("SchemaVersionDocument{index}"),
                "Content": content,
                "DocumentType": document_type,
            }),
        )
        .await;
        let expected = if published {
            // The sentence the service states a schema version its document TYPE is not
            // written in with: the version, the fixed text and the type the request stated.
            format!("{declared} is not a valid schema version for {document_type} document type")
        } else {
            format!(
                "Document schema version is invalid. Value: {declared} at Line: 1, \
                 Column: {column}"
            )
        };
        let code = if published {
            "InvalidDocumentSchemaVersion"
        } else {
            "InvalidDocumentContent"
        };
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (400, code.to_string(), expected.clone()),
            "case {case:?}: expected {code} {expected:?}, got {status} {response}"
        );
    }

    // Content that is not well-formed JSON at all states where the reading stopped: one past
    // the last character it consumed, which for content that simply ends is one past the
    // content's own last character.
    let truncated = r#"{"schemaVersion": "2.2", "description": "#;
    let (status, response) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": "TruncatedBodyDocument",
            "Content": truncated,
            "DocumentType": "Command",
            "DocumentFormat": "JSON",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response), error_message(&response)),
        (
            400,
            "InvalidDocumentContent".to_string(),
            format!(
                "JSON not well-formed. at Line: 1, Column: {}",
                truncated.len() + 1
            )
        ),
        "truncated content must state the position its reading stopped at, got {status} \
         {response}"
    );
}

