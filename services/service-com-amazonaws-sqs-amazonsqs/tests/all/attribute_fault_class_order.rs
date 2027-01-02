// SPDX-License-Identifier: CC0-1.0

//! WHICH attribute a request carrying several faulty `Attributes` entries is refused for, driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared
//! harness in [`super::support`].
//!
//! THE RULE, stated over the WALK each call makes over the map: a map carrying several faulty
//! entries is refused for the entry the call's own walk reaches first. Both calls judge a value the
//! attribute's published value SET does not hold ahead of every other entry, and the one change no
//! queue admits after all of them. Between those ends:
//!
//! * a WRITE walks the entries in the order the REQUEST wrote them, so two faults of one step are
//!   answered for the one written first; a value it read no FLAG in, then the entries of an
//!   attribute that applies only to the FIFO kind of queue, then a value below the smallest its
//!   attribute takes, then the dead-letter policy's document stand in steps of their own and are
//!   answered however late or early they were written;
//! * a CREATE walks the attribute set in a FIXED order — a value above the largest its attribute
//!   takes beside a name the call does not have (one step, that), then text no number of the
//!   attribute's form could be read in, then the forms it read no value in at all, then a value
//!   below the smallest — and inside one step the attribute whose NAME comes first, so the same map
//!   in any key order draws the same answer;
//! * inside one step of either walk, an attribute whose admissible values depend on another
//!   attribute's value (the high-throughput limit, admissible only for one value of the
//!   deduplication scope) is answered after that attribute.
//!
//! These rows drive the whole of that walk with EXACT answers, and each row is paired with a
//! sibling carrying the same steps on other attributes with other values, so the rows span the
//! walk rather than the maps one recording happened to carry.
//! [`super::attribute_refusal_precedence`] drives the same rule over pairs in both key orders.

use super::support::{
    create_ok, create_queue_in_order, emulator, error_code, fifo_attributes, message_of,
    set_attributes_in_order,
};

/// One row: the call, the `Attributes` entries in the order the row writes them, and the refusal
/// the rule says that map draws — the code and the whole sentence.
struct Row {
    case: &'static str,
    on_create: bool,
    entries: &'static [(&'static str, &'static str)],
    code: &'static str,
    message: &'static str,
}

/// The rows, two to a step pairing: the first of each pair is a map this service's recordings
/// pin, the second the same steps on other attributes and other values.
///
/// Source of the bounds each faulty value breaks: the `Attributes` documentation of
/// `CreateQueue`/`SetQueueAttributes` — "An integer from 0 to 43,200" (`VisibilityTimeout`), "An
/// integer from 1,024 bytes ... to 1,048,576 bytes" (`MaximumMessageSize`), "An integer from 60
/// seconds ... to 1,209,600 seconds" (`MessageRetentionPeriod`), "An integer from 0 to 20
/// (seconds)" (`ReceiveMessageWaitTimeSeconds`), "An integer from 0 to 900 seconds"
/// (`DelaySeconds`), "An integer representing seconds, between 60 seconds ... and 86,400 seconds"
/// (`KmsDataKeyReusePeriodSeconds`), and the two flags, which take `true` and `false`.
const ROWS: &[Row] = &[
    // A WRITE answers the entry the request wrote first, so one map written both ways round draws
    // two different answers.
    Row {
        case: "write: an unreadable queue policy written before an above-maximum number",
        on_create: false,
        entries: &[("Policy", "not-json"), ("DelaySeconds", "901")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter Policy.",
    },
    Row {
        case: "write: the same map with the keys the other way round",
        on_create: false,
        entries: &[("DelaySeconds", "901"), ("Policy", "not-json")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DelaySeconds.",
    },
    Row {
        case: "write: the same two steps on other attributes, the number written first",
        on_create: false,
        entries: &[
            ("ReceiveMessageWaitTimeSeconds", "21"),
            ("RedriveAllowPolicy", "not-json"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ReceiveMessageWaitTimeSeconds.",
    },
    Row {
        case: "write: and that map the other way round",
        on_create: false,
        entries: &[
            ("RedriveAllowPolicy", "not-json"),
            ("ReceiveMessageWaitTimeSeconds", "21"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter RedriveAllowPolicy. Reason: Amazon SQS can't \
                  create the redrive allow policy, as it\u{2019}s in an unsupported format.",
    },
    // A write judges an attribute that applies only to the FIFO kind of queue, and a value below
    // the smallest its attribute takes, after the entries every queue carries — however early the
    // request wrote them.
    Row {
        case: "write: an unreadable FIFO-only flag written before an unreadable flag every queue \
               carries, and a below-minimum number",
        on_create: false,
        entries: &[
            ("ContentBasedDeduplication", "TRUE1"),
            ("SqsManagedSseEnabled", "maybe"),
            ("MessageRetentionPeriod", "30"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter SqsManagedSseEnabled.",
    },
    Row {
        case: "write: the same steps on other attributes",
        on_create: false,
        entries: &[
            ("ContentBasedDeduplication", "1"),
            ("MaximumMessageSize", "1023"),
            ("ReceiveMessageWaitTimeSeconds", "21"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ReceiveMessageWaitTimeSeconds.",
    },
    // A write judges the DEAD-LETTER policy's document where it judges the link itself, after every
    // entry judged on its own text — the permission document included.
    Row {
        case: "write: the two redrive documents, neither of which reads",
        on_create: false,
        entries: &[
            ("RedrivePolicy", "not-json"),
            ("RedriveAllowPolicy", "not-json"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter RedriveAllowPolicy. Reason: Amazon SQS can't \
                  create the redrive allow policy, as it\u{2019}s in an unsupported format.",
    },
    Row {
        case: "write: an unreadable dead-letter document beside an unreadable queue policy",
        on_create: false,
        entries: &[("RedrivePolicy", "not-json"), ("Policy", "not-json")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter Policy.",
    },
    // The ends of the walk, on the write: a value outside a published value set ahead of an entry
    // written before it, and the one change no queue admits behind one written after it.
    Row {
        case: "write: a value outside a published value set written after an unreadable document",
        on_create: false,
        entries: &[("Policy", "not-json"), ("DeduplicationScope", "group")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DeduplicationScope. Reason: not a supported \
                  value.",
    },
    Row {
        case: "write: the queue-type designator written before an above-maximum number",
        on_create: false,
        entries: &[("FifoQueue", "false"), ("DelaySeconds", "901")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DelaySeconds.",
    },
    // A CREATE answers the same attribute in either key order: the above-maximum number ahead of
    // the unreadable flag and the below-minimum size, and the attribute whose name comes first
    // where two stand in one step.
    Row {
        case: "create: above-maximum numbers, an unreadable flag, an unrecognised key and a \
               below-minimum size",
        on_create: true,
        entries: &[
            ("FifoQueue", "true"),
            ("MaximumMessageSize", "1023"),
            ("VisibilityTimeout", "43201"),
            ("Zeta", "x"),
            ("SqsManagedSseEnabled", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    Row {
        case: "create: the same steps on other attributes",
        on_create: true,
        entries: &[
            ("FifoQueue", "true"),
            ("MessageRetentionPeriod", "59"),
            ("ReceiveMessageWaitTimeSeconds", "21"),
            ("Zulu", "x"),
            ("ContentBasedDeduplication", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ReceiveMessageWaitTimeSeconds.",
    },
    // A create reaches a name it does not have before the forms it read no value in at all, and
    // after the numbers it read.
    Row {
        case: "create: an unrecognised key beside an unreadable document and a below-minimum number",
        on_create: true,
        entries: &[
            ("Alpha", "x"),
            ("Policy", "not-json"),
            ("KmsDataKeyReusePeriodSeconds", "59"),
        ],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: the same steps on other attributes",
        on_create: true,
        entries: &[("RedrivePolicy", "not-json"), ("Ant", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Ant.",
    },
    // Two above-maximum numbers: the attribute whose name comes first, in either key order.
    Row {
        case: "create: two above-maximum numbers",
        on_create: true,
        entries: &[("VisibilityTimeout", "43201"), ("DelaySeconds", "901")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DelaySeconds.",
    },
    Row {
        case: "create: the same map with the keys the other way round",
        on_create: true,
        entries: &[("DelaySeconds", "901"), ("VisibilityTimeout", "43201")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DelaySeconds.",
    },
    // Inside ONE step of the create's walk the names are compared AS WRITTEN, so a key spelled in
    // lower case comes after every key spelled in upper case.
    Row {
        case: "create: two unrecognised keys, one of them in lower case",
        on_create: true,
        entries: &[("zeta", "x"), ("Alpha", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: two unrecognised keys, both in upper case",
        on_create: true,
        entries: &[("Omega", "x"), ("Beta", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Beta.",
    },
    // A name the create does not have stands in the SAME step as the values it read and could not
    // take, so the two are answered by the NAME that comes first — either way round.
    Row {
        case: "create: an unrecognised key sorting before an above-maximum number's attribute",
        on_create: true,
        entries: &[("Alpha", "x"), ("VisibilityTimeout", "43201")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: the same pair with the keys the other way round",
        on_create: true,
        entries: &[("VisibilityTimeout", "43201"), ("Alpha", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: an unrecognised key sorting after an above-maximum number's attribute",
        on_create: true,
        entries: &[("Zeta", "x"), ("VisibilityTimeout", "43201")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    Row {
        case: "create: an unrecognised key beside unreadable number text",
        on_create: true,
        entries: &[("Zulu", "x"), ("DelaySeconds", "not-a-number")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Zulu.",
    },
    // A number above the largest its attribute takes is answered ahead of text no number of
    // another attribute's form could be read in, whichever key order the request wrote the two in.
    Row {
        case: "create: an above-maximum number before unreadable number text",
        on_create: true,
        entries: &[
            ("VisibilityTimeout", "43201"),
            ("ReceiveMessageWaitTimeSeconds", "not-a-number"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    Row {
        case: "create: the same pair with the keys the other way round",
        on_create: true,
        entries: &[
            ("ReceiveMessageWaitTimeSeconds", "not-a-number"),
            ("VisibilityTimeout", "43201"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    // A write judges a value it read no FLAG in ahead of the numbers and the documents, however
    // late the request wrote it.
    Row {
        case: "write: an unreadable flag every queue carries written after an above-maximum number",
        on_create: false,
        entries: &[("DelaySeconds", "901"), ("SqsManagedSseEnabled", "maybe")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter SqsManagedSseEnabled.",
    },
    Row {
        case: "write: the same pair with the keys the other way round",
        on_create: false,
        entries: &[("SqsManagedSseEnabled", "maybe"), ("DelaySeconds", "901")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter SqsManagedSseEnabled.",
    },
    Row {
        case: "write: an unreadable flag written after an unreadable document",
        on_create: false,
        entries: &[("Policy", "not-json"), ("SqsManagedSseEnabled", "1")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter SqsManagedSseEnabled.",
    },
    // Both halves of the high-throughput pair outside the set each publishes: the throughput limit
    // is admissible only for one value of the deduplication scope, so the SCOPE is answered —
    // whichever order the request wrote the two in.
    Row {
        case: "write: the throughput limit written before the scope it depends on",
        on_create: false,
        entries: &[
            ("FifoThroughputLimit", "nowhere"),
            ("DeduplicationScope", "nowhere"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DeduplicationScope. Reason: not a supported \
                  value.",
    },
    Row {
        case: "write: the same pair with the keys the other way round",
        on_create: false,
        entries: &[
            ("DeduplicationScope", "queue-wide"),
            ("FifoThroughputLimit", "perMessage"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DeduplicationScope. Reason: not a supported \
                  value.",
    },
];

/// RULE: each map is refused for the attribute the walk reaches first, with that attribute's own
/// code and sentence.
#[tokio::test]
async fn a_faulty_map_is_refused_for_the_attribute_the_walk_reaches_first() {
    for (index, row) in ROWS.iter().enumerate() {
        let router = emulator();
        // A queue the create designates as FIFO needs the name a FIFO queue carries; a create
        // that designates none builds a standard queue. The write rows address a FIFO queue,
        // which carries every attribute they name.
        let designates_fifo = row.entries.iter().any(|(name, _)| *name == "FifoQueue");
        let name = match row.on_create && !designates_fifo {
            true => format!("classes-{index}"),
            false => format!("classes-{index}.fifo"),
        };
        let (status, parsed) = match row.on_create {
            true => create_queue_in_order(&router, &name, row.entries).await,
            false => {
                let url = create_ok(&router, &name, &fifo_attributes(&[])).await;
                set_attributes_in_order(&router, &url, row.entries).await
            }
        };
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, row.code, row.message.to_string()),
            "case {}: expected {} / {}, got {status} with {parsed}",
            row.case,
            row.code,
            row.message
        );
    }
}
