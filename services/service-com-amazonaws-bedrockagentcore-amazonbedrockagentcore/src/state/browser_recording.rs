// SPDX-License-Identifier: CC0-1.0

//! The RECORDING a browser session leaves behind, delivered into the Amazon S3 destination
//! the browser is configured with.
//!
//! A browser carries a recording configuration: "when enabled, browser sessions are recorded
//! and stored in the specified Amazon S3 location", whose `s3Location` is "the Amazon S3
//! location where browser recordings are stored" and whose `prefix` "is added to the object
//! keys to organize the data" (`smithy_query shape=RecordingConfig,S3Location` on the
//! AgentCore control plane's model). The browser itself is that plane's resource, so WHERE a
//! recording goes and WHICH role it goes under is read from the component that owns it
//! ([`control_plane::state::browser_recording_destination`]); what is recorded is this
//! plane's, because the session ran here.
//!
//! WHAT IS DELIVERED is the session this plane really held, and nothing beyond it. Two
//! objects stand under the session's own path below the configured prefix:
//!
//! * [`RECORDING_METADATA_OBJECT`], the session's own record — the browser it ran on, the
//!   instants it was started and terminated at, the time-to-live it ran under, the viewport
//!   it rendered, and the OS-level actions `InvokeBrowser` really performed on it
//!   ([`super::BrowserInputState`]);
//! * [`RECORDING_SCREEN_OBJECT`], the session's screen as the same renderer that serves a
//!   `screenshot` action encodes it ([`super::BrowserSessionRecord::screenshot_png`]) — the
//!   viewport at its own dimensions with the pointer where the session's last pointer action
//!   left it.
//!
//! Nothing here is synthesised to look like a capture AWS would make: this emulator
//! navigates no page, so the recording states what the session WAS, and a session that
//! performed nothing records that it performed nothing. AWS publishes no object layout for
//! these artifacts, so the two names above are this emulator's own; where they stand — under
//! the prefix the configuration names, keyed by the session — is the configuration's.
//!
//! WHETHER THE DELIVERY IS MADE is decided against the permissions in force on the browser's
//! execution role, "the IAM role that provides permissions for the browser to access Amazon
//! Web Services services" (`smithy_query operation=CreateBrowser` on that same model): the
//! role's own documents and the destination bucket's policy are weighed together by the
//! tree's ONE reading of an Amazon S3 call made under a caller-supplied role
//! ([`::service_common::s3_object_authorization`]), per object key the delivery writes. A
//! write those documents do not allow is NOT made, so a recording prefix outside the role's
//! write grant stays empty; one they allow is written, so the granted prefix holds the
//! session's objects.
//!
//! Only what was ANSWERED withholds a delivery. A browser created with no execution role, a
//! role this emulator's IAM holds nothing under, a bucket with no policy and an emulator
//! with no IAM to ask establish NOTHING, so the recording is delivered — such a role is
//! routinely provisioned out of band, and withholding on evidence this emulator does not
//! have would drop a recording AWS would store.
//!
//! The hop is the one in-process Amazon S3 client every emulated service writes an object
//! through ([`::service_common::s3_client`]): no socket is opened and no name is resolved.
//!
//! Nothing here holds a store guard: every question is awaited.

use std::time::SystemTime;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use super::BrowserSessionRecord;

/// Amazon S3's own write of one object, which is the call delivering a recording object
/// makes, and so the action each delivery is decided for.
const RECORDING_WRITE_ACTION: &str = "s3:PutObject";

/// The object a session recording's own record stands in, under the session's path.
pub const RECORDING_METADATA_OBJECT: &str = "metadata.json";

/// The object the session's rendered screen stands in, under the same path.
pub const RECORDING_SCREEN_OBJECT: &str = "screen.png";

/// The media type the record above is stored under, so a later read of the object reports
/// what this service wrote rather than the object store's own default.
const METADATA_MEDIA_TYPE: &str = "application/json";

/// The media type the screen is stored under — the one format
/// [`super::BrowserSurface::render_png`] encodes.
const SCREEN_MEDIA_TYPE: &str = "image/png";

/// The partition an Amazon S3 ARN of the destination carries when the browser's execution
/// role names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// One object of a session recording: where it stands under the session's path, what it
/// holds, and the media type it is stored under.
#[derive(Debug, Clone)]
pub struct RecordingObject {
    /// The object's own name under the session's path.
    pub name: &'static str,
    /// The bytes the delivery stores.
    pub body: Vec<u8>,
    /// The media type the object is stored under.
    pub media_type: &'static str,
}

/// What one terminated browser session is recorded AS: the session it belongs to, and the
/// objects that recording consists of.
#[derive(Debug, Clone)]
pub struct SessionRecording {
    /// The browser the session ran on, which is the browser whose configuration says where
    /// the recording goes.
    pub browser_identifier: String,
    /// The session the recording is of, which is the path its objects stand under.
    pub session_id: String,
    /// The objects the recording consists of.
    pub objects: Vec<RecordingObject>,
}

impl BrowserSessionRecord {
    /// This session as a RECORDING of it, terminated at `ended_at`.
    ///
    /// A pure reading of the stored session: it changes nothing a later caller sees, in this
    /// plane's store or anywhere else. The screen is encoded by the same renderer a
    /// `screenshot` action goes through, and is left out of the recording when the image
    /// could not be encoded at all — an object holding no image would claim a capture that
    /// does not exist.
    #[must_use]
    pub fn session_recording(&self, ended_at: SystemTime) -> SessionRecording {
        let mut objects = vec![RecordingObject {
            name: RECORDING_METADATA_OBJECT,
            body: self.recorded_metadata(ended_at).into_bytes(),
            media_type: METADATA_MEDIA_TYPE,
        }];
        if let Some(screen) = self.screenshot_png() {
            objects.push(RecordingObject {
                name: RECORDING_SCREEN_OBJECT,
                body: screen,
                media_type: SCREEN_MEDIA_TYPE,
            });
        }
        SessionRecording {
            browser_identifier: self.browser_identifier.clone(),
            session_id: self.session_id.clone(),
            objects,
        }
    }

    /// The session's own record, as the recording's metadata object holds it: every value
    /// read off the stored session, with the two instants in the same `date-time` spelling
    /// this service's own responses carry.
    fn recorded_metadata(&self, ended_at: SystemTime) -> String {
        ::serde_json::json!({
            "browserIdentifier": self.browser_identifier,
            "sessionId": self.session_id,
            "startedAt": instant(self.created_at),
            "endedAt": instant(ended_at),
            "sessionTimeoutSeconds": self.session_timeout_seconds,
            "viewPort": {
                "width": self.view_port.width,
                "height": self.view_port.height,
            },
            "actions": {
                "performed": self.input.actions_performed,
                "clicks": self.input.clicks,
                "keyPresses": self.input.key_presses,
                "typedCharacters": self.input.typed_characters,
                "scrollX": self.input.scroll_x,
                "scrollY": self.input.scroll_y,
            },
        })
        .to_string()
    }
}

/// An instant as the recording's own record spells it: the `date-time` form every timestamp
/// of this service travels in, so a reader of the object and a reader of the API see one
/// spelling.
fn instant(at: SystemTime) -> String {
    ::aws_smithy_types::DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// What a delivery of one session's recording achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingDelivery {
    /// The browser the session ran on records nothing: it enabled no recording, it named no
    /// destination, or the component that owns it no longer holds it.
    NotConfigured,
    /// The destination was written: `objects` of the recording stand under the session's
    /// path.
    Delivered { objects: usize },
    /// The write was permitted and the object store took none of it: there is no object
    /// storage to deliver into, or it answered something no object can be stored through. The
    /// recording is NOT in the bucket, which is why this is not a `Delivered` of nothing.
    Unstored,
    /// The permissions in force on the browser's execution role do not allow the write, so
    /// nothing was stored.
    Withheld,
}

/// Deliver the recording of the terminated session `session`, ended at `ended_at`, into the
/// destination the browser it ran on is configured with.
///
/// `engine` is the shared engine the component that OWNS browsers keeps its store in, and
/// `region` the Region the request was signed for — the Region of the object store this
/// delivery is made into.
///
/// The destination is read FIRST: a browser that records nothing has no recording to render,
/// so the session's screen is encoded only once there is somewhere to deliver it.
///
/// Call it with NO store guard held — it awaits.
pub async fn deliver_session_recording<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: &BrowserSessionRecord,
    ended_at: SystemTime,
) -> RecordingDelivery {
    let Some(destination) =
        control_plane::state::browser_recording_destination(engine, &session.browser_identifier)
    else {
        return RecordingDelivery::NotConfigured;
    };
    let recording = session.session_recording(ended_at);
    // The session's own path under the configured prefix, joined the one way this tree joins
    // a destination's path with what stands under it, so a prefix written with and without
    // the separator names the same place.
    let session_path = ::service_common::s3_access_check::check_object_key(
        &destination.prefix,
        &recording.session_id,
    );
    // Read ONCE for the whole delivery: the destination bucket's own policy is a property of
    // the bucket rather than of any one object.
    let bucket_policy = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &destination.bucket,
    )
    .await;
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let mut stored = 0usize;
    for object in &recording.objects {
        let key = ::service_common::s3_access_check::check_object_key(&session_path, object.name);
        if write_is_withheld(ctx, region, &destination, bucket_policy.as_deref(), &key).await {
            // The permissions in force do not allow this write, so it is not made: a
            // recording prefix outside the role's grant stays empty.
            ::tracing::debug!(
                bucket = ?destination.bucket,
                key = ?key,
                "the permissions in force on a browser's execution role do not allow this \
                 recording object to be delivered"
            );
            return RecordingDelivery::Withheld;
        }
        match client
            .put_object()
            .bucket(&destination.bucket)
            .key(&key)
            .content_type(object.media_type)
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                object.body.clone(),
            ))
            .send()
            .await
        {
            Ok(_) => stored = stored.saturating_add(1),
            Err(failure) => {
                // An emulator with no object store to deliver into is worth noticing: the
                // caller's own values are rendered in their escaped `Debug` form, so a
                // bucket name carrying a newline cannot forge a log line.
                ::tracing::warn!(
                    bucket = ?destination.bucket,
                    key = ?key,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                    "this emulator's Amazon S3 did not take a browser session recording object"
                );
            }
        }
    }
    if stored == 0 {
        // The write was permitted and nothing of it landed, so the recording is not in the
        // bucket: a delivery of no objects is not a delivery.
        return RecordingDelivery::Unstored;
    }
    RecordingDelivery::Delivered { objects: stored }
}

/// Whether the permissions in force WITHHOLD the write of the object `key`.
///
/// The question is the tree's one reading of an Amazon S3 call made under a caller-supplied
/// role: the role's own documents are decided by the service that HOLDS them and the
/// bucket's policy by that crate's one evaluation of a policy document, weighed together the
/// way IAM weighs them within one account. A browser with no execution role names no
/// principal for the call to be decided for, so nothing is established and the write stands.
async fn write_is_withheld(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &control_plane::state::BrowserRecordingDestination,
    bucket_policy: Option<&str>,
    key: &str,
) -> bool {
    let Some(role_arn) = destination.execution_role_arn.as_deref() else {
        return false;
    };
    let resource = object_arn(role_arn, &destination.bucket, key);
    ::service_common::s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        role_arn,
        // The spelling a bucket policy written to open a bucket to the SERVICE names the
        // writer by, beside the role's own ARN.
        &[control_plane::state::SERVICE_PRINCIPAL.to_string()],
        bucket_policy,
        RECORDING_WRITE_ACTION,
        &resource,
    )
    .await
    .is_some_and(|said| said != ::service_common::iam_authorization::Decision::Allowed)
}

/// The ARN of the object a delivery writes, in the partition the browser's execution role
/// carries — the resource a statement about this write names.
fn object_arn(role_arn: &str, bucket: &str, key: &str) -> String {
    let partition = ::service_common::arn::parse(role_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}/{key}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// RULE: the object a delivery writes is named in the partition the browser's execution
    /// role carries, under the bucket and the key the delivery addresses.
    ///
    /// The rows span the partition the role names, the form of the key, and a value that is
    /// no ARN at all.
    #[test]
    fn a_delivered_objects_arn_is_the_bucket_and_key_in_the_roles_partition() {
        for (role_arn, bucket, key, expected) in [
            (
                "arn:aws:iam::000000000000:role/BrowserRole",
                "recordings",
                "granted/session-1/metadata.json",
                "arn:aws:s3:::recordings/granted/session-1/metadata.json",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/BrowserRole",
                "recordings",
                "session-1/screen.png",
                "arn:aws-us-gov:s3:::recordings/session-1/screen.png",
            ),
            (
                "not-an-arn",
                "recordings",
                "granted/session-1/metadata.json",
                "arn:aws:s3:::recordings/granted/session-1/metadata.json",
            ),
        ] {
            let built = object_arn(role_arn, bucket, key);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{key:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// RULE: a recording states what the session WAS — the browser it ran on, both instants,
    /// the time-to-live and viewport it ran under, and the actions really performed on it —
    /// and carries the session's screen as a real PNG.
    ///
    /// The rows differ along what the rule generalises over: how much work the session did
    /// before it ended (none at all, and a session that was clicked and typed into).
    #[test]
    fn a_recording_states_the_session_it_is_of() {
        let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        let ended = started + Duration::from_secs(42);
        // (case, how many clicks the session took, how many characters were typed into it)
        let rows: [(&str, i32, usize); 2] =
            [("a session that did nothing", 0, 0), ("a worked session", 3, 7)];
        for (case, clicks, typed) in rows {
            let mut session = session_at(started);
            if clicks > 0 {
                session.deliver_click(10, 20, Some("LEFT"), Some(clicks), started);
            }
            if typed > 0 {
                session.deliver_typed_text(&"x".repeat(typed), started);
            }

            let recording = session.session_recording(ended);
            assert_eq!(
                recording.session_id, session.session_id,
                "case {case:?}: the recording must be of the session it was taken from, got \
                 {:?}",
                recording.session_id
            );
            let names: Vec<&str> = recording.objects.iter().map(|object| object.name).collect();
            assert_eq!(
                names,
                vec![RECORDING_METADATA_OBJECT, RECORDING_SCREEN_OBJECT],
                "case {case:?}: expected both recording objects, got {names:?}"
            );
            let metadata: ::serde_json::Value = ::serde_json::from_slice(&recording.objects[0].body)
                .expect("the recording's record is JSON");
            assert_eq!(
                metadata["startedAt"].as_str(),
                Some("2026-01-01T00:00:00Z"),
                "case {case:?}: expected the instant the session was started at, got {metadata}"
            );
            assert_eq!(
                metadata["endedAt"].as_str(),
                Some("2026-01-01T00:00:42Z"),
                "case {case:?}: expected the instant the session ended at, got {metadata}"
            );
            assert_eq!(
                metadata["actions"]["clicks"].as_u64(),
                Some(u64::try_from(clicks).expect("a click count is positive")),
                "case {case:?}: the record must state the clicks really delivered, got \
                 {metadata}"
            );
            assert_eq!(
                metadata["actions"]["typedCharacters"].as_u64(),
                Some(u64::try_from(typed).expect("a character count is positive")),
                "case {case:?}: the record must state the characters really typed, got \
                 {metadata}"
            );
            // The screen is a real PNG: its signature is the format's own eight bytes.
            assert_eq!(
                recording.objects[1].body.get(..8),
                Some(b"\x89PNG\r\n\x1a\n".as_slice()),
                "case {case:?}: the session's screen must be a PNG image"
            );
        }
    }

    /// One started session, for the rows above.
    fn session_at(created_at: SystemTime) -> BrowserSessionRecord {
        let input = crate::ops::types::StartBrowserSessionInput {
            browser_identifier: "recorded_browser-0123456789".to_string(),
            session_timeout_seconds: crate::state::MODELLED_SESSION_TIMEOUT_DEFAULT,
            ..crate::ops::types::StartBrowserSessionInput::default()
        };
        BrowserSessionRecord::started(1, created_at, &input, "example.test", &[])
    }
}
