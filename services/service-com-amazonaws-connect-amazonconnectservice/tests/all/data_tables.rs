// SPDX-License-Identifier: CC0-1.0

//! The DATA TABLES of an instance: what `CreateDataTable` records and what a read of the table
//! reports back, driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a create mints the resource from the request it was given and the state the account
//! holds, and what it STORED is what every later read of that table reports — so the properties a
//! create carries come back unchanged, under an identifier and an ARN the create minted for them,
//! while a request the rule excludes creates nothing at all:
//!
//! * the instance the table is created in has to exist ("The unique identifier for the Amazon
//!   Connect instance where the data table will be created");
//! * the `Name` is judged after its surrounding whitespace is trimmed ("have 1-127 characters.
//!   Whitespace must be trimmed first"), may not open with a prefix the plane keeps for its own
//!   names ("Must not start with the reserved case insensitive values 'connect:' and 'aws:'") and
//!   has to be free inside that instance ("Must be unique for the instance using case-insensitive
//!   comparison");
//! * the instance may hold no more tables than the published quota ("The number of tables per
//!   instance is limited to 100 per instance").
//!
//! A table is stored with neither attributes nor values, which "is a valid state for a table", and
//! a read addresses it by the identifier the create minted or by the table's ARN, "with or without
//! a version alias" (`DescribeDataTable$DataTableId`).
//!
//! The rows differ along what the rule generalises over: which properties the create carries and
//! which it leaves out, each value the lock-level enum admits, the form of the name, the label a
//! read addresses the table by, how many tables the instance already holds, and which account
//! holds the instance.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{connect_managed, label, looks_like_a_uuid, Answer, Connect};

/// The published quota on the data tables of one instance, written out here rather than read off
/// the implementation so the suite pins the number itself: "The number of tables per instance is
/// limited to 100 per instance" (`CreateDataTable`).
const TABLES_PER_INSTANCE: usize = 100;

/// Every value `DataTableLockLevel` admits
/// (`smithy_query(query="shape",shape="DataTableLockLevel")` -> NONE, DATA_TABLE, PRIMARY_VALUE,
/// ATTRIBUTE, VALUE), so a create is driven with each of them rather than with one.
const LOCK_LEVELS: [&str; 5] = ["NONE", "DATA_TABLE", "PRIMARY_VALUE", "ATTRIBUTE", "VALUE"];

/// Every value `DataTableStatus` admits
/// (`smithy_query(query="shape",shape="DataTableStatus")` -> PUBLISHED), which is the status a
/// create may ask for.
const TABLE_STATUS: &str = "PUBLISHED";

/// The aliases a label may carry after the identifier or the ARN it addresses a table by, the two
/// the model names as the service's own (`DataTable$Version` -> "a unique identifier and alias for
/// customer managed versions (not $LATEST or $SAVED)").
const VERSION_ALIASES: [&str; 2] = ["$LATEST", "$SAVED"];

/// The sentences this suite pins, written out here rather than read off the implementation.
const INSTANCE_NOT_FOUND: &str = "Instance not found.";
/// See [`INSTANCE_NOT_FOUND`].
const SPECIFIED_RESOURCE_NOT_FOUND: &str = "The specified resource was not found.";
/// See [`INSTANCE_NOT_FOUND`].
const NAME_ALREADY_EXISTS: &str = "A resource with the specified name already exists.";
/// See [`INSTANCE_NOT_FOUND`].
const INVALID_NAME: &str = "Invalid parameter: Name";

/// An identifier of the form this service mints that names no table of any instance.
const ABSENT_TABLE: &str = "99999999-8888-7777-6666-555555555555";

/// The `Message` member of an answered error — the member name this model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// `CreateDataTable`: `PUT /data-tables/{InstanceId}`.
async fn create_data_table(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer("PUT", &format!("/data-tables/{instance_id}"), Some(body))
        .await
}

/// `DescribeDataTable`: `GET /data-tables/{InstanceId}/{DataTableId}`. The label is bound to a
/// non-greedy path segment, so an ARN's `:` and `/` travel percent-encoded.
async fn describe_data_table(connect: &Connect, instance_id: &str, label_value: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/data-tables/{instance_id}/{}", label(label_value)),
            None,
        )
        .await
}

/// A `CreateDataTable` body carrying only the members the model requires.
fn table_body(name: &str) -> Value {
    json!({
        "Name": name,
        "TimeZone": "America/New_York",
        "ValueLockLevel": "NONE",
        "Status": TABLE_STATUS,
    })
}

/// An instance to create tables in, with its identifier and its ARN.
async fn instance(connect: &Connect, alias: &str) -> (String, String) {
    connect.create_instance(connect_managed(alias)).await
}

/// RULE: what a create stored is what a read reports — every property the request carried comes
/// back unchanged under the identifier and ARN the create minted, and a property the request left
/// out is reported as absent rather than invented.
///
/// The rows differ along what the rule generalises over: the members the create carries (the
/// required ones alone, a description, tags, both), each value the lock-level enum admits, and the
/// form of the name (letters and spaces, digits, the punctuation the name expression publishes).
#[tokio::test]
async fn a_created_data_table_is_read_back_as_it_was_created() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = instance(&connect, "data-table-round-trip").await;

    // (case, the name, the description, the time zone, the lock level, the tags)
    type Row = (
        &'static str,
        &'static str,
        Option<&'static str>,
        &'static str,
        &'static str,
        Option<Value>,
    );
    let rows: Vec<Row> = vec![
        (
            "the required members alone",
            "prices",
            None,
            "UTC",
            LOCK_LEVELS[0],
            None,
        ),
        (
            "a description as well",
            "price per unit",
            Some("What one unit costs, by region"),
            "America/New_York",
            LOCK_LEVELS[1],
            None,
        ),
        (
            "tags as well",
            "2026 targets",
            None,
            "Europe/Dublin",
            LOCK_LEVELS[2],
            Some(json!({ "team": "support", "stage": "prod" })),
        ),
        (
            "a description and tags",
            "a-b_c.d:e=f@g'h|i",
            Some("A name carrying the punctuation the expression publishes"),
            "Asia/Tokyo",
            LOCK_LEVELS[3],
            Some(json!({ "owner": "platform" })),
        ),
        (
            "a name of digits",
            "2027",
            Some("Digits name a table too"),
            "Australia/Sydney",
            LOCK_LEVELS[4],
            Some(json!({ "team": "support" })),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, name, description, time_zone, lock_level, tags) in rows {
        let mut body = json!({
            "Name": name,
            "TimeZone": time_zone,
            "ValueLockLevel": lock_level,
            "Status": TABLE_STATUS,
        });
        if let Some(description) = description {
            body["Description"] = json!(description);
        }
        if let Some(tags) = tags.clone() {
            body["Tags"] = tags;
        }

        let created = create_data_table(&connect, &instance_id, body.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateDataTable {body} must be served, got {} {}",
            created.status, created.body
        );
        let id = created.body["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an Id, got {}", created.body))
            .to_string();
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: the minted identifier has the form this service mints, got {id:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: every create mints its own identifier, got {id:?} again"
        );
        minted.push(id.clone());
        let expected_arn = format!("{instance_arn}/data-table/{id}");
        assert_eq!(
            created.body["Arn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: the table's ARN hangs off its instance's, got {}",
            created.body
        );
        let created_lock_version = created.body["LockVersion"]["DataTable"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !created_lock_version.is_empty(),
            "case {case:?}: the create answers the table's lock version, got {}",
            created.body
        );

        let read = describe_data_table(&connect, &instance_id, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: DescribeDataTable of the created table must be served, got {} {}",
            read.status, read.body
        );
        let table = &read.body["DataTable"];
        for (member, want) in [
            ("Name", json!(name)),
            ("Id", json!(id)),
            ("Arn", json!(expected_arn)),
            ("TimeZone", json!(time_zone)),
            ("ValueLockLevel", json!(lock_level)),
            ("Status", json!(TABLE_STATUS)),
            ("LastModifiedRegion", json!("us-east-1")),
        ] {
            assert_eq!(
                table[member], want,
                "case {case:?}: the read reports {member} as it was created, expected {want}, got \
                 {}",
                table[member]
            );
        }
        assert_eq!(
            table["Description"],
            description.map_or(Value::Null, |text| json!(text)),
            "case {case:?}: the read reports the description as it was created, got {}",
            table["Description"]
        );
        assert_eq!(
            table["Tags"],
            tags.clone().unwrap_or(Value::Null),
            "case {case:?}: the read reports the tags as they were created, got {}",
            table["Tags"]
        );
        assert_eq!(
            table["LockVersion"]["DataTable"].as_str(),
            Some(created_lock_version.as_str()),
            "case {case:?}: the read reports the lock version the create answered, got {}",
            table["LockVersion"]
        );
        // A table carries a customer managed version only once one is published for it, and this
        // one has none.
        for member in ["Version", "VersionDescription"] {
            assert_eq!(
                table[member],
                Value::Null,
                "case {case:?}: a table with no published version reports no {member}, got {}",
                table[member]
            );
        }
        for member in ["CreatedTime", "LastModifiedTime"] {
            let reported = table[member].as_f64().unwrap_or_default();
            assert!(
                reported > 0.0,
                "case {case:?}: the read reports a {member}, got {}",
                table[member]
            );
        }
    }
}

/// RULE: a read reaches the table whichever way the request spelled its label — the identifier the
/// create minted, the table's ARN, or either of those followed by a version alias this service
/// publishes — and a label that addresses no table of the instance is reported missing.
#[tokio::test]
async fn a_data_table_resolves_by_every_label_that_addresses_it() {
    let connect = Connect::new();
    let (instance_id, _) = instance(&connect, "data-table-labels").await;
    let created = create_data_table(&connect, &instance_id, table_body("prices")).await;
    assert_eq!(
        created.status, 200,
        "CreateDataTable must be served, got {} {}",
        created.status, created.body
    );
    let id = created.body["Id"].as_str().expect("an Id").to_string();
    let arn = created.body["Arn"].as_str().expect("an Arn").to_string();

    // (case, the label, whether it addresses the table)
    let mut rows: Vec<(String, String, bool)> = vec![
        ("the minted identifier".to_string(), id.clone(), true),
        ("the table's ARN".to_string(), arn.clone(), true),
        (
            "an identifier no instance holds".to_string(),
            ABSENT_TABLE.to_string(),
            false,
        ),
        (
            "the ARN of a table no instance holds".to_string(),
            format!("{arn}-other"),
            false,
        ),
        (
            "a customer managed version nothing published".to_string(),
            format!("{arn}:v2"),
            false,
        ),
        (
            "the identifier under a customer managed version".to_string(),
            format!("{id}:v2"),
            false,
        ),
    ];
    for alias in VERSION_ALIASES {
        rows.push((
            format!("the ARN under the {alias} alias"),
            format!("{arn}:{alias}"),
            true,
        ));
        rows.push((
            format!("the identifier under the {alias} alias"),
            format!("{id}:{alias}"),
            true,
        ));
    }

    for (case, label, addresses) in rows {
        let read = describe_data_table(&connect, &instance_id, &label).await;
        if addresses {
            assert_eq!(
                read.status, 200,
                "case {case:?}: {label} addresses the table, got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.body["DataTable"]["Id"].as_str(),
                Some(id.as_str()),
                "case {case:?}: the label reaches the table it addresses, got {}",
                read.body
            );
        } else {
            assert_eq!(
                (read.status, read.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: {label} addresses no table, got {} {} {}",
                read.status,
                read.error_code,
                read.body
            );
            assert_eq!(
                message_of(&read.body),
                SPECIFIED_RESOURCE_NOT_FOUND,
                "case {case:?}: the refusal states the plane's sentence, got {}",
                read.body
            );
        }
    }
}

/// RULE: a name is held to the requirements its member publishes before any state is resolved, and
/// a name an instance already holds — ignoring case and surrounding whitespace — is refused as the
/// duplicate it is, while the same name in ANOTHER instance is free.
///
/// The rows differ along the form of the name: its case, its surrounding whitespace, each reserved
/// prefix, and names that carry no characters at all once trimmed.
#[tokio::test]
async fn a_data_table_name_is_unique_in_its_instance_and_outside_the_reserved_prefixes() {
    let connect = Connect::new();
    let (instance_id, _) = instance(&connect, "data-table-names").await;
    let (other_instance_id, _) = instance(&connect, "data-table-names-elsewhere").await;

    let taken = create_data_table(&connect, &instance_id, table_body("price per unit")).await;
    assert_eq!(
        taken.status, 200,
        "the first create must be served, got {} {}",
        taken.status, taken.body
    );

    // (case, the name, the status, the error code, the sentence). A served row answers 200 with no
    // error code and no sentence.
    let rows: Vec<(&str, &str, u16, &str, &str)> = vec![
        (
            "the same name again",
            "price per unit",
            409,
            "DuplicateResourceException",
            NAME_ALREADY_EXISTS,
        ),
        (
            "the same name in another case",
            "PRICE PER UNIT",
            409,
            "DuplicateResourceException",
            NAME_ALREADY_EXISTS,
        ),
        (
            "the same name padded with whitespace",
            "  price per unit  ",
            409,
            "DuplicateResourceException",
            NAME_ALREADY_EXISTS,
        ),
        (
            "the reserved service prefix",
            "connect:prices",
            400,
            "InvalidParameterException",
            INVALID_NAME,
        ),
        (
            "the reserved service prefix in another case",
            "CoNnEcT:prices",
            400,
            "InvalidParameterException",
            INVALID_NAME,
        ),
        (
            "the reserved cloud prefix",
            "aws:prices",
            400,
            "InvalidParameterException",
            INVALID_NAME,
        ),
        (
            "a name of one space",
            " ",
            400,
            "InvalidParameterException",
            INVALID_NAME,
        ),
        (
            "a name of nothing but whitespace",
            "      ",
            400,
            "InvalidParameterException",
            INVALID_NAME,
        ),
        ("a name the instance does not hold", "prices", 200, "", ""),
        (
            "a name that differs only inside",
            "priceperunit",
            200,
            "",
            "",
        ),
    ];

    for (case, name, status, error_code, sentence) in rows {
        let answered = create_data_table(&connect, &instance_id, table_body(name)).await;
        assert_eq!(
            (answered.status, answered.error_code.as_str()),
            (status, error_code),
            "case {case:?}: expected {status} {error_code:?}, got {} {} {}",
            answered.status,
            answered.error_code,
            answered.body
        );
        if !sentence.is_empty() {
            assert_eq!(
                message_of(&answered.body),
                sentence,
                "case {case:?}: expected {sentence:?}, got {}",
                answered.body
            );
        }
    }

    // The same name is free in another instance: uniqueness is a rule inside one instance.
    let elsewhere =
        create_data_table(&connect, &other_instance_id, table_body("price per unit")).await;
    assert_eq!(
        elsewhere.status, 200,
        "a name another instance holds is free here, got {} {}",
        elsewhere.status, elsewhere.body
    );
}

/// RULE: a request this plane cannot serve creates NOTHING — the instance has to exist, a tag key
/// inside the namespace AWS keeps for its own tags refuses the whole request, and the instance may
/// hold no more tables than the published quota.
#[tokio::test]
async fn a_refused_create_stores_no_data_table() {
    let connect = Connect::new();
    let (instance_id, _) = instance(&connect, "data-table-refusals").await;

    // An instance this account does not hold.
    let absent = create_data_table(&connect, ABSENT_TABLE, table_body("prices")).await;
    assert_eq!(
        (absent.status, absent.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "an instance this account does not hold is refused, got {} {} {}",
        absent.status,
        absent.error_code,
        absent.body
    );
    assert_eq!(
        message_of(&absent.body),
        INSTANCE_NOT_FOUND,
        "the refusal states the plane's sentence for a missing instance, got {}",
        absent.body
    );
    let read = describe_data_table(&connect, ABSENT_TABLE, ABSENT_TABLE).await;
    assert_eq!(
        message_of(&read.body),
        INSTANCE_NOT_FOUND,
        "a read of a table in an instance this account does not hold states the same, got {}",
        read.body
    );

    // A tag key inside the namespace AWS keeps for its own tags.
    let mut reserved = table_body("tagged by aws");
    reserved["Tags"] = json!({ "aws:created-by": "someone" });
    let refused = create_data_table(&connect, &instance_id, reserved).await;
    assert_eq!(
        refused.status, 400,
        "a reserved tag key refuses the whole create, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        stored_tables(&connect, &instance_id),
        0,
        "no refused create stored a table"
    );

    // The published quota, filled one table at a time and then exceeded.
    for index in 0..TABLES_PER_INSTANCE {
        let created =
            create_data_table(&connect, &instance_id, table_body(&format!("table-{index}"))).await;
        assert_eq!(
            created.status, 200,
            "the create of table {index} is inside the quota, got {} {}",
            created.status, created.body
        );
    }
    assert_eq!(
        stored_tables(&connect, &instance_id),
        TABLES_PER_INSTANCE,
        "the instance holds the tables the creates stored"
    );
    let past_quota =
        create_data_table(&connect, &instance_id, table_body("one table too many")).await;
    assert_eq!(
        (past_quota.status, past_quota.error_code.as_str()),
        (402, "ServiceQuotaExceededException"),
        "a create past the published quota is refused, got {} {} {}",
        past_quota.status,
        past_quota.error_code,
        past_quota.body
    );
    assert_eq!(
        stored_tables(&connect, &instance_id),
        TABLES_PER_INSTANCE,
        "the refused create stored no table"
    );
}

/// How many data tables the instance holds, counted through this service's own store so a refused
/// create cannot hide a record behind a reader that does not report it.
fn stored_tables(connect: &Connect, instance_id: &str) -> usize {
    let state = connect_state::service_state(connect.engine())
        .expect("the shared in-memory engine carries this service's store");
    let store = state.lock();
    store
        .instances
        .get(instance_id)
        .unwrap_or_else(|| panic!("the store holds the instance {instance_id}"))
        .data_tables
        .len()
}

/// RULE: a description is held to the expression its shape PUBLISHES — every non-control
/// character, plus a carriage return, a line feed and a tab — inside that member's own length
/// bound, and a description outside either is refused as the parameter it is, with nothing stored.
///
/// The rows differ along what the rule generalises over: ordinary text, punctuation, a letter
/// outside ASCII, the whitespace characters the class names, a control character it does not, and
/// both ends of the published length bound.
#[tokio::test]
async fn a_data_table_description_follows_the_expression_its_shape_publishes() {
    let connect = Connect::new();
    let (instance_id, _) = instance(&connect, "data-table-descriptions").await;

    // The published maximum of `DataTableDescription`
    // (`smithy_query(query="shape",shape="DataTableDescription")` -> length min 0 max 250).
    const DESCRIPTION_MAXIMUM: usize = 250;

    // (case, the description, whether the create is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "ordinary text",
            "What one unit costs, by region".to_string(),
            true,
        ),
        (
            "punctuation",
            "Prices (2026) — per unit; see #notes!".to_string(),
            true,
        ),
        (
            "a letter outside ASCII",
            "Préstamos por región".to_string(),
            true,
        ),
        (
            "the whitespace characters the class names",
            "One line\r\n\tand another".to_string(),
            true,
        ),
        (
            "a description at the published maximum",
            "a".repeat(DESCRIPTION_MAXIMUM),
            true,
        ),
        (
            "a description one past the published maximum",
            "a".repeat(DESCRIPTION_MAXIMUM + 1),
            false,
        ),
        (
            "a control character the class does not name",
            "a\u{7}b".to_string(),
            false,
        ),
        ("an empty description", String::new(), false),
        (
            "a description of nothing but whitespace",
            "   \t  ".to_string(),
            false,
        ),
    ];

    for (index, (case, description, served)) in rows.into_iter().enumerate() {
        let mut body = table_body(&format!("described-{index}"));
        body["Description"] = json!(description);
        let answered = create_data_table(&connect, &instance_id, body).await;
        if served {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the create must be served, got {} {}",
                answered.status, answered.body
            );
            let id = answered.body["Id"].as_str().expect("an Id").to_string();
            let read = describe_data_table(&connect, &instance_id, &id).await;
            assert_eq!(
                read.body["DataTable"]["Description"],
                json!(description),
                "case {case:?}: the read reports the description as it was created, got {}",
                read.body
            );
        } else {
            assert_eq!(
                (answered.status, answered.error_code.as_str()),
                (400, "InvalidParameterException"),
                "case {case:?}: the create is refused, got {} {} {}",
                answered.status,
                answered.error_code,
                answered.body
            );
            assert_eq!(
                message_of(&answered.body),
                "Invalid parameter: Description",
                "case {case:?}: the refusal names the member, got {}",
                answered.body
            );
        }
    }
}
