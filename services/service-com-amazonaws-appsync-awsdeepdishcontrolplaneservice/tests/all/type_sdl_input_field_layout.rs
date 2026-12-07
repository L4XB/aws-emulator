// SPDX-License-Identifier: CC0-1.0

//! The lines an INPUT OBJECT type's body is written over in the SDL a read answers with,
//! end to end over HTTP.
//!
//! The rule asserted here is stated over a CLASS of definitions rather than over the one
//! request that exposed the defect: in the SDL a READ of a type answers with
//! (`GetType`, `ListTypes`), what stands between a member of a body and the line that
//! follows it is read off the member FORM the kind's body holds, and an INPUT FIELD carries
//! nothing of its own — so an input object type is written as its declaration, a blank
//! line, the opening brace on its own line, its input fields on CONSECUTIVE lines one
//! newline apart, and the closing brace on the last input field's own line, the whole
//! document terminated by a single newline. Nothing about the layout depends on how many
//! input fields the body holds, on what each of them names, or on how the type got into the
//! API.
//!
//! That is the half of the layout this suite owns; the blank lines a body of FIELDS and a
//! body of ENUM VALUES is written over are `type_sdl_member_blank_lines.rs` and
//! `type_sdl_closing_blank_lines.rs`.
//!
//! The table and the generated cases span what the rule generalises over: bodies of one,
//! two, three and five input fields; every form a type reference is written in; input
//! fields with and without a default value, with and without a description, with and
//! without a directive; both ways a type arrives (created on its own by `CreateType`, and
//! declared inside the schema document a `StartSchemaCreation` installs); and both reads
//! that report a stored type. The documents are asserted byte for byte, since the bytes are
//! what a client diffs or hashes, and the rendering is asserted to be IDEMPOTENT: the
//! document a read answers declares the same type again and renders to itself.
//!
//! Every assertion goes through the router the production emulator mounts.

use serde_json::Value;
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::state;
use smithy_server_runtime::MultiServiceRouter;

// The router, the API-creating helper, the type calls and the schema-creation helper are
// the crate's shared test harness, reused rather than copied.
use super::graphql_api_lifecycle::router;
use super::graphql_types::{create_api, create_type, get_type};
use super::type_sdl_rendering::{create_schema, definition_of, list_types};

/// One row: an input object definition as a request writes it, and the document a read of
/// the type it declares answers with.
#[derive(Debug, Clone)]
struct Row {
    /// What the row covers, named in every assertion of it.
    label: &'static str,
    /// The name the definition declares, which the type is addressed by.
    name: &'static str,
    /// The definition the type is created from.
    stated: &'static str,
    /// The SDL document a read of the stored type answers with.
    rendered: &'static str,
    /// The input fields the definition declares, in the order it writes them.
    fields: &'static [&'static str],
}

/// The rows the rule is read over.
///
/// Source: GraphQL's SDL input object type definition and the input value definitions its
/// body holds — a name, the type it names, an optional default value, optional directives
/// and an optional description — which `CreateTypeRequest$definition` references the SDL
/// documentation for. The rows differ in how many input fields the body holds, in the form
/// of every type reference they name, in whether a default value, a description or a
/// directive is written, and in whether the request wrote the definition on one line or
/// over several.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "one input field naming a nullable name",
            name: "OneInput",
            stated: "input OneInput { color: Color }",
            rendered: "input OneInput\n\n{\ncolor: Color}\n",
            fields: &["color"],
        },
        Row {
            label: "one input field naming a non-null name",
            name: "KeyedInput",
            stated: "input KeyedInput {\n  id: ID!\n}\n",
            rendered: "input KeyedInput\n\n{\nid: ID!}\n",
            fields: &["id"],
        },
        Row {
            label: "two input fields, the non-null one closing the body",
            name: "PairInput",
            stated: "input PairInput {\n  tags: [String]\n  title: String!\n}\n",
            rendered: "input PairInput\n\n{\ntags: [String]\ntitle: String!}\n",
            fields: &["tags", "title"],
        },
        Row {
            label: "three input fields naming nullable names, as the recorded request wrote \
                    them",
            name: "WidgetInput",
            stated: "input WidgetInput { color: Color meta: AWSJSON createdAt: AWSDateTime }",
            rendered: "input WidgetInput\n\n{\ncolor: Color\nmeta: AWSJSON\n\
                       createdAt: AWSDateTime}\n",
            fields: &["color", "meta", "createdAt"],
        },
        Row {
            label: "five input fields naming every form a type reference is written in",
            name: "WrappedInput",
            stated: "input WrappedInput {\n\
                     \x20 plain: String\n\
                     \x20 required: String!\n\
                     \x20 list: [String]\n\
                     \x20 listOfRequired: [String!]\n\
                     \x20 requiredList: [String]!\n\
                     }\n",
            rendered: "input WrappedInput\n\n{\n\
                       plain: String\n\
                       required: String!\n\
                       list: [String]\n\
                       listOfRequired: [String!]\n\
                       requiredList: [String]!}\n",
            fields: &[
                "plain",
                "required",
                "list",
                "listOfRequired",
                "requiredList",
            ],
        },
        Row {
            label: "input fields carrying default values",
            name: "DefaultedInput",
            stated: "input DefaultedInput { tags: [String!] = [] limit: Int = 10 }",
            rendered: "input DefaultedInput\n\n{\ntags: [String!] = []\nlimit: Int = 10}\n",
            fields: &["tags", "limit"],
        },
        Row {
            label: "a described input object type whose last input field is described",
            name: "DescribedInput",
            stated: "\"\"\"What a widget is made from.\"\"\"\n\
                     input DescribedInput {\n\
                     \x20 color: Color\n\
                     \x20 \"\"\"What it is called.\"\"\"\n\
                     \x20 name: String\n\
                     }\n",
            rendered: "\"\"\"What a widget is made from.\"\"\"\n\
                       input DescribedInput\n\n{\n\
                       color: Color\n\
                       \"\"\"What it is called.\"\"\"\n\
                       name: String}\n",
            fields: &["color", "name"],
        },
        Row {
            label: "an input object type and its last input field carrying directives",
            name: "GuardedInput",
            stated: "input GuardedInput @aws_iam { color: Color title: String @aws_api_key }",
            rendered: "input GuardedInput @aws_iam\n\n{\ncolor: Color\n\
                       title: String @aws_api_key}\n",
            fields: &["color", "title"],
        },
    ]
}

/// Read every row's type and assert the document byte for byte, through both reads that
/// report a stored type, naming the provenance the types arrived by.
async fn assert_reads(router: &MultiServiceRouter, api_id: &str, arrival: &str) {
    for row in rows() {
        let case = format!("{} ({arrival})", row.label);
        let read = get_type(router, api_id, row.name, state::SDL_FORMAT).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected GetType 200, got {read:?}"
        );
        assert_eq!(
            definition_of(&read.body["type"]),
            row.rendered,
            "case {case}: expected GetType to answer {:?}, got {:?}",
            row.rendered,
            definition_of(&read.body["type"])
        );
    }

    let listing = list_types(router, api_id, state::SDL_FORMAT).await;
    assert_eq!(
        listing.status, 200,
        "case the listing ({arrival}): expected ListTypes 200, got {listing:?}"
    );
    let listed = listing.body["types"].as_array().cloned().unwrap_or_default();
    for row in rows() {
        let case = format!("{} listed ({arrival})", row.label);
        let reported = listed
            .iter()
            .find(|reported| reported["name"].as_str() == Some(row.name))
            .unwrap_or_else(|| panic!("case {case}: expected {:?} listed, got {listed:?}", row.name));
        assert_eq!(
            definition_of(reported),
            row.rendered,
            "case {case}: expected ListTypes to answer {:?}, got {:?}",
            row.rendered,
            definition_of(reported)
        );
    }
}

/// A type created on its own is read with its input fields on consecutive lines and the
/// brace closing the last one's line.
#[tokio::test]
async fn an_input_objects_body_is_written_over_consecutive_lines() {
    let router = router();
    let api_id = create_api(&router, "type-sdl-input-field-layout").await;

    for row in rows() {
        let created = create_type(&router, &api_id, row.stated, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateType 200, got {created:?}",
            row.label
        );
        // The create answers the text the request stated, so the document the reads answer
        // can only be the service's own rendering.
        assert_eq!(
            definition_of(&created.body["type"]),
            row.stated,
            "case {}: expected the create to answer the stated definition {:?}, got {:?}",
            row.label,
            row.stated,
            definition_of(&created.body["type"])
        );
    }

    assert_reads(&router, &api_id, "created on its own").await;
}

/// The same documents are answered for the same types declared inside a schema document,
/// so the layout comes from the parsed type and not from the call that installed it.
#[tokio::test]
async fn a_type_declared_by_a_schema_document_is_written_the_same_way() {
    let router = router();
    let api_id = create_api(&router, "type-sdl-input-field-layout-schema").await;

    // The document declares the types the rows name plus the enum their references resolve
    // against, in a layout of the document's own.
    let mut document = String::from("enum Color { RED GREEN }\n");
    for row in rows() {
        document.push_str(row.stated);
        document.push('\n');
    }
    create_schema(&router, &api_id, &document).await;

    assert_reads(&router, &api_id, "declared by a schema document").await;
}

/// The forms one GraphQL type REFERENCE is written in.
///
/// Source: GraphQL's type-reference grammar — a name, a name wrapped in a list (`[T]`) and
/// a non-null one (`T!`) — so an input field names a reference of any of these forms and
/// the layout rule holds over all of them.
const REFERENCE_FORMS: &[(&str, &str)] = &[
    ("a nullable name", "String"),
    ("a non-null name", "String!"),
    ("a list", "[String]"),
    ("a list of non-nulls", "[String!]"),
    ("a non-null list", "[String]!"),
];

/// How many input fields the generated bodies hold, from the smallest body that has one up
/// to a body several times that size: the defect grew with the number of input fields, so
/// the count is the dimension the generated cases walk.
const BODY_SIZES: &[usize] = &[1, 2, 3, 5];

/// However many input fields a body holds and whatever each of them names, the document is
/// the declaration, a blank line, the brace, the input fields one newline apart, and the
/// brace closing the last field's line.
#[tokio::test]
async fn the_layout_does_not_depend_on_the_body_size_or_on_what_a_field_names() {
    let router = router();
    let api_id = create_api(&router, "type-sdl-input-field-sizes").await;

    for (index, (form, reference)) in REFERENCE_FORMS.iter().enumerate() {
        for size in BODY_SIZES {
            let case = format!("a body of {size} input fields, the last naming {form}");
            let name = format!("Sized{index}_{size}");
            // Every field before the one under test names a nullable name, so the case
            // differs from its neighbours only in the reference the LAST field names.
            let mut fields: Vec<String> = (1..*size).map(|at| format!("before{at}: Int")).collect();
            fields.push(format!("under: {reference}"));
            let stated = format!("input {name} {{ {} }}", fields.join(" "));

            let created = create_type(&router, &api_id, &stated, state::SDL_FORMAT).await;
            assert_eq!(
                created.status, 200,
                "case {case}: expected CreateType 200, got {created:?}"
            );

            // The document the rule states, filled with the generated name and fields.
            let expected = format!("input {name}\n\n{{\n{}}}\n", fields.join("\n"));
            let read = get_type(&router, &api_id, &name, state::SDL_FORMAT).await;
            assert_eq!(
                read.status, 200,
                "case {case}: expected GetType 200, got {read:?}"
            );
            assert_eq!(
                definition_of(&read.body["type"]),
                expected,
                "case {case}: expected GetType to answer {expected:?}, got {:?}",
                definition_of(&read.body["type"])
            );
        }
    }
}

/// The document a read answers is itself a definition of the same input object type:
/// creating from it under another API declares the same name and renders the same document,
/// so a client can round-trip an input type's definition as often as it likes without the
/// text growing.
#[tokio::test]
async fn the_rendering_a_read_answers_declares_the_same_input_type_again() {
    let router = router();
    let first = create_api(&router, "type-sdl-input-field-round-trip-first").await;
    let second = create_api(&router, "type-sdl-input-field-round-trip-second").await;

    for row in rows() {
        let case = format!("{} round-tripped", row.label);
        let created = create_type(&router, &first, row.stated, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected CreateType 200, got {created:?}"
        );
        let rendered = definition_of(
            &get_type(&router, &first, row.name, state::SDL_FORMAT)
                .await
                .body["type"],
        )
        .to_string();

        let again = create_type(&router, &second, &rendered, state::SDL_FORMAT).await;
        assert_eq!(
            again.status, 200,
            "case {case}: expected the rendered document to be a definition, got {again:?}"
        );
        assert_eq!(
            again.body["type"]["name"].as_str(),
            Some(row.name),
            "case {case}: expected it to declare {:?}, got {again:?}",
            row.name
        );
        let read = get_type(&router, &second, row.name, state::SDL_FORMAT).await;
        assert_eq!(
            definition_of(&read.body["type"]),
            rendered,
            "case {case}: expected the rendering to be stable, got {:?}",
            definition_of(&read.body["type"])
        );
    }
}

/// The JSON representation of an input object type is unaffected by the SDL layout: the
/// same stored type read in the other format answers its introspection document, whose
/// `inputFields` are the fields the definition declared, in the order it wrote them.
#[tokio::test]
async fn the_json_representation_reports_the_same_input_fields() {
    let router = router();
    let api_id = create_api(&router, "type-sdl-input-field-json").await;

    for row in rows() {
        let created = create_type(&router, &api_id, row.stated, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateType 200, got {created:?}",
            row.label
        );

        // The names the definition declares, in the order it wrote them.
        let names: Vec<String> = row.fields.iter().map(|name| (*name).to_string()).collect();

        let read = get_type(&router, &api_id, row.name, state::JSON_FORMAT).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected GetType 200, got {read:?}",
            row.label
        );
        let document: Value = serde_json::from_str(definition_of(&read.body["type"]))
            .unwrap_or_else(|_| panic!("case {}: expected a JSON document, got {read:?}", row.label));
        let reported: Vec<String> = document["inputFields"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|field| field["name"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            reported, names,
            "case {}: expected the input fields {names:?}, got {reported:?}",
            row.label
        );
    }
}
