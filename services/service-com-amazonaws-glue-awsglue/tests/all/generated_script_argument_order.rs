// SPDX-License-Identifier: CC0-1.0

//! The ORDER a generated ETL script passes a source's or a sink's properties in.
//!
//! RULE: a `DataSource` or a `DataSink` of a graph is read or written by the Glue ETL
//! library's own reader or writer, and the generated call passes the properties addressing it
//! in the order Glue codegen writes that call's arguments — the connection the data is read or
//! written through, the format it is read or written in and that format's options, then the
//! Data Catalog table addressing it and the catalog, predicate and options those calls take
//! beside it — whatever order the graph happens to list them in, with a property that order
//! does not name following in the graph's own order and the transformation context standing
//! last. The node's `@args` annotation states them in the same order, because it states what
//! the call passes. Every other node is a Glue transform applied to the properties the node
//! carries, so a transform's properties stand in the order the graph carries them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how the node is addressed (a Data
//! Catalog table, connection options, connection options with a format and that format's
//! options), which order the request happens to list those properties in, whether the node is
//! a source or a sink, whether it carries a property the order does not name, whether its own
//! properties name the context it runs under, which language the code is asked in, and whether
//! the node is a source or sink at all rather than a transform.

use serde_json::{json, Value};

use crate::generated_script_node_context::nodes_of;
use crate::wire::{emulator, ok};

/// One node of a graph a request states.
fn node(id: &str, node_type: &str, args: &[(&str, &str)]) -> Value {
    json!({
        "Id": id,
        "NodeType": node_type,
        "Args": args
            .iter()
            .map(|(name, value)| json!({ "Name": name, "Value": value }))
            .collect::<Vec<Value>>(),
    })
}

/// One row: a graph, the language its code is asked in, and the `@args` annotation and
/// statement its single node must be written as.
struct Row {
    case: &'static str,
    /// The `Language` the request states, or `None` for a request stating none.
    language: Option<&'static str>,
    nodes: Vec<Value>,
    /// The text of the node's `@args` annotation, without its brackets.
    args: &'static str,
    /// The statement the node's name is bound by.
    statement: &'static str,
}

impl Row {
    /// The member the code of this row comes back on.
    fn member(&self) -> &'static str {
        if self.language == Some("SCALA") {
            "ScalaCode"
        } else {
            "PythonScript"
        }
    }

    /// What opens a codegen annotation comment in this row's language.
    fn comment(&self) -> &'static str {
        if self.language == Some("SCALA") {
            "//"
        } else {
            "##"
        }
    }

    /// The `CreateScript` body this row sends.
    fn request(&self) -> Value {
        let mut body = json!({ "DagNodes": self.nodes });
        if let Some(language) = self.language {
            body["Language"] = json!(language);
        }
        body
    }
}

/// The properties a connection-addressed sink carries, in three orders a request may list
/// them in: every order generates the one call.
fn connection_sink(args: &[(&str, &str)]) -> Vec<Value> {
    vec![node("DataSink0", "DataSink", args)]
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a connection-addressed sink listing its options before its format",
            language: Some("PYTHON"),
            nodes: connection_sink(&[
                ("connection_type", "\"s3\""),
                ("connection_options", "{\"path\": \"s3://out/orders/\"}"),
                ("format", "\"json\""),
            ]),
            args: "connection_type = \"s3\", format = \"json\", connection_options = \
                   {\"path\": \"s3://out/orders/\"}, transformation_ctx = \"DataSink0\"",
            statement: "DataSink0 = glueContext.write_dynamic_frame.from_options(\
                        connection_type = \"s3\", format = \"json\", connection_options = \
                        {\"path\": \"s3://out/orders/\"}, transformation_ctx = \"DataSink0\")",
        },
        Row {
            // The same node, listed in another order: the call is the same one.
            case: "the same sink listing its format first and its connection last",
            language: None,
            nodes: connection_sink(&[
                ("format", "\"json\""),
                ("connection_options", "{\"path\": \"s3://out/orders/\"}"),
                ("connection_type", "\"s3\""),
            ]),
            args: "connection_type = \"s3\", format = \"json\", connection_options = \
                   {\"path\": \"s3://out/orders/\"}, transformation_ctx = \"DataSink0\"",
            statement: "DataSink0 = glueContext.write_dynamic_frame.from_options(\
                        connection_type = \"s3\", format = \"json\", connection_options = \
                        {\"path\": \"s3://out/orders/\"}, transformation_ctx = \"DataSink0\")",
        },
        Row {
            case: "a sink carrying the format's own options and a property the order does \
                   not name",
            language: Some("PYTHON"),
            nodes: connection_sink(&[
                ("format_options", "{\"compression\": \"snappy\"}"),
                ("enable_update_catalog", "True"),
                ("connection_options", "{\"path\": \"s3://out/orders/\"}"),
                ("format", "\"glueparquet\""),
                ("connection_type", "\"s3\""),
            ]),
            args: "connection_type = \"s3\", format = \"glueparquet\", connection_options = \
                   {\"path\": \"s3://out/orders/\"}, format_options = \
                   {\"compression\": \"snappy\"}, enable_update_catalog = True, \
                   transformation_ctx = \"DataSink0\"",
            statement: "DataSink0 = glueContext.write_dynamic_frame.from_options(\
                        connection_type = \"s3\", format = \"glueparquet\", \
                        connection_options = {\"path\": \"s3://out/orders/\"}, \
                        format_options = {\"compression\": \"snappy\"}, \
                        enable_update_catalog = True, transformation_ctx = \"DataSink0\")",
        },
        Row {
            case: "a catalog source listing its table before its database, and its own \
                   context first of all",
            language: Some("PYTHON"),
            nodes: vec![node(
                "DataSource0",
                "DataSource",
                &[
                    ("transformation_ctx", "'stated_ctx'"),
                    ("table_name", "\"orders\""),
                    ("database", "\"sales\""),
                ],
            )],
            args: "database = \"sales\", table_name = \"orders\", \
                   transformation_ctx = 'stated_ctx'",
            statement: "DataSource0 = glueContext.create_dynamic_frame.from_catalog(\
                        database = \"sales\", table_name = \"orders\", \
                        transformation_ctx = 'stated_ctx')",
        },
        Row {
            case: "a connection-addressed source in Scala, which takes each property under \
                   the parameter its own library names",
            language: Some("SCALA"),
            nodes: vec![node(
                "DataSource0",
                "DataSource",
                &[
                    ("connection_options", "{\"paths\": [\"s3://in/orders/\"]}"),
                    ("format", "\"csv\""),
                    ("connection_type", "\"s3\""),
                ],
            )],
            args: "connection_type = \"s3\", format = \"csv\", connection_options = \
                   {\"paths\": [\"s3://in/orders/\"]}, transformation_ctx = \"DataSource0\"",
            statement: "val DataSource0 = glueContext.getSourceWithFormat(\
                        connectionType = \"s3\", format = \"csv\", \
                        options = JsonOptions(\"\"\"{\"paths\": [\"s3://in/orders/\"]}\"\"\"), \
                        transformationContext = \"DataSource0\").getDynamicFrame()",
        },
        Row {
            // A transform is not addressed by a reader or a writer: its properties are the
            // ones the Glue transform takes, in the order the graph carries them.
            case: "a transform, whose properties stand in the order the graph carries them",
            language: Some("PYTHON"),
            nodes: vec![node(
                "Transform0",
                "ApplyMapping",
                &[
                    ("format", "\"json\""),
                    ("mapping", "[(\"id\", \"int\", \"id\", \"int\")]"),
                    ("connection_type", "\"s3\""),
                ],
            )],
            args: "format = \"json\", mapping = [(\"id\", \"int\", \"id\", \"int\")], \
                   connection_type = \"s3\", transformation_ctx = \"Transform0\"",
            statement: "Transform0 = ApplyMapping.apply(format = \"json\", \
                        mappings = [(\"id\", \"int\", \"id\", \"int\")], \
                        connection_type = \"s3\", transformation_ctx = \"Transform0\")",
        },
    ]
}

/// Every row's node is written with its properties in the order the generated call takes them,
/// in its statement and in its `@args` annotation alike.
#[tokio::test]
async fn a_source_or_sink_passes_its_properties_in_the_order_its_call_takes_them() {
    let router = emulator();
    for row in rows() {
        let case = row.case;
        let answered = ok(&router, "CreateScript", &row.request()).await;
        let script = answered[row.member()].as_str().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the code must come back on {member}, got {answered}",
                member = row.member(),
            )
        });
        let written = nodes_of(script, row.comment());
        let node = written.first().unwrap_or_else(|| {
            panic!("case {case:?}: the script must write the graph's node, got {script:?}")
        });
        assert_eq!(
            node.args,
            format!("[{args}]", args = row.args),
            "case {case:?}: expected the node annotated with [{expected}], got {actual:?}",
            expected = row.args,
            actual = node.args,
        );
        assert_eq!(
            node.statement, row.statement,
            "case {case:?}: expected the statement {expected:?}, got {actual:?}",
            expected = row.statement,
            actual = node.statement,
        );
    }
}

/// The order the properties are listed in does not change the script: every listing of one
/// node's properties generates the same text, which is the INVARIANT the rule states.
#[tokio::test]
async fn every_listing_of_one_sinks_properties_generates_the_same_script() {
    /// Every ordering of `count` positions, grown by inserting each position into every place
    /// of the orderings already built.
    fn orderings(count: usize) -> Vec<Vec<usize>> {
        let mut orders: Vec<Vec<usize>> = vec![Vec::new()];
        for element in 0..count {
            let mut grown: Vec<Vec<usize>> = Vec::new();
            for order in &orders {
                for at in 0..=order.len() {
                    let mut candidate = order.clone();
                    candidate.insert(at, element);
                    grown.push(candidate);
                }
            }
            orders = grown;
        }
        orders
    }

    let properties: Vec<(&str, &str)> = vec![
        ("connection_type", "\"s3\""),
        ("connection_options", "{\"path\": \"s3://out/orders/\"}"),
        ("format", "\"csv\""),
        ("format_options", "{\"withHeader\": true}"),
    ];

    let router = emulator();
    let mut stated: Option<(String, String)> = None;
    for order in orderings(properties.len()) {
        let case = format!("{order:?}");
        let listed: Vec<(&str, &str)> = order.iter().map(|at| properties[*at]).collect();
        let mut generated: Vec<String> = Vec::new();
        for (language, member) in [("PYTHON", "PythonScript"), ("SCALA", "ScalaCode")] {
            let answered = ok(
                &router,
                "CreateScript",
                &json!({ "DagNodes": connection_sink(&listed), "Language": language }),
            )
            .await;
            generated.push(
                answered[member]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: the code must come back on {member}, got {answered}"
                        )
                    })
                    .to_string(),
            );
        }
        let (python, scala) = (generated[0].clone(), generated[1].clone());
        match &stated {
            // The first listing states the script every other listing must generate.
            None => stated = Some((python, scala)),
            Some((expected_python, expected_scala)) => {
                assert_eq!(
                    &python, expected_python,
                    "case {case:?}: every listing of the node's properties must generate one \
                     Python script; expected {expected_python:?}, got {python:?}",
                );
                assert_eq!(
                    &scala, expected_scala,
                    "case {case:?}: every listing of the node's properties must generate one \
                     Scala script; expected {expected_scala:?}, got {scala:?}",
                );
            }
        }
    }
}
