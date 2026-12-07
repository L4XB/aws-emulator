// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS an S3 Control tagging call arrives at, DIALLED over a real socket, and the tag
//! text that address stores or refuses.
//!
//! # The rule under test
//!
//! **Every operation of S3 Control carries the modelled endpoint host prefix `{AccountId}.`
//! and binds `AccountId` as both `@httpHeader("x-amz-account-id")` and `@hostLabel`
//! (`@pattern ^\d{12}$`), so a client addresses `<12-digit account id>.<whatever endpoint
//! authority it resolved>` — and a request stating such a host is served by the same handlers,
//! with the same answers, as one stating the bare authority. A tag whose key or value is
//! outside the published tag character class or length limits is therefore refused at that
//! address too, with the error code `InvalidTag` at HTTP 400 and the fixed invalid-tag
//! sentence, and nothing is written; a tag inside them is stored and reads back through both
//! APIs that hold a bucket's one tag set.**
//!
//! Sources: `smithy_query(query="operation", operation="TagResource,ListTagsForResource")` —
//! both are bound under `endpoint.hostPrefix` `{AccountId}.` with `AccountId` `@required`,
//! `hostLabel` and `httpHeader: x-amz-account-id`, `TagResource` is `POST
//! /v20180820/tags/{ResourceArn+}` answering 204 and `ListTagsForResource` `GET` the same
//! template answering 200 — and `smithy_query(query="shape",
//! shape="Tag,TagKeyString,TagValueString")`, where `Tag$Key` targets `TagKeyString`
//! (`@length` 1..128) and `Tag$Value` targets `TagValueString` (`@length` 0..256), both under
//! the one `@pattern` `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`.
//!
//! # What this suite adds to its siblings
//!
//! `resource_tag_text.rs` pins the text rule, and `account_authorization.rs` /
//! `account_host_prefix_letter_case.rs` pin which ACCOUNT a prefixed request names — all three
//! by dispatching a buffered request through the router in process, where the host is a header
//! value this test target wrote. None of them can show the thing a client is stopped by: that
//! the account-prefixed address is one this emulator ANSWERS on. So here the assembled
//! emulator (Amazon S3 beside S3 Control on one engine, the assembly `core/router` performs) is
//! SERVED on a real ephemeral loopback socket, and every call is written onto a TCP connection
//! to it as HTTP/1.1 — a bucket created through Amazon S3's own API, then the tagging calls
//! stating the account-prefixed host a client builds from the modelled prefix.
//!
//! The rows span what the rule generalises over: the authority the prefix sits ahead of (the
//! loopback address and the loopback name with the port, the public endpoint, a named host of
//! an operator's own) with the bare authority as the control every prefixed answer is compared
//! against; and, for the text, WHICH HALF of the tag carries it (key, value), WHY it is outside
//! the rules (a character the class does not list, a symbol rather than a letter, no characters
//! at all, one character past the limit), the SCRIPT it is written in, every punctuation mark
//! the class lists, an empty value, and text exactly AT each published limit.
//!
//! Nothing here waits for a span: the only waits are one connect's and one exchange's own
//! generous deadlines, and nothing asserts how long anything took. The connection this suite
//! opens is to the loopback socket THIS test target just served, and it lives in the test
//! target alone — nothing in `src/` dials anything.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

use crate::access_point_lifecycle::{
    xml_escape, xml_unescape, ACCOUNT, OTHER_ACCOUNT, REGION, XMLNS,
};
use crate::object_store::{elements, ObjectStore};

/// The code a client branches on for a tag that does not pass input validation, and the status
/// it arrives with. Spelled out here rather than read from the implementation's own constants,
/// so a change to them fails this suite.
const INVALID_TAG_CODE: &str = "InvalidTag";
const INVALID_TAG_STATUS: u16 = 400;

/// The sentence S3 states for such a tag: fixed text, naming the character class and both
/// published limits and echoing no value of the request.
const INVALID_TAG_MESSAGE: &str = "This request contains a tag key or value that isn't \
     valid. Valid characters include the following: [a-zA-Z+-=._:/]. Tag keys can contain \
     up to 128 characters. Tag values can contain up to 256 characters.";

/// The published limits that sentence spells, in Unicode characters: `TagKeyString` is
/// `@length` 1..128 and `TagValueString` `@length` 0..256.
const MAX_TAG_KEY_CHARS: usize = 128;
const MAX_TAG_VALUE_CHARS: usize = 256;

/// The status and code Amazon S3 answers a bucket that carries no tag set at all with, which is
/// how this suite reads "nothing was written" out of the OTHER API holding a bucket's tag set.
const NO_TAG_SET_STATUS: u16 = 404;
const NO_TAG_SET_CODE: &str = "NoSuchTagSet";

/// The answer S3 Control gives a request addressed in an account the caller holds no
/// credentials for, which is what the host label being READ rather than dropped looks like.
const FOREIGN_ACCOUNT_STATUS: u16 = 403;
const FOREIGN_ACCOUNT_CODE: &str = "AccessDenied";

/// The status `TagResource`'s modelled success is (`smithy_query(query="operation",
/// operation="TagResource")`: `http.code` 204), and `ListTagsForResource`'s.
const TAG_RESOURCE_STATUS: u16 = 204;
const LIST_TAGS_STATUS: u16 = 200;

/// The XML namespace an Amazon S3 request payload carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// How long one connect, or one HTTP exchange on the emulator's own socket, may take.
/// Generous: nothing here measures the wait, only what the address answered.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);

/// One answer read off the socket: the status line's status and the body text.
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    /// The text of every `<name>` element of the answer, with the escaped forms this
    /// emulator's serializer writes resolved back — so a value carrying one compares as the
    /// service worded it rather than as its escaping.
    fn texts(&self, name: &str) -> Vec<String> {
        elements(&self.body, name)
            .iter()
            .map(|text| xml_unescape(text))
            .collect()
    }

    /// The S3-style error code (`<Code>`) of a failure answer, or the empty string.
    fn code(&self) -> String {
        self.texts("Code").into_iter().next().unwrap_or_default()
    }

    /// The `<Message>` of a failure answer, or the empty string.
    fn message(&self) -> String {
        self.texts("Message").into_iter().next().unwrap_or_default()
    }

    /// The `(Key, Value)` pairs the answer reports, sorted: a tag set is a set, so no member
    /// order is part of the contract.
    fn tags(&self) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = self
            .texts("Key")
            .into_iter()
            .zip(self.texts("Value"))
            .collect();
        pairs.sort();
        pairs
    }
}

/// The SigV4 credential scope every call below carries: it names the signing name the request
/// routes by and the Region a handler reads off it. Nothing here signs — the served router runs
/// with request authentication off — so only the scope is read.
fn credential_scope() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One HTTP/1.1 exchange written onto a TCP connection to the emulator's own socket.
///
/// The connection is opened to the loopback port the emulator is served on — which is what a
/// client that resolved `authority` to this emulator's address does — and `authority` is what
/// the request STATES it was sent to, which is the address the service reads the account's host
/// label off. `connection: close` is what makes the answer end at EOF, so no body framing has
/// to be re-implemented here.
fn exchange(
    case: &str,
    port: u16,
    authority: &str,
    account: Option<&str>,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    let mut conn = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap_or_else(|error| {
        panic!("case {case:?}: the emulator's socket must accept a connection, got {error}")
    });
    conn.set_read_timeout(Some(EXCHANGE_DEADLINE))
        .and_then(|()| conn.set_write_timeout(Some(EXCHANGE_DEADLINE)))
        .unwrap_or_else(|error| panic!("case {case:?}: the connection takes a deadline: {error}"));
    let account_header = match account {
        Some(account) => format!("x-amz-account-id: {account}\r\n"),
        None => String::new(),
    };
    let head = format!(
        "{method} {path} HTTP/1.1\r\n\
         host: {authority}\r\n\
         {account_header}\
         content-type: application/xml\r\n\
         authorization: {}\r\n\
         content-length: {}\r\n\
         connection: close\r\n\r\n",
        credential_scope(),
        body.len()
    );
    conn.write_all(head.as_bytes())
        .and_then(|()| conn.write_all(body.as_bytes()))
        .and_then(|()| conn.flush())
        .unwrap_or_else(|error| {
            panic!("case {case:?}: writing to {authority:?} failed: {error}")
        });
    let mut answered = Vec::new();
    conn.read_to_end(&mut answered).unwrap_or_else(|error| {
        panic!("case {case:?}: reading the answer from {authority:?} failed: {error}")
    });
    let separator = answered
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an HTTP answer from {authority:?}, got {:?}",
                String::from_utf8_lossy(&answered)
            )
        });
    let head = String::from_utf8_lossy(&answered[..separator]).to_string();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse::<u16>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a status line from {authority:?}, got {head:?}")
        });
    Answer {
        status,
        body: String::from_utf8_lossy(&answered[separator + 4..]).to_string(),
    }
}

/// [`exchange`] off the runtime's worker threads: the exchange blocks, and what answers it is a
/// task of this same runtime.
async fn over_the_socket(
    case: &str,
    port: u16,
    authority: &str,
    account: Option<&str>,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    let authority = authority.to_string();
    let account = account.map(str::to_string);
    let (method, path, body) = (method.to_string(), path.to_string(), body.to_string());
    let named = case.to_string();
    ::tokio::task::spawn_blocking(move || {
        exchange(
            &named,
            port,
            &authority,
            account.as_deref(),
            &method,
            &path,
            &body,
        )
    })
    .await
    .unwrap_or_else(|error| panic!("case {case:?}: the exchange did not finish: {error}"))
}

/// The ARN of a general purpose bucket — the first resource `TagResource`'s own documentation
/// names — whose Region and account fields are empty because a bucket name is globally unique.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The `<TagResourceRequest>` body carrying exactly one pair.
fn tag_resource_body(key: &str, value: &str) -> String {
    format!(
        "<TagResourceRequest xmlns=\"{XMLNS}\"><Tags><Tag><Key>{}</Key><Value>{}</Value>\
         </Tag></Tags></TagResourceRequest>",
        xml_escape(key),
        xml_escape(value)
    )
}

/// `POST /v20180820/tags/<arn>` at `authority`, carrying exactly one pair.
async fn tag_resource(
    case: &str,
    port: u16,
    authority: &str,
    bucket: &str,
    key: &str,
    value: &str,
) -> Answer {
    over_the_socket(
        case,
        port,
        authority,
        Some(ACCOUNT),
        "POST",
        &format!("/v20180820/tags/{}", bucket_arn(bucket)),
        &tag_resource_body(key, value),
    )
    .await
}

/// `GET /v20180820/tags/<arn>` at `authority`.
async fn list_tags(case: &str, port: u16, authority: &str, bucket: &str) -> Answer {
    over_the_socket(
        case,
        port,
        authority,
        Some(ACCOUNT),
        "GET",
        &format!("/v20180820/tags/{}", bucket_arn(bucket)),
        "",
    )
    .await
}

/// `PUT /<bucket>` — Amazon S3's own `CreateBucket`, naming the Region in the create's
/// `LocationConstraint`, sent to the BARE authority: an Amazon S3 client applies no host
/// prefix, so the bucket the tagging calls address is created the way a client creates it.
async fn create_bucket(case: &str, port: u16, bare: &str, bucket: &str) {
    let answered = over_the_socket(
        case,
        port,
        bare,
        None,
        "PUT",
        &format!("/{bucket}"),
        &format!(
            "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        ),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: CreateBucket({bucket:?}) must succeed first, got {} with {}",
        answered.status, answered.body
    );
}

/// `GET /<bucket>?tagging` — Amazon S3's own `GetBucketTagging`, which reads the SAME tag set
/// the S3 Control calls above write, so what it reports says whether anything was written.
async fn bucket_tagging(case: &str, port: u16, bare: &str, bucket: &str) -> Answer {
    over_the_socket(
        case,
        port,
        bare,
        None,
        "GET",
        &format!("/{bucket}?tagging"),
        "",
    )
    .await
}

/// Assert `answered` is the invalid-tag refusal: the code a client branches on, the status and
/// the fixed sentence.
fn assert_invalid_tag(case: &str, answered: &Answer) {
    assert_eq!(
        (answered.status, answered.code().as_str()),
        (INVALID_TAG_STATUS, INVALID_TAG_CODE),
        "case {case:?}: expected {INVALID_TAG_STATUS} {INVALID_TAG_CODE}, got {} with {}",
        answered.status,
        answered.body
    );
    assert_eq!(
        answered.message(),
        INVALID_TAG_MESSAGE,
        "case {case:?}: expected the fixed invalid-tag sentence, got {}",
        answered.body
    );
}

/// Assert the bucket carries no tag set at all, read through both APIs that hold it.
async fn assert_no_tags(case: &str, port: u16, authority: &str, bare: &str, bucket: &str) {
    let listed = list_tags(case, port, authority, bucket).await;
    assert_eq!(
        (listed.status, listed.tags()),
        (LIST_TAGS_STATUS, Vec::new()),
        "case {case:?}: a refused tag must not land, got {} with {}",
        listed.status,
        listed.body
    );
    let read = bucket_tagging(case, port, bare, bucket).await;
    assert_eq!(
        (read.status, read.code().as_str()),
        (NO_TAG_SET_STATUS, NO_TAG_SET_CODE),
        "case {case:?}: the bucket must still carry no tag set, got {} with {}",
        read.status,
        read.body
    );
}

/// One address a client reaches this service at: the case, and the authority the request states
/// it was sent to. A client builds the host by prepending the modelled `{AccountId}.` prefix to
/// WHATEVER endpoint authority it resolved, so every prefixed form below is one a client sends,
/// and the bare authority is the control the prefixed answers are compared against.
struct Address {
    case: &'static str,
    authority: String,
    /// The bucket this address's rows are driven against, so one address's writes are never
    /// read as another's.
    bucket: String,
}

fn addresses(port: u16) -> Vec<Address> {
    let forms: Vec<(&'static str, String)> = vec![
        (
            "the loopback address with the port, prefixed",
            format!("{ACCOUNT}.127.0.0.1:{port}"),
        ),
        (
            "the loopback name with the port, prefixed",
            format!("{ACCOUNT}.localhost:{port}"),
        ),
        (
            "the public endpoint, prefixed",
            format!("{ACCOUNT}.s3-control.{REGION}.amazonaws.com"),
        ),
        (
            "a named host of an operator's own, prefixed",
            format!("{ACCOUNT}.emulator.test:{port}"),
        ),
        ("the bare authority, the control", format!("127.0.0.1:{port}")),
    ];
    forms
        .into_iter()
        .enumerate()
        .map(|(index, (case, authority))| Address {
            case,
            authority,
            bucket: format!("tagtext-address-{index}"),
        })
        .collect()
}

/// One tag the surface will NOT take: the case, and the key and value carrying the text.
struct Refused {
    case: &'static str,
    key: String,
    value: String,
}

/// The rows outside the published class and limits, differing along which half of the tag
/// carries the text and why it is outside the rules.
fn refused_rows() -> Vec<Refused> {
    vec![
        Refused {
            // The recorded case: a key carrying `#`, which the class does not list.
            case: "a key carrying a character the class does not list",
            key: "bad#key".to_string(),
            value: "x".to_string(),
        },
        Refused {
            case: "a value carrying a character the class does not list",
            key: "Team".to_string(),
            value: "bad#value".to_string(),
        },
        Refused {
            // `\p{L}` is letters: a symbol is not one, whatever script the rest is in.
            case: "a key carrying a symbol rather than a letter",
            key: "key\u{1F642}".to_string(),
            value: "x".to_string(),
        },
        Refused {
            case: "a value carrying a symbol rather than a letter",
            key: "Team".to_string(),
            value: "platform\u{1F642}".to_string(),
        },
        Refused {
            // `TagKeyString` is `@length` 1..128, so a key of no characters is outside it.
            case: "a key of no characters at all",
            key: String::new(),
            value: "x".to_string(),
        },
        Refused {
            case: "a key one character past the published limit",
            key: "k".repeat(MAX_TAG_KEY_CHARS + 1),
            value: "v".to_string(),
        },
        Refused {
            case: "a value one character past the published limit",
            key: "Team".to_string(),
            value: "v".repeat(MAX_TAG_VALUE_CHARS + 1),
        },
    ]
}

/// One tag the surface takes, which has to read back.
struct Stored {
    case: &'static str,
    key: String,
    value: String,
}

/// The rows inside the published class and limits: every punctuation mark the class lists, a
/// separator inside the text, another script's letters, an empty value, and text exactly at
/// each limit.
fn stored_rows() -> Vec<Stored> {
    vec![
        Stored {
            // The recorded positive control: allowed punctuation inside the key.
            case: "a key built only from the allowed set",
            key: "good.key:1".to_string(),
            value: "x".to_string(),
        },
        Stored {
            case: "every punctuation mark the class lists",
            key: "a+b-c=d._e:/f@g".to_string(),
            value: "h+i-j=k._l:/m@n".to_string(),
        },
        Stored {
            // `\p{Z}` is the separators, so a space inside the text is in the class.
            case: "a separator inside the text",
            key: "cost center".to_string(),
            value: "unit 7".to_string(),
        },
        Stored {
            // `\p{L}` is the letters of EVERY script, not the Latin ones alone.
            case: "another script's letters",
            key: "\u{41A}\u{43B}\u{44E}\u{447}".to_string(),
            value: "\u{437}\u{43D}\u{430}\u{447}\u{435}\u{43D}\u{438}\u{435}".to_string(),
        },
        Stored {
            // `TagValueString` is `@length` 0..256, so a value of no characters is inside it.
            case: "an empty value",
            key: "Owner".to_string(),
            value: String::new(),
        },
        Stored {
            case: "a key at the published limit",
            key: "k".repeat(MAX_TAG_KEY_CHARS),
            value: "v".to_string(),
        },
        Stored {
            case: "a value at the published limit",
            key: "Retention".to_string(),
            value: "v".repeat(MAX_TAG_VALUE_CHARS),
        },
    ]
}

/// The port the served base names, which is the one a client dials.
fn served_port(base: &str) -> u16 {
    base.rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())
        .filter(|port| *port != 0)
        .unwrap_or_else(|| panic!("expected the served base to carry its port, got {base:?}"))
}

/// Amazon S3 beside S3 Control on one engine, SERVED on an ephemeral loopback socket; answers
/// the port a client dials.
async fn served_emulator() -> (u16, impl Sized) {
    let store = ObjectStore::start();
    let (base, served) = ::emulator_server::serve_on_ephemeral_port(store.router.clone()).await;
    (served_port(&base), served)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_prefixed_address_decides_every_tag_by_its_text_and_stores_the_ones_inside_it()
{
    let (port, _served) = served_emulator().await;
    let bare = format!("127.0.0.1:{port}");

    for address in addresses(port) {
        let at = address.case;
        create_bucket(at, port, &bare, &address.bucket).await;

        // The address answers a READ before anything is written there: a tag reported below
        // can only have come from a write between these two reads.
        let listed = list_tags(at, port, &address.authority, &address.bucket).await;
        assert_eq!(
            (listed.status, listed.tags()),
            (LIST_TAGS_STATUS, Vec::new()),
            "case {at:?}: ListTagsForResource must be served at {:?} and report no tag, got {} \
             with {}",
            address.authority,
            listed.status,
            listed.body
        );

        // Every tag outside the published class and limits is refused there, and writes
        // nothing — not the tag, and not a tag set for the bucket.
        for row in refused_rows() {
            let case = format!("{at}: {}", row.case);
            let answered = tag_resource(
                &case,
                port,
                &address.authority,
                &address.bucket,
                &row.key,
                &row.value,
            )
            .await;
            assert_invalid_tag(&case, &answered);
            assert_no_tags(&case, port, &address.authority, &bare, &address.bucket).await;
        }

        // Every tag inside them is taken there, and reads back through both APIs that hold a
        // bucket's one tag set.
        let mut expected: Vec<(String, String)> = Vec::new();
        for row in stored_rows() {
            let case = format!("{at}: {}", row.case);
            let answered = tag_resource(
                &case,
                port,
                &address.authority,
                &address.bucket,
                &row.key,
                &row.value,
            )
            .await;
            assert_eq!(
                answered.status, TAG_RESOURCE_STATUS,
                "case {case:?}: expected {TAG_RESOURCE_STATUS} from TagResource, got {} with {}",
                answered.status, answered.body
            );
            expected.push((row.key.clone(), row.value.clone()));
            expected.sort();
            let listed = list_tags(&case, port, &address.authority, &address.bucket).await;
            assert_eq!(
                (listed.status, listed.tags()),
                (LIST_TAGS_STATUS, expected.clone()),
                "case {case:?}: ListTagsForResource must report the stored set, got {} with {}",
                listed.status,
                listed.body
            );
        }
        let read = bucket_tagging(at, port, &bare, &address.bucket).await;
        assert_eq!(
            (read.status, read.tags()),
            (200, expected.clone()),
            "case {at:?}: Amazon S3 must report the same tag set S3 Control stored, got {} with \
             {}",
            read.status,
            read.body
        );

        // And a refused tag leaves the set the bucket already carries exactly as it was.
        let row = refused_rows()
            .into_iter()
            .next()
            .expect("the refused rows are not empty");
        let case = format!("{at}: {} on a bucket that already carries tags", row.case);
        let answered = tag_resource(
            &case,
            port,
            &address.authority,
            &address.bucket,
            &row.key,
            &row.value,
        )
        .await;
        assert_invalid_tag(&case, &answered);
        let listed = list_tags(&case, port, &address.authority, &address.bucket).await;
        assert_eq!(
            (listed.status, listed.tags()),
            (LIST_TAGS_STATUS, expected.clone()),
            "case {case:?}: the tag set must be unchanged, got {} with {}",
            listed.status,
            listed.body
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prefixed_address_naming_another_account_is_refused_there_and_writes_nothing() {
    // The host label is READ at the served address rather than dropped: the same two calls,
    // addressed in an account the caller holds no credentials for, are refused ahead of the
    // tag they carry — whether that tag is one the surface would take or not.
    let (port, _served) = served_emulator().await;
    let bare = format!("127.0.0.1:{port}");
    let bucket = "tagtext-foreign-account";
    create_bucket("another account's control plane", port, &bare, bucket).await;

    for (case, key, value) in [
        ("a tag the surface would take", "good.key:1", "x"),
        ("a tag outside the published class", "bad#key", "x"),
    ] {
        let authority = format!("{OTHER_ACCOUNT}.127.0.0.1:{port}");
        let answered = tag_resource(case, port, &authority, bucket, key, value).await;
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (FOREIGN_ACCOUNT_STATUS, FOREIGN_ACCOUNT_CODE),
            "case {case:?}: a request addressed in another account must be refused \
             {FOREIGN_ACCOUNT_STATUS} {FOREIGN_ACCOUNT_CODE}, got {} with {}",
            answered.status,
            answered.body
        );
    }
    assert_no_tags(
        "another account's control plane",
        port,
        &format!("{ACCOUNT}.127.0.0.1:{port}"),
        &bare,
        bucket,
    )
    .await;
}
