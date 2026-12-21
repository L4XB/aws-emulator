// SPDX-License-Identifier: CC0-1.0

//! The tag inventory of the ASSEMBLED emulator over an Amazon SNS topic: tagged, discovered by
//! that tag, not discovered by a value it does not carry, and withdrawn once the key comes off.
//!
//! THE RULE: `GetResources` "[r]eturns all the tagged or previously tagged resources that are
//! located in the specified Amazon Web Services Region for the account", and a `TagFilters`
//! entry "restrict[s] the output to only those resources that have tags with the specified keys
//! and, if included, the specified values" — several values for one key matching "any of the
//! specified values for that key", a key with no value matching "all resources that are tagged
//! with that key, with any or no value" and several filters selecting "only those resources that
//! satisfy all filters" (`GetResourcesInput$TagFilters`). An Amazon SNS topic holds ONE tag set,
//! whichever of that service's calls wrote it, so the Region's inventory answers every query off
//! that set as it stands at the moment of the read: the topic is selected while the set carries
//! the pair, is selected by no filter naming a value it does not carry, and leaves every
//! selection once `UntagResource` takes the key off. A selection that matches nothing is the
//! modelled success with an EMPTY `ResourceTagMappingList` and a walk that ENDS — never a
//! refusal, and never a row invented to make the answer non-empty.
//!
//! What this suite adds over the owning crate's own suites — which mount that API beside Amazon
//! SNS on an engine of their own — is the EMULATOR a client actually dials: `build_router`, with
//! every service registered on one engine, so the projection this API answers from walks every
//! owning service's store rather than the two a suite stands up. A tag-driven inventory that
//! answers in a two-service router but not in the assembled one is invisible to every suite of
//! the owning crate, and it is the assembled emulator that a cost-allocation client, a
//! tag-compliance sweep or `aws resourcegroupstaggingapi get-resources` talks to.
//!
//! The rows span what the rule generalises over: how the pair reached the topic (the create's
//! `Tags` and that service's own tag plane), the Region the sequence runs in (the Region this
//! emulator falls back to and three that are not it), the spellings a tag key and value admit
//! (plain, long and hyphenated, the punctuation an AWS tag admits beside letters and digits —
//! `+ - = . _ : / @` and the space, per the tag-restrictions reference — and an empty value), and
//! how many values a filter lists beside the held one. Every read is PAGINATED the way a client's
//! paginator reads it: the `PaginationToken` of one answer is the next request's until it comes
//! back empty.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use aws_emulator_router::{build_router, InMemoryEngine};

// The awsQuery caller, its credential scope and the XML element reader this crate shares, so the
// owning service is called and read here exactly as every other suite calls and reads a
// form-wire service.
use crate::query_wire::{authorization, element, query};

/// Assembling the production router costs stack, so it runs on an explicitly sized thread for
/// the same reason `boot_serve.rs` does. Keep this at or above the size that suite uses.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The API version every awsQuery envelope below names: the version the Amazon SNS model
/// declares.
const SNS_VERSION: &str = "2010-03-31";

/// The SigV4 signing name this API is routed on.
const TAGGING: &str = "tagging";

/// How many pages one paginated read may take before the walk is called broken, so a token that
/// never empties fails the case instead of hanging the suite.
const MAX_PAGES: usize = 20;

/// A key no topic of this suite carries, for the filter that AND-s a held pair with one nothing
/// satisfies.
const ABSENT_KEY: &str = "assembled-index-key-no-topic-carries";

/// The value a create writes for the key of the row whose pair the tag plane OVERWRITES, so the
/// pair the sequence queries by is the one the later write left.
const SUPERSEDED_VALUE: &str = "superseded-by-the-tag-plane";

/// How the tag pair a row queries by reached its topic.
#[derive(Debug, Clone, Copy)]
enum Written {
    /// `CreateTopic$Tags` wrote it with the topic.
    AtCreate,
    /// The create wrote [`SUPERSEDED_VALUE`] for the key and `TagResource` replaced it.
    Overwritten,
}

/// One row: the case, the Region it runs in, the topic's name, the pair the sequence queries by,
/// a value of that key the topic is never tagged with, further values a filter lists BESIDE the
/// held one, and how the pair reached the topic.
struct Row {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    key: &'static str,
    value: &'static str,
    never_applied: &'static str,
    beside: &'static [&'static str],
    written: Written,
}

/// The rows of the table, one whole sequence each.
const ROWS: &[Row] = &[
    Row {
        case: "a pair the create wrote, in the Region this emulator falls back to",
        region: "us-east-1",
        name: "assembled-index-created",
        key: "owner",
        value: "payments",
        never_applied: "billing",
        beside: &["billing", "platform"],
        written: Written::AtCreate,
    },
    Row {
        case: "a long hyphenated pair in a Region that is not the fallback",
        region: "us-west-2",
        name: "assembled-index-other-region",
        key: "assembled-key-5b83c0f2a147",
        value: "assembled-value-91de37c4a0b6",
        never_applied: "assembled-value-91de37c4a0b7",
        beside: &["assembled-value-91de37c4a0b8"],
        written: Written::AtCreate,
    },
    Row {
        case: "a value the tag plane overwrote, with the punctuation a tag admits",
        region: "eu-central-1",
        name: "assembled-index-overwritten",
        key: "cost:centre/sub_unit.name",
        value: "a b+c=d.e_f:g/h@i-j",
        never_applied: "a b+c=d.e_f:g/h@i-k",
        beside: &["a b+c=d.e_f:g/h@i-l", "a b+c=d.e_f:g/h@i-m"],
        written: Written::Overwritten,
    },
    Row {
        case: "a pair the create wrote with an empty value",
        region: "ap-southeast-2",
        name: "assembled-index-empty-value",
        key: "unset",
        value: "",
        never_applied: "set",
        beside: &["set"],
        written: Written::AtCreate,
    },
];

/// One Amazon SNS call in `region` that must answer 200, with the body it answered.
async fn sns(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "sns", region, SNS_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from Amazon SNS {action} in {region}, got {status} with \
         {body}"
    );
    body
}

/// One `GetResources` request in `region`, over the awsJson wire this API publishes, answered
/// with its status and parsed body.
async fn get_resources(router: &MultiServiceRouter, region: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "ResourceGroupsTaggingAPI_20170126.GetResources",
        )
        .header("authorization", authorization(TAGGING, region))
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "GetResources answered a body that is not JSON ({error}): {}",
            String::from_utf8_lossy(response.body())
        )
    });
    (status, body)
}

/// The `(ARN -> tags)` index one PAGINATED read reports in `region`: the `PaginationToken` of
/// one answer is carried into the next request until it comes back empty, which is how a
/// client's paginator walks this operation.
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
        let (status, body) = get_resources(router, region, &sent).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetResources {sent} in {region} must answer 200, got {status} with \
             {body}"
        );
        let mappings = body["ResourceTagMappingList"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a GetResources answer with no ResourceTagMappingList: {body}"
                )
            })
            .clone();
        for mapping in mappings {
            let arn = mapping["ResourceARN"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a mapping with no ResourceARN: {mapping}")
                })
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

/// The filter forms that MUST select a topic carrying `row`'s pair: the key with that value, the
/// key with several values one of which is that value, and the key with no value at all.
fn selecting_filters(row: &Row) -> Vec<(String, Value)> {
    let mut several: Vec<&str> = row.beside.to_vec();
    several.push(row.value);
    vec![
        (
            "the key and the value it carries".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] }),
        ),
        (
            format!(
                "the key and {} values, the held one among them",
                several.len()
            ),
            json!({ "TagFilters": [{ "Key": row.key, "Values": several }] }),
        ),
        (
            "the key with no value at all".to_string(),
            json!({ "TagFilters": [{ "Key": row.key }] }),
        ),
    ]
}

/// The filter forms that must select NOTHING of it: a value of the key it never carried, several
/// values none of which it carries, and the held pair AND-ed with a key nothing carries.
fn excluding_filters(row: &Row) -> Vec<(String, Value)> {
    vec![
        (
            "a value the topic never carried".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": [row.never_applied] }] }),
        ),
        (
            "several values, none of them the held one".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": row.beside }] }),
        ),
        (
            "the held pair AND-ed with a key nothing carries".to_string(),
            json!({ "TagFilters": [
                { "Key": row.key, "Values": [row.value] },
                { "Key": ABSENT_KEY }
            ] }),
        ),
    ]
}

/// One read asserted to be the modelled success with an EMPTY `ResourceTagMappingList` and a
/// walk that ends: a filter nothing satisfies answers 200 with nothing in it, rather than a
/// refusal or a token that keeps a client reading.
async fn selects_nothing(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    form: &str,
    filter: &Value,
) {
    let (status, body) = get_resources(router, region, filter).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetResources {filter} ({form}) must answer 200, got {status} with {body}"
    );
    let mappings = body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a GetResources answer with no ResourceTagMappingList: {body}")
        });
    assert!(
        mappings.is_empty(),
        "case {case:?}: expected {form} to select nothing at all, got {mappings:?}"
    );
    assert_eq!(
        body["PaginationToken"],
        json!(""),
        "case {case:?}: an answer with nothing more to serve must end the walk under {form}, got \
         {body}"
    );
}

/// The topic of `row`, carrying exactly the pair that row queries by, with the ARN Amazon SNS
/// minted for it.
///
/// The awsQuery form carries a tag list as `Tags.member.<n>.Key`/`.Value`, which is the spelling
/// that model's `TagList` is serialized under.
async fn topic_carrying_the_pair(router: &MultiServiceRouter, row: &Row) -> String {
    let created_with = match row.written {
        Written::AtCreate => row.value,
        Written::Overwritten => SUPERSEDED_VALUE,
    };
    let created = sns(
        router,
        row.case,
        row.region,
        "CreateTopic",
        &[
            ("Name", row.name),
            ("Tags.member.1.Key", row.key),
            ("Tags.member.1.Value", created_with),
        ],
    )
    .await;
    let arn = element(&created, "TopicArn");
    if matches!(row.written, Written::Overwritten) {
        let _ = sns(
            router,
            row.case,
            row.region,
            "TagResource",
            &[
                ("ResourceArn", &arn),
                ("Tags.member.1.Key", row.key),
                ("Tags.member.1.Value", row.value),
            ],
        )
        .await;
    }
    arn
}

/// THE RULE over the whole sequence, on the emulator a client dials: each row's topic is
/// discovered by every filter form that names the pair it holds, is discovered by no form that
/// does not, and — once Amazon SNS's `UntagResource` has taken the key off the one tag set it has
/// — is discovered by none of them, while that service's own reader reports the tag gone where it
/// is HELD.
#[test]
fn the_assembled_emulator_discovers_filters_and_withdraws_an_sns_topic_by_its_tag() {
    std::thread::Builder::new()
        .name("assembled-tag-index".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                // The IO and TIME drivers a service's background work needs.
                .enable_all()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(async {
                let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
                let mut router = build_router(engine);
                // These cases are about the inventory the assembled emulator reports, not about
                // SigV4: the `Authorization` header each call carries is what routes it to a
                // signing name and what names the Region, not something to be verified here.
                router.set_request_authentication(false);

                for row in ROWS {
                    let case = row.case;
                    let arn = topic_carrying_the_pair(&router, row).await;
                    let expected: BTreeMap<String, String> =
                        [(row.key.to_string(), row.value.to_string())].into();

                    // Discovered: every selecting form reports the ARN Amazon SNS minted,
                    // carrying exactly the tag set that service holds for it.
                    for (form, filter) in selecting_filters(row) {
                        let selected = index(&router, case, row.region, &filter).await;
                        let reported = selected.get(&arn).unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: expected {form} to select {arn} in {}, got \
                                 {selected:?}",
                                row.region
                            )
                        });
                        assert_eq!(
                            reported, &expected,
                            "case {case:?}: expected {arn} to carry {expected:?} under {form}, \
                             got {reported:?}"
                        );
                    }

                    // Filtered: no excluding form selects it, and each of those answers is the
                    // modelled success with an empty list.
                    for (form, filter) in excluding_filters(row) {
                        selects_nothing(&router, case, row.region, &form, &filter).await;
                    }

                    // Withdrawn: the key comes off through the OWNING service's tag plane.
                    let _ = sns(
                        &router,
                        case,
                        row.region,
                        "UntagResource",
                        &[("ResourceArn", &arn), ("TagKeys.member.1", row.key)],
                    )
                    .await;

                    for (form, filter) in selecting_filters(row) {
                        let withdrawn = index(&router, case, row.region, &filter).await;
                        assert!(
                            !withdrawn.contains_key(&arn),
                            "case {case:?}: expected {arn} to leave the selection of {form} once \
                             the key was removed, got {withdrawn:?}"
                        );
                    }

                    // The round trip on the write: the tag is gone where it is HELD, not only
                    // where it is reported.
                    let held = sns(
                        &router,
                        case,
                        row.region,
                        "ListTagsForResource",
                        &[("ResourceArn", &arn)],
                    )
                    .await;
                    assert!(
                        !held.contains(row.key),
                        "case {case:?}: expected Amazon SNS to hold no {:?} tag for {arn}, got \
                         {held}",
                        row.key
                    );
                }
            });
        })
        .expect("spawn the assembled-index thread")
        .join()
        .expect("the assembled emulator must report an SNS topic by its own tag");
}
