// SPDX-License-Identifier: CC0-1.0

//! The calculated attribute definitions the SERVICE provides in every domain: the
//! definitions `ListCalculatedAttributeDefinitions` reports beside the ones a caller
//! created, and `GetCalculatedAttributeDefinition` serves for one of them.
//!
//! RULE: a calculated attribute definition the SERVICE provides exists in a domain from
//! the moment the domain is created, so the definition readers report it without any
//! caller having created one. These definitions are not created by a caller, which is why
//! the catalog below is a constant of this crate and [`super::Domain::new`] seeds a new
//! domain's definition map from it: every domain holds the same set, under the same names,
//! and a caller discovers them exactly as it discovers its own.
//!
//! RULE, the display metadata: a definition the service provides carries the service's OWN
//! label and the service's OWN sentence for it — both fixed text of this catalog — so every
//! projection of one reports a `DisplayName` a person reads (not the definition's internal
//! `CalculatedAttributeName`) and a `Description` saying what it computes. The fallback that
//! labels a definition by its own name belongs to a CREATE that supplied no `DisplayName`
//! ([`super::StoredCalculatedAttribute::from_request`]); a provided definition never falls
//! back to it, because the service has a label of its own for each one.
//!
//! WHAT THIS CATALOG IS, AND WHAT IT IS NOT. The service's own set is neither in the
//! Smithy model nor derivable from it, so the only thing that establishes an entry is an
//! observation of the service: an entry is in the table below only where that observation
//! states its name AND its label, and it carries exactly that text. The sentence is carried
//! the same way — exactly as observed (including the one sentence the service writes
//! without a full stop) — and is left absent for an entry whose name and label are
//! established but whose sentence is not, because the service's own prose is text no rule
//! derives: an entry the service HAS is reported, discoverable and addressable, and its
//! own description is not invented for it.
//!
//! The observed listing is LONGER than this catalog, and the rest of it is deliberately
//! not here: the names of those further entries are not known in this checkout, and neither
//! are their labels, so seeding something plausible for them would report definitions the
//! service does not have, under labels it does not write — and would refuse a create of a
//! name the service accepts. A further observation of
//! `ListCalculatedAttributeDefinitions` for a fresh domain is what extends this table; the
//! shape of every entry here stays exactly as it is.
//!
//! Each entry aggregates one attribute of one object type the SERVICE itself names. The
//! asset entries aggregate the standard profile object type the service's own API names:
//! the predefined search key `_assetId` ([`super::PREDEFINED_SEARCH_KEYS`], as
//! `SearchProfiles$KeyName` lists them) identifies one asset, so the object type is
//! `_asset`. The entries whose label or sentence describes a VOICE CALL aggregate the
//! contact centre's contact records, the object this service publishes an object type
//! template for (`CTR`, whose `SourceObject` is Connect's `ContactTraceRecord`,
//! [`super::object_type_templates`]), so the object type is that template's own identifier.
//! The entries whose label describes an EMAIL or an SMS sent to a customer aggregate the
//! standard object type the service defines for a communication with a customer — the
//! object its own `StandardIdentifier` enum names `COMMUNICATION_RECORD`, published as the
//! standard template `_communicationRecord` ([`super::object_type_templates`]). The entries
//! whose label or sentence describes a CASE raised for a customer aggregate the standard
//! object type the service defines for one — the object its `StandardIdentifier` enum names
//! `CASE`, published as the standard template `_case`, whose identifier is the predefined
//! search key `_caseId`. The entries whose label counts a customer's DEVICES, or describes
//! the DEVICE one last used — its type, or the browser running on it — aggregate the
//! standard object type the service defines for one — the object its `StandardIdentifier`
//! enum names `DEVICE`, published as the standard template `_device`
//! ([`super::object_type_templates`]), whose own identifier field that template names is
//! `DeviceId`. The entries whose sentence describes the ITEM a customer interacted with
//! aggregate the standard object type the service defines for an order — the object its
//! `StandardIdentifier` enum names `ORDER`, published as the standard template `_order`,
//! whose identifier is the predefined search key `_orderId` — because an item a customer
//! interacted with is recorded on the order it belongs to, and so is the payment gateway
//! the customer paid through. The entries whose label or sentence describes a WEB PAGE the
//! customer visited or a SEARCH they ran aggregate the standard object type the service
//! defines for one browsing event — the object its `StandardIdentifier` enum names
//! `WEB_ANALYTICS`, published as the standard template `_webAnalytics`
//! ([`super::object_type_templates`], whose clickstream template reads an event's page out
//! of its own `Page` member). A
//! definition's `AttributeDetails` names its attribute in the
//! `{ObjectTypeName.AttributeName}` form
//! (`smithy_query(query="doc", shape="AttributeDetails", member="Expression")`).
//!
//! The attribute each entry reads and the `Statistic` it aggregates it with are what the
//! entry's NAME states — `_assets_name_first_occurrence` is the first occurrence of the
//! asset's name, `_assets_price_average` averages its price, `_average_hold_time` averages
//! the contact record's hold time, `_campaign_email_open_count` counts the customer's email
//! opens and `_campaign_email_last_open` dates the most recent of the same ones — and where
//! the name states no attribute, the asset's purchase date for the entries whose sentence
//! describes one that way, the case's created date for the entries whose sentence describes
//! that, and the object's own identifier for the ones that count the
//! objects themselves (one contact record per call, so counting them counts the calls, and
//! one object per device or per case for the ones that count those). An entry whose name
//! states it reports the FREQUENT value of something aggregates it as the modelled statistic
//! of that reading, `MAX_OCCURRENCE` — the value seen most often over the objects covered —
//! except where the entry's own sentence says the answer follows from HOW MANY objects there
//! are, which is a count of them. An entry whose name or sentence states the MAXIMUM reading
//! of something aggregates it as the modelled statistic of that reading, `MAXIMUM`, and one
//! whose sentence says the answer follows from the customer's TOTAL ORDER VALUE totals the
//! order's own value over the orders, which is a `SUM` of it.
//! Unlike the name, the label and the sentence, an entry's `AttributeDetails` is DERIVED
//! that way rather than observed: no observation of the service states the expression of any
//! entry here, so what the readers report for it is this emulator's reading of the entry's
//! own name, which is why it is written once, in one form, for every entry alike.
//!
//! A provided definition has no historical data to index, so it is `COMPLETED` from the
//! instant the domain exists ([`super::StoredCalculatedAttribute::status`]), and it
//! carries no tags of its own — the empty tag map every definition projection reports.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{AttributeDetails, AttributeItem};

use super::StoredCalculatedAttribute;

/// The standard profile object type holding a customer's assets, named by the predefined
/// search key `_assetId`.
const OBJECT_TYPE_ASSET: &str = "_asset";

/// The object type holding the contact centre's contact records, named by the identifier
/// this service publishes its template under (`CTR`, reading `ContactTraceRecord`).
const OBJECT_TYPE_CONTACT_RECORD: &str = "CTR";

/// The standard object type holding one communication with a customer — an email or an SMS
/// a campaign sent them — named as the service publishes that standard type
/// (`_communicationRecord`, the object its `StandardIdentifier` enum names
/// `COMMUNICATION_RECORD`).
const OBJECT_TYPE_COMMUNICATION_RECORD: &str = "_communicationRecord";

/// The standard object type holding one case raised for a customer, named as the service
/// publishes that standard type (`_case`, the object its `StandardIdentifier` enum names
/// `CASE`, whose identifier is the predefined search key `_caseId`).
const OBJECT_TYPE_CASE: &str = "_case";

/// The standard object type holding one device a customer uses, named as the service
/// publishes that standard type (`_device`, the object its `StandardIdentifier` enum names
/// `DEVICE`).
const OBJECT_TYPE_DEVICE: &str = "_device";

/// The standard object type holding one web browsing event a site reported for a customer,
/// named as the service publishes that standard type (`_webAnalytics`, the object its
/// `StandardIdentifier` enum names `WEB_ANALYTICS`).
const OBJECT_TYPE_WEB_ANALYTICS: &str = "_webAnalytics";

/// The standard object type holding one order a customer placed, named as the service
/// publishes that standard type (`_order`, the object its `StandardIdentifier` enum names
/// `ORDER`, whose identifier is the predefined search key `_orderId`) — the object the items
/// a customer interacted with are recorded on.
const OBJECT_TYPE_ORDER: &str = "_order";

/// The asset attribute the entries describing WHEN an asset was acquired read: the date the
/// asset was purchased, which is what the observed sentence of `_asset_first_occurrence`
/// states that definition returns.
const ATTRIBUTE_PURCHASE_DATE: &str = "PurchaseDate";

/// The asset's own identifier, read by the entry that COUNTS a customer's assets — one
/// object per asset, so counting the identifier counts the assets. The predefined search
/// key `_assetId` names the same identity.
const ATTRIBUTE_ASSET_ID: &str = "AssetId";

/// The contact record's own identifier, read by the entry that COUNTS a customer's calls —
/// one contact record per call, so counting distinct contacts counts distinct calls. It is
/// the field the published `CTR` template reads a contact by
/// ([`super::object_type_templates`], whose `_ctrContactId` key is this field).
const ATTRIBUTE_CONTACT_ID: &str = "ContactId";

/// The communication record's attribute recording that an email reached the customer, read
/// by the entry whose label counts email deliveries.
const ATTRIBUTE_EMAIL_DELIVERY: &str = "EmailDelivery";

/// The communication record's attribute recording that the customer opened an email, read
/// by the entries whose labels count those opens and date the most recent of them.
const ATTRIBUTE_EMAIL_OPEN: &str = "EmailOpen";

/// The communication record's attribute recording that an SMS reached the customer, read by
/// the entry whose label counts SMS deliveries.
const ATTRIBUTE_SMS_DELIVERY: &str = "SmsDelivery";

/// The communication record's attribute recording that the customer blocked further SMS,
/// read by the entry whose label dates the most recent of those.
const ATTRIBUTE_SMS_STOP: &str = "SmsStop";

/// The communication record's attribute recording that the CARRIER — rather than the
/// customer — blocked further SMS, read by the entry whose label dates the most recent of
/// those.
const ATTRIBUTE_SMS_STOP_CARRIER: &str = "SmsStopCarrier";

/// The case attribute the entries describing WHEN a case was raised read: the date the case
/// was created, which is what the observed sentence of `_case_first_occurrence` states that
/// definition returns.
const ATTRIBUTE_CREATED_DATE: &str = "CreatedDate";

/// The case attribute the entry counting the cases in one STATUS reads — the status its own
/// name states.
const ATTRIBUTE_STATUS: &str = "Status";

/// The case's own identifier, read by the entry that COUNTS a customer's cases — one object
/// per case, so counting the identifier counts the cases. The predefined search key
/// `_caseId` names the same identity.
const ATTRIBUTE_CASE_ID: &str = "CaseId";

/// The device's own identifier, read by the entry that COUNTS a customer's devices — one
/// object per device, so counting the identifier counts the devices. It is the field the
/// published `_device` template names the object by ([`super::object_type_templates`]).
const ATTRIBUTE_DEVICE_ID: &str = "DeviceId";

/// The contact record's attribute recording the error a customer faced on a call, read by
/// the entries whose names state the error faced most often and the error faced last.
const ATTRIBUTE_ERROR_FACED: &str = "ErrorFaced";

/// The device's attribute recording the kind of device it is, read by the entry whose name
/// states the device type last used.
const ATTRIBUTE_DEVICE_TYPE: &str = "DeviceType";

/// The device's attribute recording the browser running on it, read by the entry whose name
/// states the browser last used.
const ATTRIBUTE_BROWSER: &str = "Browser";

/// The order attribute naming the item a customer interacted with, read by the entries whose
/// names state the item interacted with most often and the one interacted with last.
const ATTRIBUTE_ITEM_ID: &str = "ItemId";

/// The order attribute titling the item a customer interacted with, read by the entries
/// whose names state the title interacted with most often and the one interacted with last.
const ATTRIBUTE_ITEM_TITLE: &str = "ItemTitle";

/// The browsing event's attribute naming the page the customer was on, read by the entries
/// whose names state the page visited most often and the one visited last.
const ATTRIBUTE_PAGE: &str = "Page";

/// The browsing event's attribute recording the query the customer searched for, read by the
/// entries whose names state the query run most often and the one run last.
const ATTRIBUTE_SEARCH_QUERY: &str = "SearchQuery";

/// The order attribute recording what the order came to — the value a customer's orders are
/// totalled over by the entries whose sentence states the customer's TOTAL ORDER VALUE.
const ATTRIBUTE_TOTAL_PRICE: &str = "TotalPrice";

/// The contact record's attribute recording how long a customer was held for on a call, read
/// by the entries whose names state the average hold time and the longest one.
const ATTRIBUTE_HOLD_TIME: &str = "HoldTime";

/// The contact record's attribute recording the channel a contact reached the customer over,
/// read by the entries whose names state the channel last used and the one used most often.
const ATTRIBUTE_CHANNEL: &str = "Channel";

/// The browsing event's attribute recording how far down a page the customer scrolled, read
/// by the entry whose name states the maximum scroll percentage.
const ATTRIBUTE_SCROLL_PERCENTAGE: &str = "ScrollPercentage";

/// The browsing event's attribute recording how long the session it belongs to lasted, read
/// by the entry whose name states the maximum session duration.
const ATTRIBUTE_SESSION_DURATION: &str = "SessionDuration";

/// `Statistic` reporting the first of the objects covered.
const FIRST_OCCURRENCE: &str = "FIRST_OCCURRENCE";
/// `Statistic` reporting the most recent of the objects covered.
const LAST_OCCURRENCE: &str = "LAST_OCCURRENCE";
/// `Statistic` counting the objects covered.
const COUNT: &str = "COUNT";
/// `Statistic` averaging the attribute over the objects covered.
const AVERAGE: &str = "AVERAGE";
/// `Statistic` totalling the attribute over the objects covered.
const SUM: &str = "SUM";
/// `Statistic` reporting the value occurring most often over the objects covered.
const MAX_OCCURRENCE: &str = "MAX_OCCURRENCE";
/// `Statistic` reporting the largest of the readings over the objects covered.
const MAXIMUM: &str = "MAXIMUM";

/// One catalog entry, as the table below states it.
struct StandardSpec {
    /// `CalculatedAttributeName`: the name every domain holds this definition under.
    name: &'static str,
    /// `DisplayName`: the service's own label for this definition, the text a listing or a
    /// read of it reports.
    display_name: &'static str,
    /// `Description`: the service's own sentence saying what this definition computes, or
    /// `None` for an entry whose sentence no observation of the service states — the
    /// member is then not reported, rather than reported with prose of this emulator's own.
    description: Option<&'static str>,
    /// `Statistic`: the aggregation performed, one of the modelled values.
    statistic: &'static str,
    /// The object type the service names for this definition, aggregated over.
    object_type: &'static str,
    /// The attribute of that object type the aggregation reads.
    attribute: &'static str,
}

/// Every standard definition a new domain holds, keyed by `CalculatedAttributeName` —
/// the map [`super::Domain::new`] starts a domain's definitions from.
///
/// `now` is the instant the domain was created: a definition the service provides exists
/// from then on, has nothing to index, and so is ready at once.
pub fn seeded_definitions(now: SystemTime) -> BTreeMap<String, StoredCalculatedAttribute> {
    STANDARD_CATALOG
        .iter()
        .map(|spec| (spec.name.to_string(), stored(spec, now)))
        .collect()
}

/// Whether `name` is one of the definitions the service provides itself, rather than one
/// a caller created.
pub fn is_standard_calculated_attribute(name: &str) -> bool {
    STANDARD_CATALOG.iter().any(|spec| spec.name == name)
}

/// Every standard definition's `CalculatedAttributeName`, in catalog order.
pub fn standard_calculated_attribute_names() -> Vec<&'static str> {
    STANDARD_CATALOG.iter().map(|spec| spec.name).collect()
}

/// The service's own label and sentence for the definition `name`, or `None` for a name
/// the service provides no definition under. The sentence is itself optional: an entry whose
/// label is established and whose sentence is not carries none.
#[allow(clippy::type_complexity)]
pub fn standard_calculated_attribute_metadata(
    name: &str,
) -> Option<(&'static str, Option<&'static str>)> {
    STANDARD_CATALOG
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| (spec.display_name, spec.description))
}

/// One catalog entry as a stored definition: the same record type a created definition is
/// held in, so every reader serves a standard definition through exactly the projection
/// it serves a created one through.
fn stored(spec: &StandardSpec, now: SystemTime) -> StoredCalculatedAttribute {
    let qualified = format!("{}.{}", spec.object_type, spec.attribute);
    StoredCalculatedAttribute {
        name: spec.name.to_string(),
        // The service's own label and sentence, which is what a provided definition is
        // labelled and described with.
        display_name: spec.display_name.to_string(),
        description: spec.description.map(str::to_string),
        attribute_details: AttributeDetails {
            attributes: vec![AttributeItem {
                name: qualified.clone(),
            }],
            expression: format!("{{{qualified}}}"),
        },
        // The service publishes no conditions or filter for a standard definition, so both
        // are reported present-but-unconfigured, exactly as they are for a created
        // definition that configured none.
        conditions: None,
        filter: None,
        statistic: spec.statistic.to_string(),
        // `UseHistoricalData` is the choice a CREATE makes; a standard definition carries
        // none, so it is not reported.
        use_historical_data: None,
        tags: None,
        created_at: now,
        last_updated_at: now,
        // Nothing to index, so the definition is ready the instant the domain exists.
        indexed_at: now,
    }
}

/// The standard definitions, in `CalculatedAttributeName` order — the order a listing
/// walks them in, so one page's cursor resumes the next.
///
/// Every entry here is one an observation of the service establishes, with the label — and,
/// where that observation states it, the sentence — it states for it, verbatim; see the
/// module docs for why the set is no longer than this, why an entry may carry no sentence,
/// and what would extend it.
const STANDARD_CATALOG: &[StandardSpec] = &[
    StandardSpec {
        name: "_asset_first_occurrence",
        display_name: "First asset purchased date",
        description: Some("Returns purchase date of the customer's first asset."),
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_asset_last_occurrence",
        display_name: "Last asset purchased date",
        description: Some("Returns purchase date of the customer's last asset."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_assets_count",
        display_name: "Count of assets",
        description: Some("Returns the count of assets for a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_ASSET_ID,
    },
    StandardSpec {
        name: "_assets_name_first_occurrence",
        display_name: "First asset name",
        // The one sentence of the catalog the service writes without a full stop; the text
        // is the service's, so it is carried as observed rather than tidied up.
        description: Some("Returns name of the customer's first asset"),
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_name_last_occurrence",
        display_name: "Last asset name",
        description: Some("Returns name of the customer's last asset."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_price_average",
        display_name: "Average asset price",
        description: Some("Returns customer's average asset price."),
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Price",
    },
    StandardSpec {
        name: "_assets_price_sum",
        display_name: "Total asset price",
        description: Some("Returns customer's total asset price."),
        statistic: SUM,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Price",
    },
    StandardSpec {
        name: "_average_call_duration",
        display_name: "Customer's average call duration",
        description: Some("Returns customer's average call duration for voice calls."),
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: "CallDuration",
    },
    StandardSpec {
        name: "_average_hold_time",
        display_name: "Customer's average hold time",
        description: Some("Returns customer's average hold time for voice calls."),
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_HOLD_TIME,
    },
    StandardSpec {
        name: "_call_count",
        display_name: "Call count",
        description: Some(
            "Returns the number of distinct calls a customer has made within the configured \
             time range.",
        ),
        statistic: COUNT,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_CONTACT_ID,
    },
    StandardSpec {
        name: "_campaign_email_delivery_count",
        display_name: "Email delivery count",
        description: Some("Returns the number of times emails were delivered to a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_EMAIL_DELIVERY,
    },
    StandardSpec {
        name: "_campaign_email_last_open",
        display_name: "Last email open date",
        description: Some("Returns the last email open date of the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_EMAIL_OPEN,
    },
    StandardSpec {
        name: "_campaign_email_open_count",
        display_name: "Email open count",
        description: Some("Returns the number of times emails were opened by a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_EMAIL_OPEN,
    },
    StandardSpec {
        name: "_campaign_sms_delivery_count",
        display_name: "SMS delivered count",
        description: Some("Returns the number of times SMS were delivered to a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_SMS_DELIVERY,
    },
    StandardSpec {
        name: "_campaign_sms_last_stop",
        display_name: "Last SMS blocked date",
        description: Some("Returns the last SMS blocked date of the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_SMS_STOP,
    },
    StandardSpec {
        name: "_campaign_sms_last_stop_carrier",
        display_name: "Last SMS carrier blocked date",
        description: Some("Returns the last SMS carrier blocked date of the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_COMMUNICATION_RECORD,
        attribute: ATTRIBUTE_SMS_STOP_CARRIER,
    },
    StandardSpec {
        name: "_case_first_occurrence",
        display_name: "First case created date",
        description: Some("Returns created date of the customer's first case."),
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_CASE,
        attribute: ATTRIBUTE_CREATED_DATE,
    },
    StandardSpec {
        name: "_case_last_occurrence",
        display_name: "Last case created date",
        description: Some("Returns created date of the customer's last case."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_CASE,
        attribute: ATTRIBUTE_CREATED_DATE,
    },
    StandardSpec {
        name: "_cases_closed_status_count",
        display_name: "Count of closed cases",
        description: Some("Returns the count of customer's closed cases."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_CASE,
        attribute: ATTRIBUTE_STATUS,
    },
    StandardSpec {
        name: "_cases_count",
        display_name: "Count of cases",
        description: Some("Returns the count of customer's cases for a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_CASE,
        attribute: ATTRIBUTE_CASE_ID,
    },
    StandardSpec {
        name: "_cases_open_status_count",
        display_name: "Count of open cases",
        description: Some("Returns the count of customer's open cases."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_CASE,
        attribute: ATTRIBUTE_STATUS,
    },
    StandardSpec {
        name: "_devices_count",
        display_name: "Count of devices",
        description: Some("Returns the count of devices for a customer."),
        statistic: COUNT,
        object_type: OBJECT_TYPE_DEVICE,
        attribute: ATTRIBUTE_DEVICE_ID,
    },
    StandardSpec {
        name: "_frequent_caller",
        display_name: "Frequent caller",
        description: Some(
            "Returns true or false based on the number of times a customer has called.",
        ),
        // The sentence says the answer follows from HOW MANY calls the customer made, so
        // the entry counts the calls the way `_call_count` does: one contact record per
        // call, counted by the contact the record is keyed by.
        statistic: COUNT,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_CONTACT_ID,
    },
    StandardSpec {
        name: "_frequent_error_faced",
        // The one label of the catalog the service writes as a sentence, full stop and all;
        // the text is the service's, so it is carried as observed.
        display_name: "Most frequently faced error.",
        description: Some("Returns the most frequently faced error by the customer."),
        // "Most frequently" is the value occurring most often over the objects covered,
        // which is the modelled statistic of that name.
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_ERROR_FACED,
    },
    StandardSpec {
        name: "_frequent_item_id",
        display_name: "Most frequently interacted item id.",
        description: Some("Returns the customer's most frequently interacted item id."),
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_ITEM_ID,
    },
    StandardSpec {
        name: "_frequent_item_title",
        display_name: "Most frequently interacted item title.",
        description: Some("Returns the customer's most frequently interacted item title."),
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_ITEM_TITLE,
    },
    StandardSpec {
        name: "_frequent_page",
        display_name: "Most frequently visited web page",
        description: Some("Returns the most frequently visited web page by the customer."),
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_PAGE,
    },
    StandardSpec {
        name: "_frequent_payment_gateway",
        display_name: "Most used payment gateway",
        description: Some("Returns the most used payment gateway by the customer."),
        // "Most used" is the value occurring most often over the objects covered, and the
        // gateway a customer paid through is recorded on the order it paid for.
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_ORDER,
        attribute: "PaymentGateway",
    },
    StandardSpec {
        name: "_frequent_search_query",
        display_name: "Most frequent search query",
        description: Some("Returns the most frequent search query of the customer."),
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_SEARCH_QUERY,
    },
    StandardSpec {
        name: "_last_agent_id",
        display_name: "Last agent identifier",
        description: Some("Returns identifier of the last agent customer connected with."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: "AgentId",
    },
    StandardSpec {
        name: "_last_channel",
        display_name: "Last channel",
        description: Some(
            "Returns customer's last communication channel. Channels include voice, chat, \
             task.",
        ),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_CHANNEL,
    },
    StandardSpec {
        name: "_last_error_faced",
        display_name: "Last error faced",
        description: Some("Returns the last error faced by the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_ERROR_FACED,
    },
    StandardSpec {
        name: "_last_interacted_item_id",
        display_name: "Last interacted item id",
        description: Some("Returns the customer's last interacted item id."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_ITEM_ID,
    },
    StandardSpec {
        name: "_last_interacted_item_title",
        display_name: "Last interacted item title",
        description: Some("Returns the customer's last interacted item title."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_ITEM_TITLE,
    },
    StandardSpec {
        name: "_last_search_query",
        display_name: "Last search query",
        description: Some("Returns the last search query of the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_SEARCH_QUERY,
    },
    StandardSpec {
        name: "_last_used_browser",
        display_name: "Last used device browser",
        description: Some("Returns the last used browser by the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_DEVICE,
        attribute: ATTRIBUTE_BROWSER,
    },
    StandardSpec {
        name: "_last_used_device_type",
        display_name: "Last used device type",
        description: Some("Returns the last used device type by the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_DEVICE,
        attribute: ATTRIBUTE_DEVICE_TYPE,
    },
    StandardSpec {
        name: "_last_visited_page",
        display_name: "Last visited web page",
        description: Some("Returns the last visited web page by the customer."),
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_PAGE,
    },
    StandardSpec {
        name: "_lifetime_value_high",
        display_name: "High lifetime value",
        description: Some(
            "Returns true if a customer's total order value exceeds the high lifetime value \
             threshold.",
        ),
        // The sentence says the answer follows from the customer's TOTAL ORDER VALUE, so the
        // entry totals the value of the orders themselves.
        statistic: SUM,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_TOTAL_PRICE,
    },
    StandardSpec {
        name: "_lifetime_value_low",
        display_name: "Low lifetime value",
        description: Some(
            "Returns true if a customer's total order value is below the low lifetime value \
             threshold.",
        ),
        statistic: SUM,
        object_type: OBJECT_TYPE_ORDER,
        attribute: ATTRIBUTE_TOTAL_PRICE,
    },
    StandardSpec {
        name: "_max_scroll_percentage",
        display_name: "Maximum scroll depth percentage",
        description: Some("Returns the maximum scroll depth percentage for the customer."),
        statistic: MAXIMUM,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_SCROLL_PERCENTAGE,
    },
    StandardSpec {
        name: "_max_session_duration",
        display_name: "Maximum session duration",
        description: Some("Returns the maximum session duration of the customer."),
        statistic: MAXIMUM,
        object_type: OBJECT_TYPE_WEB_ANALYTICS,
        attribute: ATTRIBUTE_SESSION_DURATION,
    },
    StandardSpec {
        name: "_maximum_hold_time",
        display_name: "Customer's maximum hold time",
        description: Some(
            "Returns customer's maximum hold time for voice calls in the past month.",
        ),
        statistic: MAXIMUM,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_HOLD_TIME,
    },
    StandardSpec {
        name: "_most_frequent_channel",
        display_name: "Most frequent channel",
        description: Some(
            "Returns customer's frequently used communication channel. Channels include \
             voice, chat, task.",
        ),
        statistic: MAX_OCCURRENCE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: ATTRIBUTE_CHANNEL,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is named once, in name order — the order a listing walks the
    /// definitions in — and each names an object type the service names and a modelled
    /// statistic.
    #[test]
    fn the_catalog_is_ordered_and_names_each_definition_once() {
        let names = standard_calculated_attribute_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            names, sorted,
            "case \"catalog order\": expected each standard definition once, in name order, \
             got {names:?}"
        );

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            assert!(
                crate::ops::types::STATISTIC_VALUES.contains(&spec.statistic),
                "case {case:?}: expected a modelled Statistic, got {:?}",
                spec.statistic
            );
            assert!(
                [
                    OBJECT_TYPE_ASSET,
                    OBJECT_TYPE_CONTACT_RECORD,
                    OBJECT_TYPE_COMMUNICATION_RECORD,
                    OBJECT_TYPE_CASE,
                    OBJECT_TYPE_DEVICE,
                    OBJECT_TYPE_ORDER,
                    OBJECT_TYPE_WEB_ANALYTICS
                ]
                .contains(&spec.object_type),
                "case {case:?}: expected an object type the service names, got {:?}",
                spec.object_type
            );
            assert!(
                is_standard_calculated_attribute(spec.name),
                "case {case:?}: expected the catalog to resolve its own name"
            );
        }
        assert!(
            !is_standard_calculated_attribute("_leading_underscore"),
            "case \"a name the catalog does not hold\": a leading underscore is not the test"
        );
        assert_eq!(
            standard_calculated_attribute_metadata("_leading_underscore"),
            None,
            "case \"a name the catalog does not hold\": the service has no label for it"
        );
    }

    /// RULE: every provided definition carries the service's own label, and the service's
    /// own sentence wherever one is established for it, both within the bounds the listing
    /// item models for them, and the label is never the definition's internal name or
    /// nothing. Asserted over the whole catalog, and on the text of each entry for the rows
    /// spelled out.
    #[test]
    fn a_seeded_definition_carries_the_label_and_sentence_the_service_states() {
        let now = SystemTime::now();
        let seeded = seeded_definitions(now);
        assert_eq!(
            seeded.len(),
            STANDARD_CATALOG.len(),
            "case \"seeded count\": expected one definition per catalog entry, got {}",
            seeded.len()
        );

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.display_name, spec.display_name,
                "case {case:?}: expected the service's own label, got {:?}",
                definition.display_name
            );
            assert_eq!(
                definition.description.as_deref(),
                spec.description,
                "case {case:?}: expected the service's own sentence, got {:?}",
                definition.description
            );
            assert_ne!(
                definition.display_name, spec.name,
                "case {case:?}: a provided definition is never labelled by its own name"
            );
            // `ListCalculatedAttributeDefinitionItem$DisplayName` is @length 1-255 and
            // `$Description` is @length 1-1000, so the catalog's text stays inside both.
            assert!(
                (1..=255).contains(&definition.display_name.chars().count()),
                "case {case:?}: expected a label of the modelled length, got {:?}",
                definition.display_name
            );
            assert!(
                spec.description
                    .is_none_or(|sentence| (1..=1000).contains(&sentence.chars().count())),
                "case {case:?}: expected a sentence of the modelled length, got {:?}",
                spec.description
            );
        }

        // The label and the sentence of each entry, spelled out: this is the service's own
        // fixed text, so a row here is the text itself, not a shape. An entry whose label is
        // established and whose sentence is not carries `None` for the sentence.
        for (name, label, sentence) in [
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
                "_assets_price_sum",
                "Total asset price",
                Some("Returns customer's total asset price."),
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
                    "Returns customer's last communication channel. Channels include voice, \
                     chat, task.",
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
                    "Returns customer's frequently used communication channel. Channels \
                     include voice, chat, task.",
                ),
            ),
        ] {
            assert_eq!(
                standard_calculated_attribute_metadata(name),
                Some((label, sentence)),
                "case {name:?}: expected the service's own label and sentence, got {:?}",
                standard_calculated_attribute_metadata(name)
            );
        }
    }

    /// A seeded definition is ready the instant the domain exists, reports the empty tag
    /// map, and names its attribute the way `AttributeDetails$Expression` states one — the
    /// attribute and the statistic its own name states.
    #[test]
    fn a_seeded_definition_is_ready_and_names_the_attribute_it_aggregates() {
        let now = SystemTime::now();
        let seeded = seeded_definitions(now);

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.status(now),
                super::super::READINESS_COMPLETED,
                "case {case:?}: expected a standard definition ready at once, got {:?}",
                definition.status(now)
            );
            assert_eq!(
                definition.readiness(now).progress_percentage,
                Some(100),
                "case {case:?}: expected full readiness, got {:?}",
                definition.readiness(now)
            );
            assert_eq!(
                definition.reported_tags(),
                Some(std::collections::HashMap::new()),
                "case {case:?}: expected the empty tag map, got {:?}",
                definition.reported_tags()
            );
            let qualified = format!("{}.{}", spec.object_type, spec.attribute);
            assert_eq!(
                (
                    definition.attribute_details.expression.as_str(),
                    definition.attribute_details.attributes.len()
                ),
                (format!("{{{qualified}}}").as_str(), 1),
                "case {case:?}: expected the attribute named as the model states one, got {:?}",
                definition.attribute_details
            );
            assert_eq!(
                definition.statistic, spec.statistic,
                "case {case:?}: expected the statistic its name states, got {:?}",
                definition.statistic
            );
        }

        // The attribute each name states, spelled out: the name's own middle part is the
        // attribute the definition reads, and the aggregation is the one it ends with.
        for (name, expression, statistic) in [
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
            ("_assets_count", "{_asset.AssetId}", "COUNT"),
            (
                "_asset_first_occurrence",
                "{_asset.PurchaseDate}",
                "FIRST_OCCURRENCE",
            ),
            ("_average_call_duration", "{CTR.CallDuration}", "AVERAGE"),
            ("_average_hold_time", "{CTR.HoldTime}", "AVERAGE"),
            ("_call_count", "{CTR.ContactId}", "COUNT"),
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
            ("_case_first_occurrence", "{_case.CreatedDate}", "FIRST_OCCURRENCE"),
            ("_case_last_occurrence", "{_case.CreatedDate}", "LAST_OCCURRENCE"),
            ("_cases_closed_status_count", "{_case.Status}", "COUNT"),
            ("_cases_count", "{_case.CaseId}", "COUNT"),
            ("_cases_open_status_count", "{_case.Status}", "COUNT"),
            ("_devices_count", "{_device.DeviceId}", "COUNT"),
            ("_frequent_caller", "{CTR.ContactId}", "COUNT"),
            ("_frequent_error_faced", "{CTR.ErrorFaced}", "MAX_OCCURRENCE"),
            ("_frequent_item_id", "{_order.ItemId}", "MAX_OCCURRENCE"),
            ("_frequent_item_title", "{_order.ItemTitle}", "MAX_OCCURRENCE"),
            ("_frequent_page", "{_webAnalytics.Page}", "MAX_OCCURRENCE"),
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
            ("_last_agent_id", "{CTR.AgentId}", "LAST_OCCURRENCE"),
            ("_last_channel", "{CTR.Channel}", "LAST_OCCURRENCE"),
            ("_last_error_faced", "{CTR.ErrorFaced}", "LAST_OCCURRENCE"),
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
            ("_lifetime_value_high", "{_order.TotalPrice}", "SUM"),
            ("_lifetime_value_low", "{_order.TotalPrice}", "SUM"),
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
        ] {
            let definition = seeded
                .get(name)
                .unwrap_or_else(|| panic!("case {name:?}: expected the definition seeded"));
            assert_eq!(
                (
                    definition.attribute_details.expression.as_str(),
                    definition.statistic.as_str()
                ),
                (expression, statistic),
                "case {name:?}: expected the attribute and aggregation its name states, got \
                 {:?} {:?}",
                definition.attribute_details.expression,
                definition.statistic
            );
        }
    }
}
