// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the values this front door REFUSES rather than stores, and for the
//! reads that then never serve them back.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST. The assertions read
//! the XML the emulator answers with, so a handler that computed nothing could not pass them.
//!
//! The rules under test, each asserted over a TABLE spanning the class it generalises over
//! rather than over the one request that showed it:
//!
//! * a value a caller submits for a DB parameter is held to the domain the parameter's
//!   published record defines, read as that record's `DataType` says, BEFORE anything is
//!   stored:
//!   - a value written as a DB parameter formula is admitted only where it is a formula of the
//!     published grammar over the formula variables the Amazon RDS User Guide defines; one
//!     that is not does not match the pattern the parameter permits, and the group is left as
//!     it was;
//!   - a parameter whose published `DataType` is a LIST takes a comma-separated subset of the
//!     keywords it publishes, and refuses an element outside them by naming that element;
//! * text a caller hands this service to STORE carries no control character: a tag key or
//!   value carrying one is refused, whichever operation writes the tag, so no later read of
//!   the resource serves it back.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    family_parameters, published_cluster_parameters, published_db_parameters,
    published_spec_for_family, ClusterParameterSpec, CONTROL_CHARACTERS_MESSAGE, DATA_TYPE_LIST,
    PARAMETER_SOURCE_USER, VALUE_DOES_NOT_MATCH_PATTERN_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};

/// The error code Amazon RDS answers a value it cannot serve for a parameter with: the Query
/// API's common client error, which no modelled error list of these operations carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// Which parameter-group level a row drives: the two operations that write a parameter value,
/// over the two catalogs a family publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    /// A DB CLUSTER parameter group: `ModifyDBClusterParameterGroup`.
    Cluster,
    /// A DB (instance) parameter group: `ModifyDBParameterGroup`.
    Instance,
}

impl Level {
    /// The create, modify and describe operations of this level, and the member every one of
    /// them names the group by.
    fn operations(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Level::Cluster => (
                "CreateDBClusterParameterGroup",
                "ModifyDBClusterParameterGroup",
                "DescribeDBClusterParameters",
                "DBClusterParameterGroupName",
            ),
            Level::Instance => (
                "CreateDBParameterGroup",
                "ModifyDBParameterGroup",
                "DescribeDBParameters",
                "DBParameterGroupName",
            ),
        }
    }

    /// The catalog this level publishes for `family`.
    fn catalog(self, family: &str) -> Option<&'static [ClusterParameterSpec]> {
        match self {
            Level::Cluster => published_cluster_parameters(family),
            Level::Instance => published_db_parameters(family),
        }
    }
}

/// Create a parameter group of `family` at `level` and answer the name the store keys it
/// under (every group name "is stored as a lowercase string").
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    level: Level,
    family: &str,
) -> String {
    let (create, _, _, member) = level.operations();
    expect_ok(
        case,
        call(
            router,
            create,
            &[
                (member, name),
                ("DBParameterGroupFamily", family),
                ("Description", "a refused-value probe"),
            ],
        )
        .await,
    );
    name.to_ascii_lowercase()
}

/// Set one parameter on `group` at `level`.
async fn modify(
    router: &MultiServiceRouter,
    level: Level,
    group: &str,
    name: &str,
    value: &str,
) -> (u16, String) {
    let (_, modify, _, member) = level.operations();
    call(
        router,
        modify,
        &[
            (member, group),
            ("Parameters.Parameter.1.ParameterName", name),
            ("Parameters.Parameter.1.ParameterValue", value),
        ],
    )
    .await
}

/// The `<Parameter>` subtree `group` reports for `name` at `level`, or `None` where its report
/// carries no such parameter.
///
/// Read WITHOUT a `Source`, which reports every parameter at once, and paged to the end, since
/// a family's whole list is longer than one page.
async fn reported_parameter(
    router: &MultiServiceRouter,
    level: Level,
    group: &str,
    name: &str,
) -> Option<String> {
    let (_, _, describe, member) = level.operations();
    let mut marker: Option<String> = None;
    // The longest catalog this service publishes is well inside twelve pages of 100; the loop
    // is bounded so a marker that never clears cannot hang the test.
    for _ in 0..12 {
        let mut params: Vec<(&str, String)> = vec![
            (member, group.to_string()),
            ("MaxRecords", "100".to_string()),
        ];
        if let Some(marker) = &marker {
            params.push(("Marker", marker.clone()));
        }
        let reported = expect_ok(name, call(router, describe, &params).await);
        let found = subtrees(&reported, "Parameter")
            .into_iter()
            .find(|parameter| text(parameter, "ParameterName") == name);
        if found.is_some() {
            return found;
        }
        marker = optional_text(&reported, "Marker");
        marker.as_ref()?;
    }
    panic!("the parameter report of {group} never finished paging");
}

/// The value `group` reports for `name`, or `None` where the report carries the parameter with
/// no value at all.
async fn reported_value(
    router: &MultiServiceRouter,
    level: Level,
    group: &str,
    name: &str,
) -> Option<String> {
    let parameter = reported_parameter(router, level, group, name).await?;
    optional_text(&parameter, "ParameterValue")
}

/// The formula values a parameter whose published `DataType` is numeric ADMITS: expressions of
/// the published grammar — a quotient, a product, the three functions it carries, a variable
/// spelled in another case — over the formula variables the Amazon RDS User Guide's "DB
/// parameter formula variables" table defines, including the ones whose value only the engine
/// resolves.
const ADMITTED_FORMULAS: [(&str, &str); 8] = [
    (
        "the quotient form a published default is written in",
        "{DBInstanceClassMemory/12582880}",
    ),
    ("a product and a quotient", "{DBInstanceClassMemory*3/4}"),
    (
        "a quotient under a ceiling",
        "LEAST({DBInstanceClassMemory/9531392},5000)",
    ),
    (
        "a quotient over a floor",
        "GREATEST({DBInstanceClassMemory/32768},1024)",
    ),
    (
        "a sum of two terms",
        "SUM({DBInstanceClassMemory/9531392},16)",
    ),
    (
        "the variable spelled in another case",
        "{dbinstanceclassmemory/2}",
    ),
    (
        "a defined variable this service leaves to the engine",
        "{DBInstanceVCPU*2}",
    ),
    ("the published port variable", "{EndPointPort}"),
];

/// The values a parameter REFUSES although they are written as formulas: text the braces say
/// is a formula that is no formula of the published grammar — a variable outside the table it
/// defines (misspelled, or another name altogether), an operator the grammar does not carry,
/// text that is no expression at all, and an expression the value goes on after.
const REFUSED_FORMULAS: [(&str, &str); 6] = [
    (
        "a misspelled formula variable",
        "{DBInstanceClassMemry/12582880}",
    ),
    ("a variable the table does not define", "{InstanceMemory/2}"),
    (
        "an operator outside the four the grammar publishes",
        "{DBInstanceClassMemory%4}",
    ),
    ("text that is no expression at all", "{DBInstanceClassMemory/}"),
    (
        "a value whose text goes on after the expression",
        "{DBInstanceClassMemory} and then some",
    ),
    ("a function the grammar does not carry", "ROUND({DBInstanceClassMemory/2})"),
];

/// The levels and families the formula rule is asserted over: both parameter-group levels, and
/// at each a family of a different engine, so the rule is read off the published record rather
/// than off one catalog.
const FORMULA_ROWS: [(&str, Level, &str); 3] = [
    ("an RDS for MySQL instance family", Level::Instance, "mysql8.0"),
    (
        "an RDS for PostgreSQL instance family",
        Level::Instance,
        "postgres17",
    ),
    (
        "an Aurora MySQL cluster family",
        Level::Cluster,
        "aurora-mysql8.0",
    ),
];

/// The first modifiable integer parameter `family` publishes at `level`: a parameter whose
/// published `DataType` admits a formula, which is what these rows are about.
fn numeric_parameter(case: &str, level: Level, family: &str) -> &'static ClusterParameterSpec {
    let catalog = level
        .catalog(family)
        .unwrap_or_else(|| panic!("case {case:?}: expected {family} to publish a catalog"));
    family_parameters(family, catalog)
        .into_iter()
        .find(|spec| spec.data_type == "integer" && spec.is_modifiable)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {family} to publish a modifiable integer parameter")
        })
}

/// A value WRITTEN as a DB parameter formula is admitted exactly where it is a formula of the
/// published grammar, and a value that is not leaves the group carrying what it carried.
#[tokio::test]
async fn a_value_written_as_a_formula_is_held_to_the_published_grammar() {
    let router = emulator();

    for (index, (case, level, family)) in FORMULA_ROWS.into_iter().enumerate() {
        let spec = numeric_parameter(case, level, family);
        let group = create_group(
            &router,
            case,
            &format!("emu-formula-{index}"),
            level,
            family,
        )
        .await;

        // Every admitted formula is stored as the text the request carried: the service
        // evaluates it for the class an engine runs on, so the group reports the expression.
        for (row, formula) in ADMITTED_FORMULAS {
            let case = format!("{case}: {} = {formula:?} ({row})", spec.name);
            expect_ok(&case, modify(&router, level, &group, spec.name, formula).await);
            let stored = reported_value(&router, level, &group, spec.name).await;
            assert_eq!(
                stored.as_deref(),
                Some(formula),
                "case {case:?}: expected the group to report the submitted formula, got \
                 {stored:?}"
            );
        }

        // The value the group carries while each refusal is made: the last one written above.
        let carried = ADMITTED_FORMULAS
            .last()
            .map(|(_, formula)| (*formula).to_string());

        for (row, refused) in REFUSED_FORMULAS {
            let case = format!("{case}: {} = {refused:?} ({row})", spec.name);
            let answered = expect_error(
                &case,
                modify(&router, level, &group, spec.name, refused).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&answered, "Message");
            assert_eq!(
                message, VALUE_DOES_NOT_MATCH_PATTERN_MESSAGE,
                "case {case:?}: expected {VALUE_DOES_NOT_MATCH_PATTERN_MESSAGE:?}, got \
                 {message:?}"
            );
            let stored = reported_value(&router, level, &group, spec.name).await;
            assert_eq!(
                stored, carried,
                "case {case:?}: a refused value must leave the group as it was, got {stored:?}"
            );
        }
    }
}

/// The DB parameter group family whose engine release publishes `log_connections` as a LIST of
/// the connection aspects to log.
const LIST_PARAMETER_FAMILY: &str = "postgres18";

/// The release line before it, which publishes the same parameter as the switch it was — the
/// one side of the published bound, with [`LIST_PARAMETER_FAMILY`] the other.
const SWITCH_PARAMETER_FAMILY: &str = "postgres17";

/// The parameter whose published record that release moved.
const LIST_PARAMETER: &str = "log_connections";

/// The values a list-typed parameter admits: one keyword, several of them, the keyword that
/// names all of them, the whole published set, a list written with the spaces the published
/// column itself carries, and a keyword spelled in another case.
const ADMITTED_LISTS: [(&str, &str, &str); 6] = [
    ("one keyword", "receipt", "receipt"),
    (
        "several keywords",
        "receipt,authentication",
        "receipt,authentication",
    ),
    ("the keyword naming them all", "all", "all"),
    (
        "every keyword of the published set",
        "receipt,authentication,authorization,setup_durations",
        "receipt,authentication,authorization,setup_durations",
    ),
    (
        "a list written with spaces",
        "receipt, authentication, authorization",
        "receipt, authentication, authorization",
    ),
    ("a keyword in another case", "RECEIPT", "RECEIPT"),
];

/// The values it refuses, each by naming the ELEMENT the parameter does not publish: a number
/// (the value its earlier, boolean record admitted), the other boolean spelling, a keyword of
/// no such aspect, and such a keyword inside an otherwise published list.
const REFUSED_LISTS: [(&str, &str, &str); 4] = [
    ("the value its boolean record admitted", "1", "1"),
    ("the other spelling of that switch", "on", "on"),
    ("a keyword of no published aspect", "sessions", "sessions"),
    (
        "a keyword of no published aspect inside a published list",
        "receipt,sessions",
        "sessions",
    ),
];

/// The `<Parameter>` the family's engine-default report carries for `name`, paged to the end.
async fn reported_engine_default(
    router: &MultiServiceRouter,
    family: &str,
    name: &str,
) -> Option<String> {
    let mut marker: Option<String> = None;
    for _ in 0..12 {
        let mut params: Vec<(&str, String)> = vec![
            ("DBParameterGroupFamily", family.to_string()),
            ("MaxRecords", "100".to_string()),
        ];
        if let Some(marker) = &marker {
            params.push(("Marker", marker.clone()));
        }
        let reported = expect_ok(
            name,
            call(router, "DescribeEngineDefaultParameters", &params).await,
        );
        let found = subtrees(&reported, "Parameter")
            .into_iter()
            .find(|parameter| text(parameter, "ParameterName") == name);
        if found.is_some() {
            return found;
        }
        marker = optional_text(&reported, "Marker");
        marker.as_ref()?;
    }
    panic!("the engine-default report of {family} never finished paging");
}

/// A parameter whose published `DataType` is a list takes a subset of the keywords it
/// publishes, reports back the text submitted, and refuses an element it does not publish by
/// naming that element — while the release line before the one that changed it keeps the
/// record, and the refusal, of the switch it was.
#[tokio::test]
async fn a_list_typed_parameter_takes_a_subset_of_the_keywords_it_publishes() {
    let router = emulator();
    let level = Level::Instance;

    // The published record of the parameter in each family, as the catalog resolves it for
    // that release line — the one every report of the parameter carries and the one a value is
    // held to.
    let list_spec = published_spec_for_family(
        LIST_PARAMETER_FAMILY,
        numeric_or_named_parameter(LIST_PARAMETER_FAMILY, LIST_PARAMETER),
    );
    assert_eq!(
        list_spec.data_type, DATA_TYPE_LIST,
        "expected {LIST_PARAMETER} to be published as a list in {LIST_PARAMETER_FAMILY}, got \
         {:?}",
        list_spec.data_type
    );

    // Both reads of that record — the family's engine defaults and a group's own report —
    // carry the same three published columns.
    let group = create_group(
        &router,
        "a postgres 18 group",
        "emu-list-parameter",
        level,
        LIST_PARAMETER_FAMILY,
    )
    .await;
    let default = reported_engine_default(&router, LIST_PARAMETER_FAMILY, LIST_PARAMETER)
        .await
        .unwrap_or_else(|| panic!("expected {LIST_PARAMETER_FAMILY} to publish {LIST_PARAMETER}"));
    let in_group = reported_parameter(&router, level, &group, LIST_PARAMETER)
        .await
        .unwrap_or_else(|| panic!("expected the group to report {LIST_PARAMETER}"));
    for (case, reported) in [("the engine defaults", &default), ("the group", &in_group)] {
        for (member, expected) in [
            ("DataType", list_spec.data_type),
            ("AllowedValues", list_spec.allowed_values),
            ("Description", list_spec.description),
        ] {
            let served = text(reported, member);
            assert_eq!(
                served, expected,
                "case {case:?}: expected {member} {expected:?} for {LIST_PARAMETER}, got \
                 {served:?}"
            );
        }
    }

    // A subset of the published keywords is stored as submitted and read back as the caller's
    // own value.
    for (row, value, _) in ADMITTED_LISTS {
        let case = format!("{LIST_PARAMETER_FAMILY}: {LIST_PARAMETER} = {value:?} ({row})");
        expect_ok(
            &case,
            modify(&router, level, &group, LIST_PARAMETER, value).await,
        );
        let stored = reported_parameter(&router, level, &group, LIST_PARAMETER)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the group to report the parameter"));
        let reported_value = text(&stored, "ParameterValue");
        assert_eq!(
            reported_value, value,
            "case {case:?}: expected the group to report the submitted list, got \
             {reported_value:?}"
        );
        let source = text(&stored, "Source");
        assert_eq!(
            source, PARAMETER_SOURCE_USER,
            "case {case:?}: expected the value to be reported as the caller's, got {source:?}"
        );
    }
    let carried = ADMITTED_LISTS.last().map(|(_, value, _)| value.to_string());

    // An element the parameter does not publish is refused by naming THAT element, and the
    // group keeps the value it carried.
    for (row, value, element) in REFUSED_LISTS {
        let case = format!("{LIST_PARAMETER_FAMILY}: {LIST_PARAMETER} = {value:?} ({row})");
        let answered = expect_error(
            &case,
            modify(&router, level, &group, LIST_PARAMETER, value).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&answered, "Message");
        let expected = format!(
            "Invalid parameter value: {element} for: {LIST_PARAMETER} allowed values are: {}",
            list_spec.allowed_values
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let stored = reported_value(&router, level, &group, LIST_PARAMETER).await;
        assert_eq!(
            stored, carried,
            "case {case:?}: a refused value must leave the group as it was, got {stored:?}"
        );
    }

    // The release line BEFORE the one that changed the parameter publishes the switch it was,
    // and holds a value to that record instead: the number its domain carries is admitted and
    // a keyword of the later list is not.
    let switch_spec = published_spec_for_family(
        SWITCH_PARAMETER_FAMILY,
        numeric_or_named_parameter(SWITCH_PARAMETER_FAMILY, LIST_PARAMETER),
    );
    assert_eq!(
        switch_spec.allowed_values, "0,1",
        "expected {LIST_PARAMETER} to stay a switch in {SWITCH_PARAMETER_FAMILY}, got {:?}",
        switch_spec.allowed_values
    );
    let earlier = create_group(
        &router,
        "a postgres 17 group",
        "emu-switch-parameter",
        level,
        SWITCH_PARAMETER_FAMILY,
    )
    .await;
    expect_ok(
        "the switch value of the earlier line",
        modify(&router, level, &earlier, LIST_PARAMETER, "1").await,
    );
    let answered = expect_error(
        "a later line's keyword on the earlier line",
        modify(&router, level, &earlier, LIST_PARAMETER, "receipt").await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    let message = text(&answered, "Message");
    assert_eq!(
        message, "Invalid boolean value: receipt",
        "expected the earlier line to refuse a keyword as the switch value it is not, got \
         {message:?}"
    );
}

/// The published record of the parameter `name` in `family`, read from the catalog that family
/// publishes.
fn numeric_or_named_parameter(family: &str, name: &str) -> &'static ClusterParameterSpec {
    published_db_parameters(family)
        .unwrap_or_else(|| panic!("expected {family} to publish a catalog"))
        .iter()
        .find(|spec| spec.name == name)
        .unwrap_or_else(|| panic!("expected {family} to publish {name}"))
}

/// The control characters a tag may not carry, spanning the category: the C0 range from its
/// first character to its last, the two whitespace controls a client is most likely to pass
/// through, the delete character, and a C1 control, which is a control character of the same
/// Unicode category as the rest.
const CONTROL_CHARACTERS: [(&str, char); 7] = [
    ("the first C0 control", '\u{1}'),
    ("the bell", '\u{7}'),
    ("a tab", '\u{9}'),
    ("a line feed", '\u{A}'),
    ("the last C0 control", '\u{1F}'),
    ("the delete character", '\u{7F}'),
    ("a C1 control", '\u{85}'),
];

/// The tag the resource under test really carries, which every refused write must leave alone.
const VALID_TAG: (&str, &str) = ("label", "sim2real");

/// The `(Key, Value)` of every `<Tag>` in `xml`, in document order.
fn reported_tags(case: &str, xml: &str) -> Vec<(String, String)> {
    subtrees(xml, "Tag")
        .iter()
        .map(|tag| {
            let key = text(tag, "Key");
            let value = optional_text(tag, "Value").unwrap_or_default();
            assert!(
                !key.is_empty(),
                "case {case:?}: expected every reported tag to carry a key, got {tag}"
            );
            (key, value)
        })
        .collect()
}

/// The tags `ListTagsForResource` reports for `resource_name`.
async fn list_tags(
    case: &str,
    router: &MultiServiceRouter,
    resource_name: &str,
) -> Vec<(String, String)> {
    let body = expect_ok(
        case,
        call(
            router,
            "ListTagsForResource",
            &[("ResourceName", resource_name)],
        )
        .await,
    );
    reported_tags(case, &body)
}

/// `AddTagsToResource` with one tag.
async fn add_tag(
    router: &MultiServiceRouter,
    resource_name: &str,
    key: &str,
    value: &str,
) -> (u16, String) {
    call(
        router,
        "AddTagsToResource",
        &[
            ("ResourceName", resource_name),
            ("Tags.Tag.1.Key", key),
            ("Tags.Tag.1.Value", value),
        ],
    )
    .await
}

/// A tag key or value carrying a control character is refused wherever a tag is written, and
/// no read of the resource ever serves it: the resource keeps exactly the tags it had.
#[tokio::test]
async fn a_tag_carrying_a_control_character_is_refused_and_never_served() {
    let router = emulator();

    // The resource the tags are written to, and the one tag it really carries.
    let created = expect_ok(
        "the tagged group",
        call(
            &router,
            "CreateDBParameterGroup",
            &[
                ("DBParameterGroupName", "emu-control-characters"),
                ("DBParameterGroupFamily", "mysql8.0"),
                ("Description", "a control-character probe"),
            ],
        )
        .await,
    );
    let arn = text(&created, "DBParameterGroupArn");
    expect_ok(
        "the valid tag",
        add_tag(&router, &arn, VALID_TAG.0, VALID_TAG.1).await,
    );
    let held: Vec<(String, String)> = vec![(VALID_TAG.0.to_string(), VALID_TAG.1.to_string())];

    for (row, character) in CONTROL_CHARACTERS {
        // The character is refused in the VALUE and in the KEY alike: both are text this
        // service stores and hands back.
        let carrying = format!("a{character}b");
        for (member, key, value) in [
            ("Tags.Value", "sim2real", carrying.as_str()),
            ("Tags.Key", carrying.as_str(), "sim2real"),
        ] {
            let case = format!("AddTagsToResource {member} carrying {row}");
            let answered = expect_error(
                &case,
                add_tag(&router, &arn, key, value).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&answered, "Message");
            assert_eq!(
                message, CONTROL_CHARACTERS_MESSAGE,
                "case {case:?}: expected {CONTROL_CHARACTERS_MESSAGE:?}, got {message:?}"
            );
            let reported = list_tags(&case, &router, &arn).await;
            assert_eq!(
                reported, held,
                "case {case:?}: a refused tag write must leave the resource as it was, got \
                 {reported:?}"
            );
        }

        // And it is refused where a CREATE carries the tags, which is the other way a tag
        // reaches a resource of this service.
        let case = format!("CreateDBCluster Tags carrying {row}");
        let answered = expect_error(
            &case,
            call(
                &router,
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", "emu-control-characters-cluster"),
                    ("Engine", "aurora-mysql"),
                    ("Tags.Tag.1.Key", "label"),
                    ("Tags.Tag.1.Value", carrying.as_str()),
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&answered, "Message");
        assert_eq!(
            message, CONTROL_CHARACTERS_MESSAGE,
            "case {case:?}: expected {CONTROL_CHARACTERS_MESSAGE:?}, got {message:?}"
        );
        let described = expect_ok(
            &case,
            call(&router, "DescribeDBClusters", &[("MaxRecords", "20")]).await,
        );
        assert!(
            subtrees(&described, "DBCluster").is_empty(),
            "case {case:?}: a refused create must store no resource at all, got {described}"
        );
    }

    // Every character that is NOT a control character is text this service stores unchanged,
    // whichever script it is written in — the rule is about the category and not about the
    // alphabet.
    for (row, value) in [
        ("a space and punctuation", "a b-c_d.e"),
        ("a non-Latin script", "\u{3bb} \u{4e2d}\u{6587}"),
        ("an emoji", "\u{1f600}"),
    ] {
        let case = format!("AddTagsToResource Tags.Value carrying {row}");
        expect_ok(&case, add_tag(&router, &arn, "text", value).await);
        let reported = list_tags(&case, &router, &arn).await;
        assert!(
            reported.contains(&("text".to_string(), value.to_string())),
            "case {case:?}: expected the tag to be stored as written, got {reported:?}"
        );
    }
}
