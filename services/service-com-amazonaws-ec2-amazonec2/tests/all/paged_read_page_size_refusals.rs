// SPDX-License-Identifier: CC0-1.0

//! THE RULE: a `MaxResults` outside the range a paged EC2 read publishes is refused with THAT
//! read's own error code — per BOUND of its range — and in that read's own sentence, never with
//! one canned page-size refusal shared by every operation. Driven over the wire the service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML — README.md
//! / OPERATIONS.md "Wire protocol").
//!
//! EC2 models no error shapes at all (`smithy_query(query="operation", …)` reports `errors: []`),
//! so the `<Code>` and the `<Message>` of a refusal are the whole contract a paging client
//! branches on: a client that walks a Describe loop and sees a page-size problem reported under
//! an error class EC2 never uses for one takes the wrong branch, and one that reads the limit out
//! of the sentence reads a limit that is not the one the operation publishes.
//!
//! Every row is a distinct input along what the rule generalises over:
//!
//! * WHICH READ answers — seventeen paged reads, each with the code and the sentence recorded for
//!   it;
//! * WHICH BOUND the value missed, and HOW FAR outside it is — one page past a bound and far
//!   past it, so the sentence states the bound rather than the distance;
//! * WHICH SENTENCE that read words — the core validator's, with the comparison worded `less`,
//!   `smaller` or excluding the bound altogether and the member spelled as the model declares it
//!   or as the wire spells it; the parameter layer's clause, which states no reason at all; AWS's
//!   own validation clause for the value; the sentences that quote the value and state the whole
//!   window, state the whole permitted interval or range, the one bound the value may not pass,
//!   or the smallest page the read serves;
//! * and the CODE, which differs per read and per bound: the last rows are a paged read whose own
//!   refusal is NOT recorded, which keeps EC2's own page-size code and the sentence every such
//!   read answers on either bound — so what the rows above show is each read's own recorded
//!   answer rather than a new default.
//!
//! The counter-rows hold the rest of the behaviour: every published bound is itself a page size
//! the read SERVES, the read whose member publishes no maximum at all serves a page far larger
//! than every other read's ceiling, and the two reads recorded SERVING a page below their
//! published floor answer one — so the refusals are about each read's own window and not about
//! naming a page size at all.
//!
//! The codes and the sentences are spelled out here as literals rather than read from
//! `ec2::state`: a suite that imported the service's own constant would pass by agreeing with
//! itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};

/// The Region every call here is signed for. None of these refusals is Region-scoped; the Region
/// only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// EC2's code for a request member carrying a value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's own code for a page size an operation will not page with.
const INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// One `(name, value)` form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// The core parameter validator's sentence: the value in SPACED parentheses, the member as that
/// surface spells it, and the bound the value had to stay inside, compared with `comparison`.
fn validator_sentence(value: &str, parameter: &str, comparison: &str, bound: i64) -> String {
    format!(
        "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value {comparison} \
         than or equal to {bound}."
    )
}

/// That same validator sentence with the bound EXCLUDED — "greater than 5" rather than "greater
/// than or equal to 5" — which is how it reads on the reads recorded answering it that way.
fn validator_sentence_past_bound(
    value: &str,
    parameter: &str,
    comparison: &str,
    bound: i64,
) -> String {
    format!(
        "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value {comparison} \
         than {bound}."
    )
}

/// The sentence that QUOTES the value the request sent and then states the whole window of page
/// sizes the read serves, naming the member twice.
fn quoted_value_within_range(value: &str, parameter: &str, window: (i64, i64)) -> String {
    let (minimum, maximum) = window;
    format!(
        "Invalid value '{value}' for parameter {parameter}. {parameter} must be between {minimum} \
         and {maximum}."
    )
}

/// AWS's own validation clause for a page size past the largest page a read serves, inside the
/// envelope AWS states it in: the member as AWS's model layer names it, the value as the request
/// sent it and the bound it had to stay inside.
fn validation_clause_past_ceiling(value: &str, parameter: &str, bound: i64) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{parameter}' failed to satisfy \
         constraint: Member must have value less than or equal to {bound}"
    )
}

/// One refused page size: the call that carries it, and the refusal it earns.
struct Row {
    /// What makes this row a different input.
    case: &'static str,
    /// The ec2Query action.
    action: &'static str,
    /// The fields the read needs beside `MaxResults` to get as far as its page size.
    extra: Vec<(String, String)>,
    /// The page size the request asks for.
    max_results: &'static str,
    /// The `<Code>` that read answers on the bound this value missed.
    code: &'static str,
    /// The `<Message>` it answers, as AWS words it for that read.
    message: String,
}

/// A VPC of the account, as `CreateVpc` minted it — the resource the read of the security groups
/// a VPC can be used with is OF, so that read gets as far as the page size it was asked for.
async fn a_vpc(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, "CreateVpc", &[p("CidrBlock", "10.0.0.0/16")]).await;
    assert_eq!(
        status, 200,
        "the fixture VPC must be created, got {status} with body {body}"
    );
    element(&body, "vpcId").unwrap_or_else(|| panic!("the create must report a vpcId: {body}"))
}

/// An AMI of the account, under the id `RegisterImage` minted for it — an `ImageId` reaches EC2
/// as an identifier the service decodes, so the read of an image's references is given one the
/// service issued.
async fn an_image(router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        "RegisterImage",
        &[
            p("Name", "page-size-refusals"),
            p("RootDeviceName", "/dev/sda1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture image must be registered, got {status} with body {body}"
    );
    element(&body, "imageId").unwrap_or_else(|| panic!("the register must report an imageId: {body}"))
}

/// RULE: a page size outside the range a read publishes carries THAT read's own code and its own
/// sentence, on each bound of its range.
#[tokio::test]
async fn a_page_size_outside_a_reads_range_carries_that_reads_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = a_vpc(&router).await;
    let image_id = an_image(&router).await;

    let rows: Vec<Row> = vec![
        // `RouteServerMaxResults` publishes 5..1000: the ceiling refusal states the member and
        // the largest page the read serves, and nothing of the request at all.
        Row {
            case: "one page past the route server endpoint ceiling",
            action: "DescribeRouteServerEndpoints",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: "MaxResults may not be more than 1000.".to_string(),
        },
        Row {
            case: "far past the route server endpoint ceiling, in the same sentence",
            action: "DescribeRouteServerEndpoints",
            extra: Vec::new(),
            max_results: "10000",
            code: INVALID_PARAMETER_VALUE,
            message: "MaxResults may not be more than 1000.".to_string(),
        },
        // `DescribeSecondaryInterfacesMaxResults` and `DescribeSecondaryNetworksMaxResults` both
        // publish 5..1000, and both reads are refused by the core validator with the comparison
        // worded `less`, naming the member in the lowerCamel the wire spells it.
        Row {
            case: "below the secondary interface floor",
            action: "DescribeSecondaryInterfaces",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("4", "maxResults", "greater", 5),
        },
        Row {
            case: "past the secondary interface ceiling, worded `less`",
            action: "DescribeSecondaryInterfaces",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("1001", "maxResults", "less", 1000),
        },
        Row {
            case: "below the secondary network floor",
            action: "DescribeSecondaryNetworks",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("4", "maxResults", "greater", 5),
        },
        Row {
            case: "far past the secondary network ceiling, worded `less`",
            action: "DescribeSecondaryNetworks",
            extra: Vec::new(),
            max_results: "10000",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("10000", "maxResults", "less", 1000),
        },
        // The read of the security groups a VPC can be used with words that same sentence, and is
        // given a VPC the account holds so the page size is what it answers for.
        Row {
            case: "below the floor the VPC security group read publishes",
            action: "GetSecurityGroupsForVpc",
            extra: vec![p("VpcId", vpc_id.clone())],
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("4", "maxResults", "greater", 5),
        },
        Row {
            case: "past the ceiling the VPC security group read publishes",
            action: "GetSecurityGroupsForVpc",
            extra: vec![p("VpcId", vpc_id.clone())],
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("1001", "maxResults", "less", 1000),
        },
        // The DHCP option set read words that validator sentence naming the member as the MODEL
        // declares it, with the comparison read off the bound that was missed.
        Row {
            case: "below the DHCP option set floor, naming the member as the model declares it",
            action: "DescribeDhcpOptions",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("4", "MaxResults", "greater", 5),
        },
        Row {
            case: "past the DHCP option set ceiling, worded `smaller`",
            action: "DescribeDhcpOptions",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("1001", "MaxResults", "smaller", 1000),
        },
        // The service-link virtual interface read is refused by the request-PARAMETER layer,
        // whose clause names the value in UNSPACED parentheses and states no reason after the
        // separating space.
        Row {
            case: "past the service-link virtual interface ceiling, refused by the parameter layer",
            action: "DescribeServiceLinkVirtualInterfaces",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: "Value (1001) for parameter MaxResults is invalid. ".to_string(),
        },
        // The VPC block-public-access exclusion read states the WHOLE interval its
        // `DescribeVpcBlockPublicAccessExclusionsMaxResults` publishes (5..1000), whichever end
        // the value fell outside.
        Row {
            case: "below the exclusion read's floor, which states its whole interval",
            action: "DescribeVpcBlockPublicAccessExclusions",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: "Value (4) for parameter MaxResults is invalid. Value must be between \
                      [5, 1000]."
                .to_string(),
        },
        Row {
            case: "past the exclusion read's ceiling, in that same interval sentence",
            action: "DescribeVpcBlockPublicAccessExclusions",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: "Value (1001) for parameter MaxResults is invalid. Value must be between \
                      [5, 1000]."
                .to_string(),
        },
        // `DescribeImageReferencesMaxResults` publishes a minimum and NO maximum, so this read
        // can only ever be refused on its floor — which it states as the smallest page it serves,
        // naming nothing of the request.
        Row {
            case: "below the image reference floor",
            action: "DescribeImageReferences",
            extra: vec![
                p("ImageId.1", image_id.clone()),
                p("IncludeAllResourceTypes", "true"),
            ],
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: "The specified maxResults value isn't valid. The value must be 5 or greater."
                .to_string(),
        },
        Row {
            case: "the smallest page size there is, below the image reference floor",
            action: "DescribeImageReferences",
            extra: vec![
                p("ImageId.1", image_id.clone()),
                p("IncludeAllResourceTypes", "true"),
            ],
            max_results: "1",
            code: INVALID_PARAMETER_VALUE,
            message: "The specified maxResults value isn't valid. The value must be 5 or greater."
                .to_string(),
        },
        // `DescribeInstanceImageMetadataMaxResults` publishes 1..1000, and this read states that
        // whole range of page sizes with each bound in the digit grouping AWS prints it in.
        Row {
            case: "a page of none, below the instance image metadata floor",
            action: "DescribeInstanceImageMetadata",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_PARAMETER_VALUE,
            message: "The maximum number of results per page must be in the range [1:1,000]."
                .to_string(),
        },
        Row {
            case: "past the instance image metadata ceiling, in that same range sentence",
            action: "DescribeInstanceImageMetadata",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: "The maximum number of results per page must be in the range [1:1,000]."
                .to_string(),
        },
        // The two application-status reads of a CHECK quote the value and then state the whole
        // window of page sizes they serve, naming the member as the model declares it, under the
        // code EC2 answers for a parameter carrying a value it cannot use — each off its own
        // published range (`DescribeApplicationStatusCheckAssociationsMaxResults` 5..1000,
        // `DescribeApplicationStatusChecksMaxResults` 5..100), so the numbers a row states are
        // that read's own.
        Row {
            case: "below the check association floor, which quotes the value and its window",
            action: "DescribeApplicationStatusCheckAssociations",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: quoted_value_within_range("4", "MaxResults", (5, 1000)),
        },
        Row {
            case: "past the check association ceiling, in that same window sentence",
            action: "DescribeApplicationStatusCheckAssociations",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: quoted_value_within_range("1001", "MaxResults", (5, 1000)),
        },
        Row {
            case: "below the application status check floor, whose window ends at 100",
            action: "DescribeApplicationStatusChecks",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: quoted_value_within_range("4", "MaxResults", (5, 100)),
        },
        Row {
            case: "far past the application status check ceiling, in that same window sentence",
            action: "DescribeApplicationStatusChecks",
            extra: Vec::new(),
            max_results: "10000",
            code: INVALID_PARAMETER_VALUE,
            message: quoted_value_within_range("10000", "MaxResults", (5, 100)),
        },
        // The ClassicLink instance read is refused by the core validator with the bound EXCLUDED,
        // naming the member in the lowerCamel the wire spells it
        // (`DescribeClassicLinkInstancesMaxResults`, 5..1000).
        Row {
            case: "below the ClassicLink instance floor, stated exclusively",
            action: "DescribeClassicLinkInstances",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence_past_bound("4", "maxResults", "greater", 5),
        },
        Row {
            case: "past the ClassicLink instance ceiling, stated exclusively",
            action: "DescribeClassicLinkInstances",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence_past_bound("1001", "maxResults", "smaller", 1000),
        },
        // The aggregated application-status read states the member and the largest page it serves
        // and nothing of the request (`DescribeApplicationStatusMaxResults`, 1..100). Its words
        // are the CEILING's, so the floor keeps the code and the sentence every read whose own
        // refusal is not recorded answers — the two rows below are one read answering each bound
        // differently.
        Row {
            case: "past the application status ceiling, which states the maximum it serves",
            action: "DescribeApplicationStatus",
            extra: Vec::new(),
            max_results: "101",
            code: INVALID_PARAMETER_VALUE,
            message: "The value of maxResults exceeds the maximum of 100.".to_string(),
        },
        Row {
            case: "a page of none, below the application status floor, whose words are the \
                   ceiling's",
            action: "DescribeApplicationStatus",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("0", "maxResults", "greater", 1),
        },
        // The instance event window read is refused at AWS's MODEL layer, whose clause names the
        // page size as that layer names it (`ResultRange`, 20..500). A page BELOW its floor is one
        // this read SERVES, so only the ceiling is refused.
        Row {
            case: "past the instance event window ceiling, in AWS's validation clause",
            action: "DescribeInstanceEventWindows",
            extra: Vec::new(),
            max_results: "501",
            code: INVALID_PARAMETER_VALUE,
            message: validation_clause_past_ceiling("501", "maxResults", 500),
        },
        Row {
            case: "far past the instance event window ceiling, in that same clause",
            action: "DescribeInstanceEventWindows",
            extra: Vec::new(),
            max_results: "10000",
            code: INVALID_PARAMETER_VALUE,
            message: validation_clause_past_ceiling("10000", "maxResults", 500),
        },
        // The instance TOPOLOGY read states the whole range of page sizes it serves and nothing of
        // the request (`DescribeInstanceTopologyMaxResults`, 1..100), whichever end the value fell
        // outside.
        Row {
            case: "a page of none, below the instance topology floor",
            action: "DescribeInstanceTopology",
            extra: Vec::new(),
            max_results: "0",
            code: INVALID_PARAMETER_VALUE,
            message: "The maximum number of results per page must be in the range [1:100]."
                .to_string(),
        },
        Row {
            case: "past the instance topology ceiling, in that same range sentence",
            action: "DescribeInstanceTopology",
            extra: Vec::new(),
            max_results: "101",
            code: INVALID_PARAMETER_VALUE,
            message: "The maximum number of results per page must be in the range [1:100]."
                .to_string(),
        },
        // The internet gateway read words the core validator's sentence naming the member as the
        // MODEL declares it and ADMITTING the bound (`DescribeInternetGatewaysMaxResults`,
        // 5..1000), with the comparison read off the bound that was missed.
        Row {
            case: "below the internet gateway floor, naming the member as the model declares it",
            action: "DescribeInternetGateways",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("4", "MaxResults", "greater", 5),
        },
        Row {
            case: "past the internet gateway ceiling, worded `smaller`",
            action: "DescribeInternetGateways",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_PARAMETER_VALUE,
            message: validator_sentence("1001", "MaxResults", "smaller", 1000),
        },
        // The control: a paged read whose own refusal is NOT recorded keeps EC2's own page-size
        // code and the sentence every such read answers, on either bound — so what the rows above
        // show is each read's own recorded answer rather than a new default.
        Row {
            case: "below the transit gateway connect floor, whose refusal is not recorded",
            action: "DescribeTransitGatewayConnects",
            extra: Vec::new(),
            max_results: "4",
            code: INVALID_MAX_RESULTS,
            message: validator_sentence("4", "maxResults", "greater", 5),
        },
        Row {
            case: "past the transit gateway connect ceiling, whose refusal is not recorded",
            action: "DescribeTransitGatewayConnects",
            extra: Vec::new(),
            max_results: "1001",
            code: INVALID_MAX_RESULTS,
            message: validator_sentence("1001", "maxResults", "smaller", 1000),
        },
    ];

    for row in rows {
        let mut params = row.extra.clone();
        params.push(p("MaxResults", row.max_results));
        let (status, body) = call(&router, row.action, &params).await;
        let case = row.case;
        assert_eq!(
            status, REFUSAL,
            "case {case:?}: expected HTTP {REFUSAL} from {}, got {status} with body {body}",
            row.action
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected the code {:?} from {}, got {code:?} in {body}",
            row.code, row.action
        );
        let message = error_message(&body);
        assert_eq!(
            message, row.message,
            "case {case:?}: expected the message {:?} from {}, got {message:?}",
            row.message, row.action
        );
    }
}

/// One read and the page sizes it SERVES: its published bounds, the page below its floor the two
/// reads recorded serving one answer, and for the read that publishes no maximum a page past
/// every other read's ceiling.
struct Served {
    /// The ec2Query action.
    action: &'static str,
    /// The fields the read needs beside `MaxResults`.
    extra: Vec<(String, String)>,
    /// The page sizes it answers with a page.
    page_sizes: &'static [&'static str],
}

/// THE COUNTER-RULE: every bound a read publishes IS a page size it serves, and a read whose
/// member publishes no maximum serves a page far larger than every other read's ceiling — so the
/// refusals above are about each read's own window rather than about naming a page size at all.
#[tokio::test]
async fn every_published_bound_is_a_page_size_the_read_serves() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = a_vpc(&router).await;
    let image_id = an_image(&router).await;

    let served: Vec<Served> = vec![
        // These two reads are recorded SERVING a page below their published floor — the window
        // the service behind them holds a request to is wider at that end than the range their
        // member publishes — so a page of four is a page they answer rather than refuse.
        Served {
            action: "DescribeRouteServerEndpoints",
            extra: Vec::new(),
            page_sizes: &["4", "5", "1000"],
        },
        Served {
            action: "DescribeServiceLinkVirtualInterfaces",
            extra: Vec::new(),
            page_sizes: &["4", "5", "1000"],
        },
        Served {
            action: "DescribeSecondaryInterfaces",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeSecondaryNetworks",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "GetSecurityGroupsForVpc",
            extra: vec![p("VpcId", vpc_id)],
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeDhcpOptions",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeVpcBlockPublicAccessExclusions",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        // The read whose member publishes a minimum and NO maximum serves a page far larger than
        // every other read's ceiling.
        Served {
            action: "DescribeImageReferences",
            extra: vec![
                p("ImageId.1", image_id),
                p("IncludeAllResourceTypes", "true"),
            ],
            page_sizes: &["5", "100000"],
        },
        Served {
            action: "DescribeInstanceImageMetadata",
            extra: Vec::new(),
            page_sizes: &["1", "1000"],
        },
        Served {
            action: "DescribeTransitGatewayConnects",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        // The reads whose own refusals the rows above pin: each published bound is a page size
        // they serve, so those refusals are about the bound rather than about naming a page size.
        Served {
            action: "DescribeApplicationStatusCheckAssociations",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeApplicationStatusChecks",
            extra: Vec::new(),
            page_sizes: &["5", "100"],
        },
        Served {
            action: "DescribeClassicLinkInstances",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
        Served {
            action: "DescribeApplicationStatus",
            extra: Vec::new(),
            page_sizes: &["1", "100"],
        },
        Served {
            action: "DescribeInstanceEventWindows",
            extra: Vec::new(),
            page_sizes: &["20", "500"],
        },
        Served {
            action: "DescribeInstanceTopology",
            extra: Vec::new(),
            page_sizes: &["1", "100"],
        },
        Served {
            action: "DescribeInternetGateways",
            extra: Vec::new(),
            page_sizes: &["5", "1000"],
        },
    ];

    for row in served {
        let action = row.action;
        for page_size in row.page_sizes {
            let mut params = row.extra.clone();
            params.push(p("MaxResults", *page_size));
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 200,
                "case {action:?} asked for a page of {page_size}: expected HTTP 200, got {status} \
                 with body {body}"
            );
        }
    }
}
