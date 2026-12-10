// SPDX-License-Identifier: CC0-1.0

//! The ONE harness the suites that drive the emulator a customer STARTS share: the built
//! binary, started on a free port in a home folder of its own, with the files it publishes
//! read back the way a client reads them.
//!
//! Every suite that exercises the STARTED emulator — rather than the in-process router — needs
//! the same four things: the binary spawned with a home of its own and its log captured, the
//! folder it publishes its port, its certificate and its credentials in, an HTTP client that
//! trusts that certificate, and a SigV4 signature over each request with the credentials it
//! published. Those are here ONCE, so a suite carries only the calls and assertions that are
//! its own: a copy of this harness per suite is the same code compiled into the one test
//! binary of this crate as many times as there are suites, which is what the binary's size
//! budget is spent on.
//!
//! A suite keeps its own call shape — which signing name and Region it signs for, which
//! headers and body form its service's protocol takes — as a local trait implemented for
//! [`Started`] over the accessors below, so its call sites read exactly as they did when the
//! harness was its own.
//!
//! It starts a process, writes under the system's temporary folder and talks to that process
//! over the loopback address only; the folder is removed when the [`Started`] is dropped,
//! however the test ended.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long a suite waits for the emulator it started to publish its files. Generous: what is
/// asserted is that the files appear at all, never how fast the host runs.
pub(crate) const STARTUP_DEADLINE: Duration = Duration::from_secs(120);

/// How long the client this harness builds waits for one answer, for the same reason.
pub(crate) const CALL_DEADLINE: Duration = Duration::from_secs(120);

/// How often the harness looks again for what it is waiting for.
pub(crate) const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// Seconds of idleness after which an emulator a suite started stops on its own, so a killed
/// test leaves no process behind.
const ORPHAN_IDLE_TIMEOUT_SECS: &str = "300";

/// A running emulator, killed and its home folder removed once dropped, however a test ends.
pub(crate) struct Started {
    child: Child,
    home: PathBuf,
    folder: PathBuf,
    port: u16,
    client: reqwest::blocking::Client,
    key: String,
    secret: String,
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Started {
    /// Start the built binary on a free port in a home folder of its own, named after
    /// `home_name`, and wait until it has published the files a client reads its port, its
    /// certificate and its credentials from.
    pub(crate) fn start(home_name: &str) -> Self {
        let home = new_home(home_name);
        let log = std::fs::File::create(home.join("emulator.log")).expect("create the log file");
        let mut command = Command::new(emulator_binary());
        command.env_clear().env("HOME", &home);
        command.envs(std::env::var_os("PATH").map(|path| ("PATH", path)));
        command.env("EMULATOR_TELEMETRY", "off");
        command.args(["-p", "0", "--idle-timeout", ORPHAN_IDLE_TIMEOUT_SECS]);
        command.stdin(Stdio::null());
        command.stderr(log.try_clone().expect("duplicate the log file"));
        let child = command.stdout(log).spawn().expect("start the emulator binary");
        let mut started = Self {
            child,
            home,
            folder: PathBuf::new(),
            port: 0,
            client: reqwest::blocking::Client::new(),
            key: String::new(),
            secret: String::new(),
        };
        let giving_up_at = Instant::now() + STARTUP_DEADLINE;
        let folder = loop {
            if let Some(status) = started.child.try_wait().expect("read the emulator's state") {
                panic!(
                    "the emulator exited with {status}; its log:\n{}",
                    started.log()
                );
            }
            if let Some(folder) = folder_publishing_config(&started.home, 4) {
                break folder;
            }
            assert!(
                Instant::now() < giving_up_at,
                "the emulator published no files inside {STARTUP_DEADLINE:?}; its log:\n{}",
                started.log()
            );
            std::thread::sleep(LOOK_INTERVAL);
        };
        started.port = folder
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.parse().ok())
            .unwrap_or_else(|| panic!("{folder:?} names no port"));
        started.folder = folder;
        let credentials = std::fs::read_to_string(started.file("emulator_credentials"))
            .expect("read the published credentials");
        started.key = profile_value(&credentials, "aws_access_key_id")
            .expect("the published access key id");
        started.secret = profile_value(&credentials, "aws_secret_access_key")
            .expect("the published secret");
        started.client = trusting_client(&started.file("ca.pem"));
        started
    }

    /// One file of the folder the emulator publishes, by name.
    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Everything the emulator has written to its own log, which is where work it could not
    /// do says so.
    pub(crate) fn log(&self) -> String {
        std::fs::read_to_string(self.home.join("emulator.log")).unwrap_or_default()
    }

    /// The loopback port its front door is listening on.
    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// The client that trusts the certificate it published.
    pub(crate) fn client(&self) -> &reqwest::blocking::Client {
        &self.client
    }

    /// The access key id it published, for a suite that signs a request itself rather than
    /// through [`Self::signed`].
    #[allow(dead_code)]
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// The secret it published, for the same reason. Never written to a file or a log by this
    /// harness.
    #[allow(dead_code)]
    pub(crate) fn secret(&self) -> &str {
        &self.secret
    }

    /// Sign `request` with the published credentials, for `signing_name` in `region` — the
    /// signature an SDK puts on the same call, which the emulator's front door verifies.
    pub(crate) fn signed(
        &self,
        mut request: http::Request<Vec<u8>>,
        signing_name: &str,
        region: &str,
    ) -> http::Request<Vec<u8>> {
        use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
        use aws_sigv4::sign::v4::SigningParams;

        let identity = aws_credential_types::Credentials::new(
            &self.key,
            &self.secret,
            None,
            None,
            "the published key pair",
        )
        .into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(region)
            .name(signing_name)
            .time(std::time::SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("signing parameters")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }
}

/// The emulator binary this test target builds, which is what a suite starts.
fn emulator_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aws-emulator"))
}

/// A fresh, owner-only home folder for one started emulator, named after `home_name` and the
/// process that started it, so two suites running at once never share one.
fn new_home(home_name: &str) -> PathBuf {
    static STARTS: AtomicU32 = AtomicU32::new(0);
    let name = format!("{home_name}-{}", std::process::id());
    let home = std::env::temp_dir().join(format!(
        "{name}-{}",
        STARTS.fetch_add(1, Ordering::Relaxed)
    ));
    let mut owner_only = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut owner_only, 0o700);
    owner_only
        .create(&home)
        .map(|()| home)
        .expect("create the emulator's home folder")
}

/// One value of the credentials profile the emulator publishes, by name.
fn profile_value(text: &str, name: &str) -> Option<String> {
    let mut pairs = text.lines().filter_map(|line| line.split_once('='));
    let (_, value) = pairs.find(|(key, _)| key.trim() == name)?;
    Some(value.trim().to_string())
}

/// A blocking client that trusts the certificate the emulator published, and nothing else.
fn trusting_client(ca_pem: &Path) -> reqwest::blocking::Client {
    use rustls::pki_types::pem::PemObject;

    let mut roots = rustls::RootCertStore::empty();
    let certificate =
        rustls::pki_types::CertificateDer::from_pem_file(ca_pem).expect("read the certificate");
    roots.add(certificate).expect("trust the certificate");
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(rustls::ALL_VERSIONS)
        .expect("a TLS configuration");
    let tls = builder.with_root_certificates(roots).with_no_client_auth();
    reqwest::blocking::Client::builder()
        .use_preconfigured_tls(tls)
        .timeout(CALL_DEADLINE)
        .build()
        .expect("build the client")
}

/// The folder under `folder` that holds the `config` file the emulator publishes once it is
/// serving — the folder named after the port it is listening on.
fn folder_publishing_config(folder: &Path, depth_left: usize) -> Option<PathBuf> {
    let config = folder.join("config");
    let is_file = std::fs::symlink_metadata(&config).is_ok_and(|file| file.is_file());
    if is_file && std::fs::read_to_string(config).is_ok_and(|text| text.ends_with('\n')) {
        return Some(folder.to_path_buf());
    }
    let entries = std::fs::read_dir(folder).ok().filter(|_| depth_left > 0)?;
    let is_folder = |entry: &std::fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_dir());
    let mut folders = entries.flatten().filter(is_folder);
    folders.find_map(|entry| folder_publishing_config(&entry.path(), depth_left - 1))
}
