// SPDX-License-Identifier: CC0-1.0

//! Reading a file out of a branch of a connected repository, end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol, the boundary constraint
//! validation and the handler all run — and asserts the response BODY, not just the status.
//!
//! The rules under test:
//!
//! * a read of a file on a branch of a repository the named Git provider account is
//!   connected to serves THAT file: the bytes the branch holds at the path, git's own
//!   object name for those bytes as the `Sha`, their count as the `Size`, and the path the
//!   request addressed — and reading it again leaves the next caller seeing the same thing;
//! * `Sha` is a content address, so it changes when, and only when, the file's contents
//!   change;
//! * a provider and owner pair this account holds no connection to is the modelled
//!   `GitConnectionDisconnectedException` (HTTP 409), which is what an account that has
//!   authorized no Git provider sees;
//! * a repository, branch or path the connection does not hold, and a file past the 1 MiB a
//!   read serves, are refused with `ValidationException` (HTTP 400) naming what was asked
//!   for.
//!
//! The rows differ along everything the rules generalise over: the provider (`GITHUB` and
//! `GITLAB`), the owner, the depth of the repository path (`my-org/my-app` and a GitLab
//! subgroup path), the branch name, the depth of the file path, and the contents (empty,
//! text, every byte value, and a file exactly at the size bound).
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="GetFile",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the `GET /git-connections/file` route, its five required query parameters and the
//!   four members of its response.
//! * The expected `Sha` values are git's own object names, as `git hash-object` reports
//!   them for those contents.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::state::{
    ComAmazonawsAmplifygen3OmegaState, GitConnection, GitRepository, MAX_FILE_BYTES,
};
use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The region every request below signs for.
pub(crate) const REGION: &str = "us-east-1";

/// `GitProvider`'s two values (`smithy_query shape=GitProvider`).
pub(crate) const GITHUB: &str = "GITHUB";
pub(crate) const GITLAB: &str = "GITLAB";

/// This service over one shared engine, with the engine kept so a suite can seed the store
/// the handlers read.
pub(crate) struct Emulator {
    pub(crate) router: MultiServiceRouter,
    pub(crate) engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These requests carry an unverifiable placeholder signature: this suite tests the
        // operations, not SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Store `files` on `branch` of `repository_path`, in the account `owner` is connected
    /// to at `provider` — the state the Git authorization flow leaves behind and the read
    /// operations answer from.
    pub(crate) fn connect(
        &self,
        provider: &str,
        owner: &str,
        repository_path: &str,
        branch: &str,
        files: &[(&str, Vec<u8>)],
    ) {
        let state = self.engine.state::<ComAmazonawsAmplifygen3OmegaState>();
        let mut store = state.lock();
        let connection = store
            .git_connections
            .entry((provider.to_string(), owner.to_string()))
            .or_insert_with(|| GitConnection::new(provider, owner));
        let repository = connection
            .repositories
            .entry(repository_path.to_string())
            .or_insert_with(|| GitRepository::new(repository_path));
        let stored = repository
            .branches
            .entry(branch.to_string())
            .or_default();
        for (path, contents) in files {
            stored.files.insert((*path).to_string(), contents.clone());
        }
    }

    /// One `GetFile` call: `GET /git-connections/file` with the parameters it binds to the
    /// query string, each percent-encoded as an SDK sends it.
    pub(crate) async fn get_file(&self, request: &FileRequest<'_>) -> Reply {
        let mut query: Vec<String> = Vec::new();
        for (name, value) in [
            ("provider", request.provider),
            ("owner", request.owner),
            ("repositoryPath", request.repository_path),
            ("filePath", request.file_path),
            ("branch", request.branch),
        ] {
            query.push(format!("{name}={}", percent_encoded(value)));
        }
        if let Some(repository_name) = request.repository_name {
            query.push(format!(
                "repositoryName={}",
                percent_encoded(repository_name)
            ));
        }
        self.send("GET", &format!("/git-connections/file?{}", query.join("&")))
            .await
    }

    /// Send one request through the router, exactly as the server front door does.
    pub(crate) async fn send(&self, method: &str, path: &str) -> Reply {
        self.send_with(method, path, None).await
    }

    /// Send one request carrying `body` as its JSON payload — the same front door walk as
    /// [`Self::send`], for the operations that take one. Written once here so every suite of
    /// this crate drives the wire the same way.
    pub(crate) async fn send_with(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Reply {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("amplifygen3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            );
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("a well-formed request"))
            .await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw)
                .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&raw) }))
        };
        Reply {
            status,
            error_code,
            body,
        }
    }
}

/// The parameters one `GetFile` call carries.
pub(crate) struct FileRequest<'a> {
    pub(crate) provider: &'a str,
    pub(crate) owner: &'a str,
    pub(crate) repository_path: &'a str,
    pub(crate) branch: &'a str,
    pub(crate) file_path: &'a str,
    /// "The name of the repository, which is the last segment of RepositoryPath" — the one
    /// optional parameter of the route.
    pub(crate) repository_name: Option<&'a str>,
}

impl<'a> FileRequest<'a> {
    /// A read of `file_path` on `branch` of `repository_path`, in `owner`'s account at
    /// `provider`, naming no `RepositoryName`.
    pub(crate) fn new(
        provider: &'a str,
        owner: &'a str,
        repository_path: &'a str,
        branch: &'a str,
        file_path: &'a str,
    ) -> Self {
        Self {
            provider,
            owner,
            repository_path,
            branch,
            file_path,
            repository_name: None,
        }
    }
}

/// What a dispatched request answered.
#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) status: u16,
    /// The restJson1 error shape name, from `x-amzn-errortype`; empty on success.
    pub(crate) error_code: String,
    pub(crate) body: Value,
}

impl Reply {
    /// The response body, asserting the call succeeded.
    pub(crate) fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
            self.status, self.error_code, self.body
        );
        &self.body
    }

    /// The refusal's `message` member.
    pub(crate) fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Assert the call was refused with `status` and `code`, and hand back its message.
    pub(crate) fn refused(&self, case: &str, status: u16, code: &str) -> String {
        assert_eq!(
            (self.status, self.error_code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {} {:?} {:?}",
            self.status,
            self.error_code,
            self.body
        );
        self.message()
    }
}

/// `value` as a query-string parameter carries it: RFC 3986 percent-encoding over
/// everything but the unreserved set, which is what an AWS SDK applies to a `@httpQuery`
/// member. The encoder is `percent_encoding`'s, not one written here.
pub(crate) fn percent_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The string at `member` of a response body.
fn string_at(case: &str, payload: &Value, member: &str) -> String {
    payload
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {member} in {payload}"))
        .to_string()
}

/// The bytes the wire carried in a `Blob` member, which restJson1 encodes as base64.
fn blob_at(case: &str, payload: &Value, member: &str) -> Vec<u8> {
    ::aws_smithy_types::base64::decode(string_at(case, payload, member))
        .unwrap_or_else(|_| panic!("case {case:?}: expected base64 at {member} in {payload}"))
}

/// One file read: what was stored, and what the read must report for it.
struct ServedFile {
    case: &'static str,
    provider: &'static str,
    owner: &'static str,
    repository_path: &'static str,
    branch: &'static str,
    file_path: &'static str,
    contents: Vec<u8>,
    /// Git's own object name for those contents, where it is a published one.
    expected_sha: Option<&'static str>,
}

/// The table every served case below is driven from.
fn served_files() -> Vec<ServedFile> {
    vec![
        ServedFile {
            case: "a GitHub repository's package.json",
            provider: GITHUB,
            owner: "an-org",
            repository_path: "an-org/an-app",
            branch: "main",
            file_path: "package.json",
            contents: b"{\n  \"name\": \"an-app\"\n}\n".to_vec(),
            expected_sha: None,
        },
        ServedFile {
            case: "a file nested under a GitLab subgroup path",
            provider: GITLAB,
            owner: "a-user",
            repository_path: "a-group/a-subgroup/an-app",
            branch: "release-2026",
            file_path: "src/app/index.ts",
            contents: b"export const page = () => null;\n".to_vec(),
            expected_sha: None,
        },
        ServedFile {
            case: "an empty file",
            provider: GITHUB,
            owner: "an-org",
            repository_path: "an-org/an-app",
            branch: "main",
            file_path: ".nojekyll",
            contents: Vec::new(),
            // `git hash-object` of empty contents.
            expected_sha: Some("e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
        },
        ServedFile {
            case: "a one-line text file",
            provider: GITHUB,
            owner: "an-org",
            repository_path: "an-org/an-app",
            branch: "a-feature-branch",
            file_path: "greeting.txt",
            contents: b"hello\n".to_vec(),
            // `git hash-object` of "hello\n".
            expected_sha: Some("ce013625030ba8dba906f756967f9e9ca394464a"),
        },
        ServedFile {
            case: "a file holding every byte value",
            provider: GITHUB,
            owner: "an-org",
            repository_path: "an-org/an-app",
            branch: "main",
            file_path: "assets/all-bytes.bin",
            contents: (0..=255u8).collect(),
            expected_sha: None,
        },
        ServedFile {
            case: "a file exactly at the size a read serves",
            provider: GITHUB,
            owner: "an-org",
            repository_path: "an-org/an-app",
            branch: "main",
            file_path: "assets/at-the-bound.bin",
            contents: vec![b'a'; MAX_FILE_BYTES],
            expected_sha: None,
        },
    ]
}

/// RULE: a read of a file on a branch of a connected repository reports the bytes that
/// branch holds at that path, git's object name for them, their count, and the path asked
/// for.
#[tokio::test]
async fn a_file_is_served_from_the_branch_it_is_stored_on() {
    let emulator = Emulator::new();
    for file in served_files() {
        emulator.connect(
            file.provider,
            file.owner,
            file.repository_path,
            file.branch,
            &[(file.file_path, file.contents.clone())],
        );
    }

    for file in served_files() {
        let case = file.case;
        let reply = emulator
            .get_file(&FileRequest::new(
                file.provider,
                file.owner,
                file.repository_path,
                file.branch,
                file.file_path,
            ))
            .await;
        let body = reply.ok(case);

        let served = blob_at(case, body, "Content");
        assert_eq!(
            served,
            file.contents,
            "case {case:?}: expected the {} bytes stored on the branch, got {} bytes",
            file.contents.len(),
            served.len()
        );
        assert_eq!(
            string_at(case, body, "FilePath"),
            file.file_path,
            "case {case:?}: expected the path the request addressed, got {body}"
        );
        let size = body
            .get("Size")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: expected a size in {body}"));
        assert_eq!(
            size,
            i64::try_from(file.contents.len()).expect("the stored size fits a Long"),
            "case {case:?}: expected the stored file's byte count, got {size}"
        );
        let sha = string_at(case, body, "Sha");
        assert!(
            sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "case {case:?}: expected a git object name (40 hexadecimal characters), got {sha:?}"
        );
        if let Some(expected) = file.expected_sha {
            assert_eq!(
                sha, expected,
                "case {case:?}: expected git's object name {expected}, got {sha}"
            );
        }
    }
}

/// RULE: a read changes nothing a later caller sees, and `Sha` is a content address — equal
/// contents have equal ids, and contents that differ anywhere do not.
#[tokio::test]
async fn a_read_reports_the_same_file_until_its_contents_change() {
    let emulator = Emulator::new();
    let repository = "an-org/an-app";
    emulator.connect(
        GITHUB,
        "an-org",
        repository,
        "main",
        &[
            ("amplify.yml", b"version: 1\n".to_vec()),
            ("copy-of-amplify.yml", b"version: 1\n".to_vec()),
        ],
    );
    let read = || async {
        emulator
            .get_file(&FileRequest::new(
                GITHUB,
                "an-org",
                repository,
                "main",
                "amplify.yml",
            ))
            .await
    };

    let first = read().await;
    let first_sha = string_at("the first read", first.ok("the first read"), "Sha");
    let second = read().await;
    let second_sha = string_at("the second read", second.ok("the second read"), "Sha");
    assert_eq!(
        first_sha, second_sha,
        "case \"two reads of one file\": expected the same object name, got {first_sha} then \
         {second_sha}"
    );

    let copy = emulator
        .get_file(&FileRequest::new(
            GITHUB,
            "an-org",
            repository,
            "main",
            "copy-of-amplify.yml",
        ))
        .await;
    let copy_sha = string_at("a copy of the same contents", copy.ok("a copy"), "Sha");
    assert_eq!(
        copy_sha, first_sha,
        "case \"a second file with the same contents\": expected the same object name, got \
         {copy_sha} and {first_sha}"
    );

    // The contents change on the branch; the id the read reports changes with them.
    emulator.connect(
        GITHUB,
        "an-org",
        repository,
        "main",
        &[("amplify.yml", b"version: 2\n".to_vec())],
    );
    let changed = read().await;
    let changed_sha = string_at("the changed file", changed.ok("the changed file"), "Sha");
    assert_ne!(
        changed_sha, first_sha,
        "case \"the file's contents changed\": expected a different object name, got \
         {changed_sha} twice"
    );
}

/// RULE: a provider and owner pair this account holds no connection to is refused with the
/// modelled `GitConnectionDisconnectedException` (HTTP 409) — never served, and never
/// reported as unimplemented.
///
/// The sentence is the one AWS words for that state, naming the provider as it spells it in
/// prose ("Supported providers are GitHub and GitLab", `smithy_query shape=GitProvider`).
#[tokio::test]
async fn a_read_without_a_connection_to_the_account_is_refused() {
    let emulator = Emulator::new();
    // One connection exists: GitHub's `an-org`. Every row below names another pair.
    emulator.connect(
        GITHUB,
        "an-org",
        "an-org/an-app",
        "main",
        &[("package.json", b"{}\n".to_vec())],
    );

    for (case, provider, owner, provider_in_prose) in [
        (
            "no connection at all to that owner",
            GITHUB,
            "another-org",
            "GitHub",
        ),
        ("the same owner at the other provider", GITLAB, "an-org", "GitLab"),
        ("an owner that differs only in case", GITHUB, "An-Org", "GitHub"),
    ] {
        let reply = emulator
            .get_file(&FileRequest::new(
                provider,
                owner,
                "an-org/an-app",
                "main",
                "package.json",
            ))
            .await;
        let message = reply.refused(case, 409, "GitConnectionDisconnectedException");
        let expected = format!(
            "The connection to your {provider_in_prose} account is disconnected or the token \
             has been revoked. Reconnect your {provider_in_prose} account and try again."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a repository, a branch or a path the connection does not hold, and a file past the
/// 1 MiB a read serves, are refused with `ValidationException` (HTTP 400) naming what was
/// asked for.
#[tokio::test]
async fn a_read_of_something_the_connection_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    emulator.connect(
        GITHUB,
        "an-org",
        "an-org/an-app",
        "main",
        &[
            ("package.json", b"{}\n".to_vec()),
            ("assets/too-large.bin", vec![b'a'; MAX_FILE_BYTES + 1]),
        ],
    );

    for (case, repository_path, branch, file_path, expected_in_message) in [
        (
            "a repository the account does not expose",
            "an-org/another-app",
            "main",
            "package.json",
            "an-org/another-app",
        ),
        (
            "a branch the repository does not have",
            "an-org/an-app",
            "no-such-branch",
            "package.json",
            "no-such-branch",
        ),
        (
            "a path the branch holds no file at",
            "an-org/an-app",
            "main",
            "src/missing.ts",
            "src/missing.ts",
        ),
        (
            "a file past the size a read serves",
            "an-org/an-app",
            "main",
            "assets/too-large.bin",
            "assets/too-large.bin",
        ),
    ] {
        let reply = emulator
            .get_file(&FileRequest::new(
                GITHUB,
                "an-org",
                repository_path,
                branch,
                file_path,
            ))
            .await;
        let message = reply.refused(case, 400, "ValidationException");
        assert!(
            message.contains(expected_in_message),
            "case {case:?}: expected a message naming {expected_in_message:?}, got {message:?}"
        );
    }
}

/// RULE: `RepositoryName` is the last segment of `RepositoryPath`, so a read that names it
/// is answered exactly as the same read without it — the path is what addresses the
/// repository.
#[tokio::test]
async fn naming_the_repository_name_beside_its_path_changes_nothing() {
    let emulator = Emulator::new();
    emulator.connect(
        GITLAB,
        "a-user",
        "a-group/a-subgroup/an-app",
        "main",
        &[("README.md", b"# an-app\n".to_vec())],
    );

    let mut request = FileRequest::new(
        GITLAB,
        "a-user",
        "a-group/a-subgroup/an-app",
        "main",
        "README.md",
    );
    let without = emulator.get_file(&request).await;
    let without_body = without.ok("without a repository name").clone();
    request.repository_name = Some("an-app");
    let with = emulator.get_file(&request).await;
    let with_body = with.ok("with the repository name").clone();
    assert_eq!(
        with_body, without_body,
        "case \"the repository name supplied\": expected the same response as without it"
    );
}
