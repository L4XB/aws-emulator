// SPDX-License-Identifier: CC0-1.0

//! The authentication profiles an account holds: how many of them this store
//! keeps, the sentences their refusals are worded with, and the one validator
//! that decides whether a profile map is content this service can store.

/// How many authentication profiles the store holds before
/// `CreateAuthenticationProfile` refuses with the modelled
/// `AuthenticationProfileQuotaExceededFault`.
///
/// The same reasoning as [`EVENT_SUBSCRIPTION_QUOTA`]: the emulator's own bound
/// on
/// [`ComAmazonawsRedshiftRedshiftserviceversion20121201State::authentication_profiles`],
/// not a claim about an account's published limit — the modelled doc
/// (`smithy_query(query="doc", shape="CreateAuthenticationProfileMessage",
/// member="AuthenticationProfileContent")`) says the allowance "is determined by
/// a quota for your account", so there is no published number to enforce. A
/// profile's identity is the name its create gives it, and names are unlimited
/// in number, so this bound is what stops the collection growing without end; it
/// is set far above any workflow an emulator serves, and every record it holds is
/// released by `DeleteAuthenticationProfile`.
pub const AUTHENTICATION_PROFILE_QUOTA: usize = 10_000;

/// Which sentence an `AuthenticationProfileNotFoundFault` is worded with.
///
/// The same split as [`SnapshotCopyGrantNotFoundWording`]: the fault's status
/// (404) and awsQuery code (`AuthenticationProfileNotFoundFault`) are what the
/// model fixes, while the fixed text is an attribute of the OPERATION. Neither
/// sentence has a variable part — neither names the profile the request asked
/// about — and both tell the caller what to check instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticationProfileNotFoundWording {
    /// `The authentication profile does not exist. Check the name and try the
    /// operation again.` — what the operations whose TARGET is the profile
    /// answer: `DeleteAuthenticationProfile` and `ModifyAuthenticationProfile`.
    CheckTheName,
    /// `The authentication profile does not exist. Check the name of the
    /// authentication profile and try the operation again.` — what the READ,
    /// `DescribeAuthenticationProfiles`, answers: the sentence names WHICH name
    /// to check, because a read may be asked about a profile the caller never
    /// held.
    CheckTheProfileName,
}

/// The `AuthenticationProfileNotFoundFault` message `wording` words.
pub fn authentication_profile_not_found_message(
    wording: AuthenticationProfileNotFoundWording,
) -> &'static str {
    match wording {
        AuthenticationProfileNotFoundWording::CheckTheName => {
            "The authentication profile does not exist. Check the name and try the operation again."
        }
        AuthenticationProfileNotFoundWording::CheckTheProfileName => {
            "The authentication profile does not exist. \
             Check the name of the authentication profile and try the operation again."
        }
    }
}

/// Why a create under a name the account already holds a profile under is
/// refused, naming that profile.
///
/// The NAME is what an account's authentication profiles are unique on, so the
/// refusal names it: the caller has to pick another one.
pub fn authentication_profile_exists_message(name: &str) -> String {
    format!("Authentication profile already exists: {name}")
}

/// Why a write carrying a profile map this service cannot read is refused: the
/// document the request carried is not one profile map — a JSON object of
/// settings — so there is nothing to store under the profile.
///
/// Source: `smithy_query(query="doc", shape="CreateAuthenticationProfileMessage",
/// member="AuthenticationProfileContent")` — "The content of the authentication
/// profile in JSON format." The sentence has no variable part: it describes the
/// FORM a profile map must carry and how to supply it, not the content the
/// request sent.
pub const AUTHENTICATION_PROFILE_MAP_NOT_JSON: &str = "The profile map file doesn't contain valid content in JSON format. \
Edit the map file to add valid content in JSON format or specify another map file that contains valid content in JSON format. \
You can include a path to the file. Instead of a file, you can specify a JSON string.";

/// How long one authentication profile's content may be, in characters, before a
/// write refuses it with the modelled
/// `AuthenticationProfileQuotaExceededFault`.
///
/// The emulator's own bound, for the same reason as
/// [`AUTHENTICATION_PROFILE_QUOTA`] and set against the one JSON configuration
/// document this service does publish a maximum for: a workload management
/// configuration's 8000 characters (see [`parameter_value_max_len`]). The
/// modelled doc (`smithy_query(query="doc",
/// shape="CreateAuthenticationProfileMessage",
/// member="AuthenticationProfileContent")`) says the maximum length of the JSON
/// string "is determined by a quota for your account", so there is no published
/// number to enforce — and the content is held in the store for as long as the
/// profile is, so without a bound one request could size the store.
pub const MAX_AUTHENTICATION_PROFILE_CONTENT_LEN: usize = 8_000;

/// The profile-map fields that carry SENSITIVE data, which a profile may not
/// hold: a profile is a readable control-plane object every later
/// `DescribeAuthenticationProfiles` reports back, so a secret placed in one
/// would be published rather than protected.
///
/// Source: the Amazon Redshift JDBC and ODBC driver connection options a
/// connection's credentials are passed in — the password (`Password`, spelled
/// `PWD` by the ODBC driver), the IAM key pair and session token
/// (`AccessKeyID`, `SecretAccessKey`, `SessionToken`) and the OAuth client
/// secret (`ClientSecret`). Compared case-insensitively, because the drivers
/// read their option names that way.
pub const SENSITIVE_PROFILE_FIELDS: &[&str] = &[
    "AccessKeyID",
    "ClientSecret",
    "Password",
    "PWD",
    "SecretAccessKey",
    "SessionToken",
];

/// Whether one profile-map field carries sensitive data
/// ([`SENSITIVE_PROFILE_FIELDS`]).
pub fn is_sensitive_profile_field(field: &str) -> bool {
    SENSITIVE_PROFILE_FIELDS
        .iter()
        .any(|sensitive| sensitive.eq_ignore_ascii_case(field))
}

/// Why a profile map carrying sensitive data is refused, naming every field
/// that carries it.
///
/// The FIELDS are the request's own, spelled as it spelled them and listed in
/// the order its document listed them — the sentence's one variable part, since
/// the caller has to know which of the settings it sent this API will not keep.
/// The rest states the rule every such request is held to.
pub fn sensitive_profile_fields_message(fields: &[String]) -> String {
    format!(
        "This authentication profile contains sensitive data fields: [{}]. \
         Please remove all of them and try again.",
        fields.join(", ")
    )
}

/// Why authentication profile content cannot be stored, classified so each
/// operation answers it with the fault its own model declares for that class.
///
/// One classification for the create and the modify path, so a profile can never
/// hold content the other would have refused.
#[derive(Debug)]
pub enum AuthenticationProfileContentRefusal {
    /// Content that is not a profile map this API will keep — either not one
    /// flat JSON map of settings at all, or one carrying a setting the API
    /// refuses to hold. Both are
    /// `InvalidAuthenticationProfileRequestFault`; the message says which rule
    /// the content broke.
    Invalid(String),
    /// Content longer than this service stores under one profile —
    /// `AuthenticationProfileQuotaExceededFault`, the fault the model declares
    /// for the SIZE of a profile as well as for the number of them.
    TooLong(String),
}

/// Whether authentication profile content is something this service can store.
///
/// The content is kept and reported back VERBATIM, so a write can only check its
/// SIZE and its FORM:
///
/// * it has to be at most [`MAX_AUTHENTICATION_PROFILE_CONTENT_LEN`] characters;
/// * it has to be one profile map CARRYING CONTENT — a JSON object with at
///   least one setting in it. That is what the member is documented to hold, and
///   what the service's own refusal asks a caller to supply: text that is no
///   JSON document, a document that is not an object, and an object with nothing
///   in it all leave the profile with no settings to apply;
/// * every setting in that map has to be a SCALAR. A profile map is the set of
///   connection options a driver applies, and an option takes one value, so a
///   setting whose value is a nested object or an array is not a connection
///   option the profile could ever apply — the same `in JSON format` refusal as
///   a document that is no map at all;
/// * and no setting may carry sensitive data
///   ([`SENSITIVE_PROFILE_FIELDS`]), which is refused naming every field that
///   does.
///
/// The size is checked FIRST, so a request cannot make the service parse more
/// than it would ever store.
pub fn check_authentication_profile_content(
    content: &str,
) -> Result<(), AuthenticationProfileContentRefusal> {
    let length = content.chars().count();
    if length > MAX_AUTHENTICATION_PROFILE_CONTENT_LEN {
        return Err(AuthenticationProfileContentRefusal::TooLong(format!(
            "The content of the authentication profile is {length} characters long, which exceeds the maximum of {MAX_AUTHENTICATION_PROFILE_CONTENT_LEN} characters."
        )));
    }
    let not_a_profile_map = || {
        AuthenticationProfileContentRefusal::Invalid(
            AUTHENTICATION_PROFILE_MAP_NOT_JSON.to_string(),
        )
    };
    let settings = serde_json::from_str::<serde_json::Value>(content)
        .ok()
        .and_then(|document| match document {
            serde_json::Value::Object(settings) => Some(settings),
            _ => None,
        })
        .filter(|settings| !settings.is_empty())
        .ok_or_else(not_a_profile_map)?;
    // The FORM of the map is settled before its contents are judged: a document
    // whose settings are not single values is not a profile map to read fields
    // out of at all.
    if settings.values().any(|value| {
        matches!(
            value,
            serde_json::Value::Object(_) | serde_json::Value::Array(_)
        )
    }) {
        return Err(not_a_profile_map());
    }
    // Every sensitive field the map carries, in the order the document listed
    // them (this crate's `serde_json` keeps a JSON object's insertion order), so
    // the refusal names all of them and the caller clears them in one edit.
    let sensitive: Vec<String> = settings
        .keys()
        .filter(|field| is_sensitive_profile_field(field))
        .cloned()
        .collect();
    if !sensitive.is_empty() {
        return Err(AuthenticationProfileContentRefusal::Invalid(
            sensitive_profile_fields_message(&sensitive),
        ));
    }
    Ok(())
}
