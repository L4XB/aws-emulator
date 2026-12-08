// SPDX-License-Identifier: CC0-1.0

//! An Amazon SNS topic discovered through this API by the tag its own create wrote, in
//! EVERY Region a client can address — and the two answers that select nothing.
//!
//! THE RULE: a topic holds its own tag set, and that set is a row of the tagging index of
//! the Region the topic lives in, keyed by the ARN Amazon SNS minted — so `GetResources`
//! answered for that Region selects the topic when a `TagFilters` entry names the key and
//! one of the filter's `Values` is the value the topic carries ("restrict the output to
//! only those resources that have tags with the specified keys and, if included, the
//! specified values", `GetResourcesInput$TagFilters`), and selects NOTHING of it when the
//! filter names a value the topic does not carry or once Amazon SNS's `UntagResource` has
//! taken the key off. The two selections that match nothing are the MODELLED SUCCESS with
//! an empty `ResourceTagMappingList` and a walk that ends — not a refusal, and not a row
//! invented to make the answer non-empty ("GetResources does not return untagged
//! resources", that operation's own documentation).
//!
//! What this suite adds over its siblings ([`crate::sns_tagged_resource_index`] and
//! [`crate::sns_sdk_written_tags_reach_the_index`], which both read the index of ONE
//! Region) is the REGION the rule is applied in: the Region travels in the request's
//! credential scope, and both halves — the Region Amazon SNS mints the topic's ARN for and
//! the Region this API reports — have to read the same one, or a client configured for any
//! Region but the one this emulator falls back to discovers nothing however its topics are
//! tagged. The rows therefore span that fallback Region and three Regions that are not it,
//! and, along the other axis the rule generalises over, the spellings a tag key and value
//! admit: a plain one, a long hyphenated one, the punctuation an AWS tag admits beside
//! letters and digits (`+ - = . _ : / @` and the space, per the tag-restrictions
//! reference), and an empty value (`Tag$Value` is "[t]he optional value portion of the
//! tag").
//!
//! Every read is PAGINATED the way a client's paginator reads it: the `PaginationToken` of
//! one answer is the next request's until it comes back empty.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML reader this crate's suites share, so an owning
// service's request and answer are built and scraped one way for every suite.
use crate::elb_tagged_resource_index::{encode, require};
// The router carrying this API beside Amazon SNS over ONE engine, which is this crate's one
// copy of that arrangement.
use crate::sns_tagged_resource_index::emulator;

/// The SigV4 signing names the router routes a request to a service by.
const TAGGING: &str = "tagging";
const SNS: &str = "sns";

/// The API version every awsQuery envelope below names: the version the SNS model declares.
const SNS_VERSION: &str = "2010-03-31";

/// A Region no row below creates anything in, so a read taken there reports a topic of
/// another Region nowhere.
const ELSEWHERE: &str = "us-east-2";

/// How many pages one paginated read may take before the walk is called broken, so a token
/// that never empties fails the case instead of hanging the suite.
const MAX_PAGES: usize = 50;

/// The `Authorization` header that routes a request to `signing_name` and names `region` as
/// the Region the call is for.
fn authorization(region: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// One tagging-API operation in `region`, over the awsJson wire this API publishes.
async fn tagging(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let target = format!("ResourceGroupsTaggingAPI_20170126.{operation}");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", &target)
        .header("authorization", authorization(region, TAGGING))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "{target} answered a body that is not JSON ({error}): {}",
            String::from_utf8_lossy(response.body())
        )
    });
    (status, parsed)
}

/// One Amazon SNS operation in `region`, over the awsQuery wire that model publishes.
async fn sns(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={SNS_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&encode(name));
        body.push('=');
        body.push_str(&encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(region, SNS))
        .body(bytes::Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One Amazon SNS operation in `region` that must succeed.
async fn sns_ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = sns(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from Amazon SNS {action} in {region}, got {status} with \
         body {body}"
    );
    body
}

/// A topic created in `region` through Amazon SNS's own `CreateTopic`, carrying one tag,
/// with the ARN that service minted for it.
async fn tagged_topic(router: &MultiServiceRouter, row: &Row) -> String {
    let body = sns_ok(
        router,
        row.case,
        row.region,
        "CreateTopic",
        &[
            ("Name", row.name),
            ("Tags.member.1.Key", row.key),
            ("Tags.member.1.Value", row.value),
        ],
    )
    .await;
    require(&body, "TopicArn")
}

/// The `(ARN -> tags)` index one PAGINATED `GetResources` read reports in `region`: the
/// `PaginationToken` of one answer is carried into the next request until it comes back
/// empty, which is how a client's paginator walks this operation. Every page is asserted to
/// be the modelled success, so a filter that selects nothing is read as the empty list it is
/// and not as a refusal.
async fn index(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    request: &Value,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut found: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut token = String::new();
    for page in 0..MAX_PAGES {
        let mut sent = request.clone();
        if !token.is_empty() {
            sent["PaginationToken"] = json!(token);
        }
        let (status, body) = tagging(router, region, "GetResources", &sent).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetResources {sent} in {region} must answer 200, got {status} with \
             {body}"
        );
        for mapping in body["ResourceTagMappingList"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a GetResources answer with no ResourceTagMappingList: {body}")
            })
            .clone()
        {
            let arn = mapping["ResourceARN"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a mapping with no ResourceARN: {mapping}"))
                .to_string();
            let tags = mapping["Tags"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a mapping with no Tags: {mapping}"))
                .iter()
                .map(|held| {
                    (
                        held["Key"].as_str().unwrap_or_default().to_string(),
                        held["Value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            found.insert(arn, tags);
        }
        token = body["PaginationToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if token.is_empty() {
            return found;
        }
        assert!(
            page + 1 < MAX_PAGES,
            "case {case:?}: GetResources {request} in {region} never stopped paginating; it \
             answered a token on all {MAX_PAGES} pages"
        );
    }
    found
}

/// One row: the case, the Region the topic is created and read in, the topic's name, the one
/// tag its create carries, and a value of that key the topic is never tagged with.
struct Row {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    key: &'static str,
    value: &'static str,
    never_applied: &'static str,
}

/// The rows span the Region the rule is applied in — the one this emulator falls back to for
/// a request that names none, and three that are not it — and the spellings a tag key and
/// value admit.
const ROWS: &[Row] = &[
    Row {
        case: "the Region this emulator falls back to",
        region: "us-east-1",
        name: "tag-discovery-fallback-region",
        key: "owner",
        value: "payments",
        never_applied: "billing",
    },
    Row {
        case: "a Region that is not the fallback, with a long hyphenated key and value",
        region: "us-west-2",
        name: "tag-discovery-other-region",
        key: "suite-key-9f2c41ab7d05",
        value: "suite-value-7a0b13cd4e62",
        never_applied: "suite-value-7a0b13cd4e63",
    },
    Row {
        case: "another Region, with the punctuation a tag admits",
        region: "eu-central-1",
        name: "tag-discovery-third-region",
        key: "cost:centre/sub_unit.name",
        value: "a b+c=d.e_f:g/h@i-j",
        never_applied: "a b+c=d.e_f:g/h@i-k",
    },
    Row {
        case: "a fourth Region, with an empty tag value",
        region: "ap-southeast-2",
        name: "tag-discovery-fourth-region",
        key: "unset",
        value: "",
        never_applied: "set",
    },
];

/// THE RULE's positive half: each row's topic is selected, in the Region it lives in, by a
/// filter naming its key with the value it carries and by the same key with no value at all,
/// and carries exactly the tag set its create wrote — while a read taken in another Region
/// selects it nowhere.
#[tokio::test]
async fn a_topic_is_discovered_by_its_own_tag_in_the_region_it_lives_in() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let arn = tagged_topic(&router, row).await;
        let expected: BTreeMap<String, String> =
            [(row.key.to_string(), row.value.to_string())].into();

        // The key with the value the topic carries, and the key with no value at all ("if
        // you don't specify a value for a key, the response returns all resources that are
        // tagged with that key, with any or no value").
        for (form, filter) in [
            (
                "the key and its value",
                json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] }),
            ),
            (
                "the key with no value",
                json!({ "TagFilters": [{ "Key": row.key }] }),
            ),
        ] {
            let selected = index(&router, case, row.region, &filter).await;
            let reported = selected.get(&arn).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {form} to select {arn} in {}, got {selected:?}",
                    row.region
                )
            });
            assert_eq!(
                reported, &expected,
                "case {case:?}: expected {arn} to carry {expected:?} under {form}, got \
                 {reported:?}"
            );
        }

        // "Returns all the tagged or previously tagged resources that are located in the
        // specified Amazon Web Services Region for the account": the topic belongs to the
        // Region its ARN carries and to no other.
        let elsewhere = index(
            &router,
            case,
            ELSEWHERE,
            &json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] }),
        )
        .await;
        assert!(
            !elsewhere.contains_key(&arn),
            "case {case:?}: {ELSEWHERE} must select nothing of {arn}, got {elsewhere:?}"
        );
    }
}

/// THE RULE's negative half: a value of the same key the topic was never tagged with selects
/// nothing of it, and the answer is the modelled success with an EMPTY
/// `ResourceTagMappingList` and a walk that ends — not a refusal, and nothing invented to
/// make the answer non-empty.
#[tokio::test]
async fn a_value_the_topic_never_carried_selects_an_empty_list() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let arn = tagged_topic(&router, row).await;

        let request = json!({ "TagFilters": [{ "Key": row.key, "Values": [row.never_applied] }] });
        let (status, body) = tagging(&router, row.region, "GetResources", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetResources {request} must answer 200, got {status} with {body}"
        );
        let mappings = body["ResourceTagMappingList"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a GetResources answer with no ResourceTagMappingList: {body}")
            });
        assert!(
            mappings.is_empty(),
            "case {case:?}: expected the value {:?} to select nothing at all, got {mappings:?}",
            row.never_applied
        );
        assert_eq!(
            body["PaginationToken"],
            json!(""),
            "case {case:?}: an answer with nothing more to serve must end the walk, got {body}"
        );

        // And the value the topic DOES carry still selects it, so the empty answer above is
        // the filter's work and not an index that reports nothing at all.
        let held = index(
            &router,
            case,
            row.region,
            &json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] }),
        )
        .await;
        assert!(
            held.contains_key(&arn),
            "case {case:?}: the value the topic carries must still select {arn}, got {held:?}"
        );
    }
}

/// THE RULE's withdrawal: Amazon SNS's own `UntagResource` takes the key off the topic, so
/// the filter that selected it answers the modelled success with an empty list — and the
/// owning service's own reader reports the topic holding no tag either.
#[tokio::test]
async fn an_untag_through_amazon_sns_withdraws_the_topic_from_each_region() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let arn = tagged_topic(&router, row).await;
        let matching = json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] });
        let selected = index(&router, case, row.region, &matching).await;
        assert!(
            selected.contains_key(&arn),
            "case {case:?}: expected {arn} to be selected before the untag, got {selected:?}"
        );

        let _ = sns_ok(
            &router,
            case,
            row.region,
            "UntagResource",
            &[("ResourceArn", &arn), ("TagKeys.member.1", row.key)],
        )
        .await;

        for (form, filter) in [
            ("the key and its value", matching.clone()),
            (
                "the key with no value",
                json!({ "TagFilters": [{ "Key": row.key }] }),
            ),
        ] {
            let withdrawn = index(&router, case, row.region, &filter).await;
            assert!(
                !withdrawn.contains_key(&arn),
                "case {case:?}: expected {arn} to leave the selection of {form} once the key \
                 was removed, got {withdrawn:?}"
            );
        }

        // The tag is gone where it is HELD, not only where it is reported: the owning
        // service's own reader is the round trip on the write.
        let held = sns_ok(
            &router,
            case,
            row.region,
            "ListTagsForResource",
            &[("ResourceArn", &arn)],
        )
        .await;
        assert!(
            !held.contains(row.key),
            "case {case:?}: expected Amazon SNS to hold no {:?} tag for {arn}, got {held}",
            row.key
        );
    }
}
