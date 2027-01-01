// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the calculated attribute definitions the SERVICE provides.
//!
//! The rule under test: a definition the service provides exists in a domain from the
//! moment the domain is created, so `ListCalculatedAttributeDefinitions` reports the set
//! for a domain nobody has created a definition in — each `COMPLETED`, with the empty tag
//! map and no historical-data choice of its own — and `GetCalculatedAttributeDefinition`
//! serves any one of them by name, beside whatever a caller created.
//!
//! Every entry is asserted on the service's OWN display metadata: the label and the
//! sentence the service states for that definition, which a listing and a read both report
//! and which is never the definition's internal `CalculatedAttributeName` and never
//! absent — beside the attribute and aggregation its name states.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing lives in this crate's one test harness,
//! `tests/all/domain_profile_lifecycle.rs`; the calculated-attribute request helpers in
//! `tests/all/calculated_attribute_definitions.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    standard_calculated_attribute_metadata, standard_calculated_attribute_names,
};

use crate::calculated_attribute_definitions::{
    create, create_domain_with_object_type, definition, exists_message, get, item_names, list,
};
use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_types::error_message;

/// The service's own label and sentence for every definition it provides, as the crate's
/// catalog states them — the text the wire must report for each one. The sentence is
/// itself optional: an entry whose label the service's own observation establishes and
/// whose sentence it does not carries none, and the member is then not reported at all.
fn provided_metadata(name: &str) -> (&'static str, Option<&'static str>) {
    standard_calculated_attribute_metadata(name)
        .unwrap_or_else(|| panic!("case {name:?}: expected the service to provide it"))
}

/// Every item of a listing, keyed by the name it reports.
fn items_by_name(body: &Value) -> Vec<(String, Value)> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    (
                        item.get("CalculatedAttributeName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        item.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Walk the whole listing, following its cursor, and answer every item it reported.
async fn list_every_item(
    emulator: &Emulator,
    domain: &str,
    page_size: usize,
) -> Vec<(String, Value)> {
    let mut items: Vec<(String, Value)> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            Some(cursor) => format!("?max-results={page_size}&next-token={cursor}"),
            None => format!("?max-results={page_size}"),
        };
        let (status, body) = list(emulator, domain, &query).await;
        assert_eq!(
            status, 200,
            "listing {domain:?} at page size {page_size}: expected 200, got {status} {body:?}"
        );
        items.extend(items_by_name(&body));
        match body.get("NextToken").and_then(Value::as_str) {
            Some(cursor) => token = Some(cursor.to_string()),
            None => break,
        }
        assert!(
            items.len() <= standard_calculated_attribute_names().len() + 8,
            "listing {domain:?}: the cursor must terminate, got {items:?}"
        );
    }
    items
}

/// RULE: a domain nobody has created a definition in already holds the ones the service
/// provides, and the listing reports each of them ready, with the empty tag map, labelled
/// with the service's own `DisplayName` for it and described by the service's own
/// `Description` sentence wherever one is established for it — never with the definition's
/// internal name as its label, and never with a sentence of this emulator's own for an
/// entry the service's own text is not known for.
#[tokio::test]
async fn a_new_domain_lists_the_definitions_the_service_provides() {
    let emulator = Emulator::new();
    emulator.create_domain("seeded", 90).await;

    let items = list_every_item(&emulator, "seeded", 100).await;
    let listed: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
    let provided: Vec<String> = standard_calculated_attribute_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        listed, provided,
        "case \"a fresh domain\": expected every definition the service provides, in name \
         order, got {listed:?}"
    );

    for (name, item) in &items {
        let case = name.as_str();
        let (expected_label, expected_sentence) = provided_metadata(case);
        assert_eq!(
            item.get("DisplayName").and_then(Value::as_str),
            Some(expected_label),
            "case {case:?}: expected the label {expected_label:?}, got {item:?}"
        );
        assert_ne!(
            item.get("DisplayName").and_then(Value::as_str),
            Some(case),
            "case {case:?}: a provided definition is never labelled by its own name, \
             got {item:?}"
        );
        assert_eq!(
            item.get("Description").and_then(Value::as_str),
            expected_sentence,
            "case {case:?}: expected {expected_sentence:?} as the sentence, got {item:?}"
        );
        assert_eq!(
            item.get("Status").and_then(Value::as_str),
            Some("COMPLETED"),
            "case {case:?}: a provided definition has nothing to index, so it is ready, \
             got {item:?}"
        );
        assert_eq!(
            item.get("Tags"),
            Some(&json!({})),
            "case {case:?}: expected the empty tag map, got {item:?}"
        );
        assert_eq!(
            item.get("UseHistoricalData"),
            None,
            "case {case:?}: a provided definition makes no historical-data choice, got {item:?}"
        );
    }
}

/// RULE, the reader half: each provided definition is addressable by name, reads back as
/// the listing reported it, and reports the attribute and the aggregation its NAME states,
/// in the `{ObjectTypeName.AttributeName}` form the model documents. Asserted over the
/// whole set, with the expression and statistic of each row spelled out.
#[tokio::test]
async fn each_provided_definition_is_readable_by_name() {
    let emulator = Emulator::new();
    emulator.create_domain("readdom", 90).await;

    // The attribute each name states and the aggregation it ends with. `_asset`'s own
    // purchase date for the entries whose sentence describes one that way, the asset's
    // identifier for the one that counts the objects, and the contact record for the two
    // whose sentence describes a voice call.
    let rows = [
        (
            "_asset_first_occurrence",
            "{_asset.PurchaseDate}",
            "FIRST_OCCURRENCE",
        ),
        (
            "_asset_last_occurrence",
            "{_asset.PurchaseDate}",
            "LAST_OCCURRENCE",
        ),
        ("_assets_count", "{_asset.AssetId}", "COUNT"),
        (
            "_assets_name_first_occurrence",
            "{_asset.Name}",
            "FIRST_OCCURRENCE",
        ),
        (
            "_assets_name_last_occurrence",
            "{_asset.Name}",
            "LAST_OCCURRENCE",
        ),
        ("_assets_price_average", "{_asset.Price}", "AVERAGE"),
        ("_assets_price_sum", "{_asset.Price}", "SUM"),
        ("_average_call_duration", "{CTR.CallDuration}", "AVERAGE"),
        ("_average_hold_time", "{CTR.HoldTime}", "AVERAGE"),
        // One contact record per call, so counting the contact the record is keyed by
        // counts the calls.
        ("_call_count", "{CTR.ContactId}", "COUNT"),
        // The campaign entries aggregate the communication with the customer the entry's
        // own name states, over the standard object type the service defines for one.
        (
            "_campaign_email_delivery_count",
            "{_communicationRecord.EmailDelivery}",
            "COUNT",
        ),
        (
            "_campaign_email_last_open",
            "{_communicationRecord.EmailOpen}",
            "LAST_OCCURRENCE",
        ),
        (
            "_campaign_email_open_count",
            "{_communicationRecord.EmailOpen}",
            "COUNT",
        ),
        (
            "_campaign_sms_delivery_count",
            "{_communicationRecord.SmsDelivery}",
            "COUNT",
        ),
        (
            "_campaign_sms_last_stop",
            "{_communicationRecord.SmsStop}",
            "LAST_OCCURRENCE",
        ),
        (
            "_campaign_sms_last_stop_carrier",
            "{_communicationRecord.SmsStopCarrier}",
            "LAST_OCCURRENCE",
        ),
        // The case entries aggregate the standard object type the service defines for a case
        // raised for a customer: the date its sentence says it returns, the status the
        // counting entry's own name states, and the case's own identifier for the entry that
        // counts the cases themselves.
        (
            "_case_first_occurrence",
            "{_case.CreatedDate}",
            "FIRST_OCCURRENCE",
        ),
        ("_case_last_occurrence", "{_case.CreatedDate}", "LAST_OCCURRENCE"),
        ("_cases_closed_status_count", "{_case.Status}", "COUNT"),
        ("_cases_count", "{_case.CaseId}", "COUNT"),
        ("_cases_open_status_count", "{_case.Status}", "COUNT"),
        // The device entry aggregates the standard object type the service defines for a
        // device: one object per device, so counting its identifier counts the devices.
        ("_devices_count", "{_device.DeviceId}", "COUNT"),
        // "Frequent caller" answers from how many calls were made, so it counts the contact
        // records the way `_call_count` does; the error entry reports the value seen most
        // often, which is the statistic of that name.
        ("_frequent_caller", "{CTR.ContactId}", "COUNT"),
        ("_frequent_error_faced", "{CTR.ErrorFaced}", "MAX_OCCURRENCE"),
        // The item entries aggregate the standard object type the service defines for an
        // order, the object a customer's interactions with an item are recorded on, and
        // report the value seen most often.
        ("_frequent_item_id", "{_order.ItemId}", "MAX_OCCURRENCE"),
        ("_frequent_item_title", "{_order.ItemTitle}", "MAX_OCCURRENCE"),
        // The web entries aggregate the standard object type the service defines for one
        // browsing event a site reported for the customer.
        ("_frequent_page", "{_webAnalytics.Page}", "MAX_OCCURRENCE"),
        // The payment gateway a customer paid through is recorded on the order it paid
        // for, and "most used" is the value seen most often over the orders covered.
        (
            "_frequent_payment_gateway",
            "{_order.PaymentGateway}",
            "MAX_OCCURRENCE",
        ),
        (
            "_frequent_search_query",
            "{_webAnalytics.SearchQuery}",
            "MAX_OCCURRENCE",
        ),
        // The entries naming the LAST of something a customer did on a call read the
        // contact record's own attribute for it, reported at its most recent occurrence.
        ("_last_agent_id", "{CTR.AgentId}", "LAST_OCCURRENCE"),
        ("_last_channel", "{CTR.Channel}", "LAST_OCCURRENCE"),
        ("_last_error_faced", "{CTR.ErrorFaced}", "LAST_OCCURRENCE"),
        // The item entries naming the LAST one a customer interacted with read the same
        // order attributes the frequent ones do, at their most recent occurrence.
        (
            "_last_interacted_item_id",
            "{_order.ItemId}",
            "LAST_OCCURRENCE",
        ),
        (
            "_last_interacted_item_title",
            "{_order.ItemTitle}",
            "LAST_OCCURRENCE",
        ),
        (
            "_last_search_query",
            "{_webAnalytics.SearchQuery}",
            "LAST_OCCURRENCE",
        ),
        // The device a customer last used: the standard object type the service defines for
        // one, read at its most recent occurrence.
        ("_last_used_browser", "{_device.Browser}", "LAST_OCCURRENCE"),
        (
            "_last_used_device_type",
            "{_device.DeviceType}",
            "LAST_OCCURRENCE",
        ),
        (
            "_last_visited_page",
            "{_webAnalytics.Page}",
            "LAST_OCCURRENCE",
        ),
        // The lifetime-value entries answer from the customer's TOTAL ORDER VALUE, so they
        // total the order's own value over the orders.
        ("_lifetime_value_high", "{_order.TotalPrice}", "SUM"),
        ("_lifetime_value_low", "{_order.TotalPrice}", "SUM"),
        // The entries naming the MAXIMUM of a reading aggregate it as the modelled statistic
        // of that name.
        (
            "_max_scroll_percentage",
            "{_webAnalytics.ScrollPercentage}",
            "MAXIMUM",
        ),
        (
            "_max_session_duration",
            "{_webAnalytics.SessionDuration}",
            "MAXIMUM",
        ),
        ("_maximum_hold_time", "{CTR.HoldTime}", "MAXIMUM"),
        ("_most_frequent_channel", "{CTR.Channel}", "MAX_OCCURRENCE"),
    ];
    assert_eq!(
        rows.len(),
        standard_calculated_attribute_names().len(),
        "case \"the table\": every provided definition must have a row, got {:?}",
        standard_calculated_attribute_names()
    );

    let listed = list_every_item(&emulator, "readdom", 100).await;
    for (name, expression, statistic) in rows {
        let case = name;
        let (status, read) = get(&emulator, "readdom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a provided definition to be readable, got {status} {read:?}"
        );
        let item = listed
            .iter()
            .find(|(listed_name, _)| listed_name == name)
            .map(|(_, item)| item.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report it"));
        for member in ["DisplayName", "Description", "Status", "Tags"] {
            assert_eq!(
                read.get(member),
                item.get(member),
                "case {case:?}: the reader and the listing must agree on {member}, got {:?} \
                 and {:?}",
                read.get(member),
                item.get(member)
            );
        }
        assert_eq!(
            (
                read.pointer("/AttributeDetails/Expression")
                    .and_then(Value::as_str),
                read.get("Statistic").and_then(Value::as_str)
            ),
            (Some(expression), Some(statistic)),
            "case {case:?}: expected the attribute and aggregation its name states, got {read:?}"
        );
        assert_eq!(
            read.pointer("/Readiness/ProgressPercentage")
                .and_then(Value::as_i64),
            Some(100),
            "case {case:?}: a provided definition has nothing left to index, got {read:?}"
        );
    }

    // A name the catalog does not hold is not a provided definition, even when it carries
    // the same leading underscore: the reader refuses it as absent.
    let (status, read) = get(&emulator, "readdom", "_my_own_total").await;
    assert_eq!(
        status, 404,
        "case \"a name the service does not provide\": expected 404, got {status} {read:?}"
    );
}

/// RULE, beside a caller's own: a created definition is listed alongside the provided ones
/// and does not displace them, and the listing pages through the whole set.
#[tokio::test]
async fn a_created_definition_is_listed_beside_the_provided_ones() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "mixdom", 30).await;

    let (status, created) = create(&emulator, "mixdom", "Order_Total", definition("SUM")).await;
    assert_eq!(
        status, 200,
        "case \"the created definition\": expected 200, got {status} {created:?}"
    );

    let provided = standard_calculated_attribute_names();
    // One page at the modelled maximum, and the same set walked one item at a time: the
    // cursor must report each definition exactly once either way.
    for page_size in [1usize, 7, 100] {
        let listed: Vec<String> = list_every_item(&emulator, "mixdom", page_size)
            .await
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let mut expected: Vec<String> = provided.iter().map(|name| (*name).to_string()).collect();
        expected.push("Order_Total".to_string());
        expected.sort();
        assert_eq!(
            listed, expected,
            "case \"page size {page_size}\": expected the created definition beside every \
             provided one, in name order, got {listed:?}"
        );
    }

    // A provided definition is a definition like any other: the name is taken, so a create
    // of it is refused as already existing.
    let (status, refused) = create(&emulator, "mixdom", "_assets_count", definition("COUNT")).await;
    assert_eq!(
        status, 400,
        "case \"a create of a provided name\": expected 400, got {status} {refused:?}"
    );
    // A name the catalog does NOT hold is free, leading underscore and all.
    let (status, admitted) = create(&emulator, "mixdom", "_my_own_total", definition("SUM")).await;
    assert_eq!(
        status, 200,
        "case \"a name the service does not provide\": expected 200, got {status} {admitted:?}"
    );

    // Another domain holds its own copies: the set is per domain, not shared state.
    emulator.create_domain("otherdom", 90).await;
    let (status, other) = list(&emulator, "otherdom", "?max-results=100").await;
    assert_eq!(
        status, 200,
        "case \"another domain\": expected 200, got {status} {other:?}"
    );
    assert!(
        !item_names(&other).contains(&"Order_Total".to_string()),
        "case \"another domain\": a created definition belongs to its own domain, got {other:?}"
    );
    assert!(
        item_names(&other).contains(&"_assets_count".to_string()),
        "case \"another domain\": every domain holds the provided definitions, got {other:?}"
    );
}

/// RULE, the text itself: the label and the sentence of a definition the service provides
/// are the service's OWN fixed text, so the listing and the reader report that text, the
/// same for every domain, and neither is ever derived from the definition's own name. The
/// rows below are that text, one per definition the catalog holds (its source is an
/// observation of the service — the catalog in
/// `src/state/standard_calculated_attributes.rs` records which); asserting them here pins
/// the text on the wire rather than against the crate's own constant. A row whose sentence
/// is `None` is a definition the service provides whose own sentence that observation does
/// not state: the member is then absent rather than carrying text of this emulator's own.
#[tokio::test]
async fn the_provided_definitions_report_the_display_metadata_of_the_service() {
    let emulator = Emulator::new();
    emulator.create_domain("labeldom", 90).await;

    let rows = [
        (
            "_asset_first_occurrence",
            "First asset purchased date",
            Some("Returns purchase date of the customer's first asset."),
        ),
        (
            "_asset_last_occurrence",
            "Last asset purchased date",
            Some("Returns purchase date of the customer's last asset."),
        ),
        (
            "_assets_count",
            "Count of assets",
            Some("Returns the count of assets for a customer."),
        ),
        (
            "_assets_name_first_occurrence",
            "First asset name",
            // The one sentence the service writes without a full stop.
            Some("Returns name of the customer's first asset"),
        ),
        (
            "_assets_name_last_occurrence",
            "Last asset name",
            Some("Returns name of the customer's last asset."),
        ),
        (
            "_assets_price_average",
            "Average asset price",
            Some("Returns customer's average asset price."),
        ),
        (
            "_assets_price_sum",
            "Total asset price",
            Some("Returns customer's total asset price."),
        ),
        (
            "_average_call_duration",
            "Customer's average call duration",
            Some("Returns customer's average call duration for voice calls."),
        ),
        (
            "_average_hold_time",
            "Customer's average hold time",
            Some("Returns customer's average hold time for voice calls."),
        ),
        (
            "_call_count",
            "Call count",
            Some(
                "Returns the number of distinct calls a customer has made within the \
                 configured time range.",
            ),
        ),
        (
            "_campaign_email_delivery_count",
            "Email delivery count",
            Some("Returns the number of times emails were delivered to a customer."),
        ),
        (
            "_campaign_email_last_open",
            "Last email open date",
            Some("Returns the last email open date of the customer."),
        ),
        (
            "_campaign_email_open_count",
            "Email open count",
            Some("Returns the number of times emails were opened by a customer."),
        ),
        (
            "_campaign_sms_delivery_count",
            "SMS delivered count",
            Some("Returns the number of times SMS were delivered to a customer."),
        ),
        (
            "_campaign_sms_last_stop",
            "Last SMS blocked date",
            Some("Returns the last SMS blocked date of the customer."),
        ),
        (
            "_campaign_sms_last_stop_carrier",
            "Last SMS carrier blocked date",
            Some("Returns the last SMS carrier blocked date of the customer."),
        ),
        (
            "_case_first_occurrence",
            "First case created date",
            Some("Returns created date of the customer's first case."),
        ),
        (
            "_case_last_occurrence",
            "Last case created date",
            Some("Returns created date of the customer's last case."),
        ),
        (
            "_cases_closed_status_count",
            "Count of closed cases",
            Some("Returns the count of customer's closed cases."),
        ),
        (
            "_cases_count",
            "Count of cases",
            Some("Returns the count of customer's cases for a customer."),
        ),
        (
            "_cases_open_status_count",
            "Count of open cases",
            Some("Returns the count of customer's open cases."),
        ),
        (
            "_devices_count",
            "Count of devices",
            Some("Returns the count of devices for a customer."),
        ),
        (
            "_frequent_caller",
            "Frequent caller",
            Some("Returns true or false based on the number of times a customer has called."),
        ),
        (
            "_frequent_error_faced",
            // The one label the service writes as a sentence, full stop and all.
            "Most frequently faced error.",
            Some("Returns the most frequently faced error by the customer."),
        ),
        (
            "_frequent_item_id",
            "Most frequently interacted item id.",
            Some("Returns the customer's most frequently interacted item id."),
        ),
        (
            "_frequent_item_title",
            "Most frequently interacted item title.",
            Some("Returns the customer's most frequently interacted item title."),
        ),
        (
            "_frequent_page",
            "Most frequently visited web page",
            Some("Returns the most frequently visited web page by the customer."),
        ),
        (
            "_frequent_payment_gateway",
            "Most used payment gateway",
            Some("Returns the most used payment gateway by the customer."),
        ),
        (
            "_frequent_search_query",
            "Most frequent search query",
            Some("Returns the most frequent search query of the customer."),
        ),
        (
            "_last_agent_id",
            "Last agent identifier",
            Some("Returns identifier of the last agent customer connected with."),
        ),
        (
            "_last_channel",
            "Last channel",
            Some(
                "Returns customer's last communication channel. Channels include voice, chat, \
                 task.",
            ),
        ),
        (
            "_last_error_faced",
            "Last error faced",
            Some("Returns the last error faced by the customer."),
        ),
        (
            "_last_interacted_item_id",
            "Last interacted item id",
            Some("Returns the customer's last interacted item id."),
        ),
        (
            "_last_interacted_item_title",
            "Last interacted item title",
            Some("Returns the customer's last interacted item title."),
        ),
        (
            "_last_search_query",
            "Last search query",
            Some("Returns the last search query of the customer."),
        ),
        (
            "_last_used_browser",
            "Last used device browser",
            Some("Returns the last used browser by the customer."),
        ),
        (
            "_last_used_device_type",
            "Last used device type",
            Some("Returns the last used device type by the customer."),
        ),
        (
            "_last_visited_page",
            "Last visited web page",
            Some("Returns the last visited web page by the customer."),
        ),
        (
            "_lifetime_value_high",
            "High lifetime value",
            Some(
                "Returns true if a customer's total order value exceeds the high lifetime \
                 value threshold.",
            ),
        ),
        (
            "_lifetime_value_low",
            "Low lifetime value",
            Some(
                "Returns true if a customer's total order value is below the low lifetime \
                 value threshold.",
            ),
        ),
        (
            "_max_scroll_percentage",
            "Maximum scroll depth percentage",
            Some("Returns the maximum scroll depth percentage for the customer."),
        ),
        (
            "_max_session_duration",
            "Maximum session duration",
            Some("Returns the maximum session duration of the customer."),
        ),
        (
            "_maximum_hold_time",
            "Customer's maximum hold time",
            Some("Returns customer's maximum hold time for voice calls in the past month."),
        ),
        (
            "_most_frequent_channel",
            "Most frequent channel",
            Some(
                "Returns customer's frequently used communication channel. Channels include \
                 voice, chat, task.",
            ),
        ),
    ];
    assert_eq!(
        rows.len(),
        standard_calculated_attribute_names().len(),
        "case \"the table\": every provided definition must have a row, got {:?}",
        standard_calculated_attribute_names()
    );

    let listed = list_every_item(&emulator, "labeldom", 100).await;
    for (name, label, sentence) in rows {
        let case = name;
        let item = listed
            .iter()
            .find(|(listed_name, _)| listed_name == name)
            .map(|(_, item)| item.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report it"));
        assert_eq!(
            (
                item.get("DisplayName").and_then(Value::as_str),
                item.get("Description").and_then(Value::as_str)
            ),
            (Some(label), sentence),
            "case {case:?}: expected the service's own label and sentence in the listing, \
             got {item:?}"
        );

        let (status, read) = get(&emulator, "labeldom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a provided definition to be readable, got {status} {read:?}"
        );
        assert_eq!(
            (
                read.get("DisplayName").and_then(Value::as_str),
                read.get("Description").and_then(Value::as_str)
            ),
            (Some(label), sentence),
            "case {case:?}: expected the same label and sentence from the reader, got {read:?}"
        );
    }
}

/// RULE, the catalog's place in the listing: the set the service provides is reported WHOLE,
/// each definition at its own place in name order, so a definition a caller created is
/// reported at its own place too and never takes the position of a provided one or ends the
/// listing before the rest of the set.
///
/// Driven over caller names that sort BEFORE and AFTER every provided name — a name's first
/// character decides, and the leading underscore the service writes its own names with sits
/// between the upper-case and the lower-case letters `CalculatedAttributeName`'s pattern
/// allows — so the created definition lands at each end of the set, and over the page sizes
/// `MaxResults` bounds (1 and its modelled maximum 100).
#[tokio::test]
async fn the_provided_set_is_reported_whole_and_in_place_beside_a_created_one() {
    let emulator = Emulator::new();

    for (case, domain, created) in [
        (
            "a caller's name sorting before every provided one",
            "beforedom",
            "Order_Total",
        ),
        (
            "a caller's name sorting after every provided one",
            "afterdom",
            "order_total",
        ),
    ] {
        create_domain_with_object_type(&emulator, domain, 30).await;
        let (status, body) = create(&emulator, domain, created, definition("SUM")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created definition admitted, got {status} {body:?}"
        );

        let mut expected: Vec<String> = standard_calculated_attribute_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        expected.push(created.to_string());
        expected.sort();

        for page_size in [1usize, 100] {
            let items = list_every_item(&emulator, domain, page_size).await;
            let listed: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
            assert_eq!(
                listed, expected,
                "case {case:?} at page size {page_size}: expected every provided definition at \
                 its place in name order beside the created one, got {listed:?}"
            );

            // Each position the provided set occupies holds that definition, labelled by the
            // service — never the created definition standing in for it.
            for (position, (name, item)) in items.iter().enumerate() {
                if name == created {
                    continue;
                }
                let (label, _) = provided_metadata(name);
                assert_eq!(
                    (
                        expected.get(position).map(String::as_str),
                        item.get("DisplayName").and_then(Value::as_str)
                    ),
                    (Some(name.as_str()), Some(label)),
                    "case {case:?} at page size {page_size}: expected {name:?} at position \
                     {position} labelled {label:?}, got {item:?}"
                );
            }
        }
    }
}

/// RULE, the consequence of a definition the service PROVIDES existing from the moment the
/// domain does: its name is already taken in every domain, so a reader serves it at once and
/// a create of that name is refused as already existing — the same refusal a create of a
/// name a caller already took gets — without replacing what the service provides.
///
/// Driven over one row per object type the catalog aggregates over, so the rule is asserted
/// across the whole provided set rather than on one family of it: the standard profile
/// objects (`_asset`, `_case`, `_device`, `_order`, `_webAnalytics`), the communication
/// record and the contact centre's contact records.
#[tokio::test]
async fn a_provided_name_is_taken_in_every_domain() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "takendom", 30).await;

    for case in [
        "_assets_price_sum",
        "_campaign_email_open_count",
        "_cases_open_status_count",
        "_devices_count",
        "_frequent_item_id",
        "_frequent_page",
        "_frequent_payment_gateway",
        "_frequent_search_query",
        "_last_agent_id",
        "_last_channel",
        "_last_error_faced",
        "_last_interacted_item_title",
        "_last_used_device_type",
        "_last_visited_page",
        "_lifetime_value_high",
        "_lifetime_value_low",
        "_max_scroll_percentage",
        "_max_session_duration",
        "_maximum_hold_time",
        "_most_frequent_channel",
    ] {
        let (label, sentence) = provided_metadata(case);

        let (status, read) = get(&emulator, "takendom", case).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the provided definition served at once, got {status} \
             {read:?}"
        );

        let (status, refused) = create(&emulator, "takendom", case, definition("SUM")).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a create of a provided name refused, got {status} \
             {refused:?}"
        );
        assert_eq!(
            (error_code(&refused), error_message(&refused)),
            ("BadRequestException", exists_message(case).as_str()),
            "case {case:?}: expected the already-exists refusal naming it, got {refused:?}"
        );

        // The refused create replaced nothing: the service's own definition is still what
        // the reader serves.
        let (status, after) = get(&emulator, "takendom", case).await;
        assert_eq!(
            (
                status,
                after.get("DisplayName").and_then(Value::as_str),
                after.get("Description").and_then(Value::as_str)
            ),
            (200, Some(label), sentence),
            "case {case:?}: expected the provided definition untouched by the refused create, \
             got {status} {after:?}"
        );
    }
}
