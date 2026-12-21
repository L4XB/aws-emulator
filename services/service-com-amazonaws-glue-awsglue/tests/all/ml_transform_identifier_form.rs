// SPDX-License-Identifier: CC0-1.0

//! The FORM of the identifier `CreateMLTransform` mints, and the fact that the form is the
//! address every later read of the transform answers to.
//!
//! RULE: a machine learning transform id this service hands out is
//! [`ML_TRANSFORM_ID_PREFIX`] followed by [`ML_TRANSFORM_ID_TOKEN_CHARS`] lowercase
//! hexadecimal characters, whatever definition the create carried — so a client that parses,
//! validates or builds an ARN from the id it was handed can do so for every transform, and the
//! id it was handed addresses that transform on every later call.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: which optional members the create
//! carried (none, a description and a Glue version, a capacity in DPUs, a worker type and a
//! worker count, an encryption configuration, tags), so the form is asserted of ids minted
//! from definitions of every shape rather than of one.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ML_TRANSFORM_ID_PREFIX, ML_TRANSFORM_ID_TOKEN_CHARS,
};

use crate::ml_transforms::given_transform;
use crate::wire::{emulator, ok};

/// Whether `id` is spelled the way this service spells a transform id: the prefix, then
/// exactly [`ML_TRANSFORM_ID_TOKEN_CHARS`] lowercase hexadecimal characters and nothing else.
fn has_transform_id_form(id: &str) -> bool {
    let Some(token) = id.strip_prefix(ML_TRANSFORM_ID_PREFIX) else {
        return false;
    };
    token.len() == ML_TRANSFORM_ID_TOKEN_CHARS
        && token
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Every create mints an id of the published form, every id is its own, and the id the create
/// answered with is the one `GetMLTransform` and `ListMLTransforms` report for that transform.
#[tokio::test]
async fn every_created_transform_is_addressed_by_a_prefixed_hexadecimal_id() {
    let router = emulator();

    // (case, the members the create carries beside the required ones)
    let rows: &[(&str, Value)] = &[
        ("the required members alone", json!({})),
        (
            "a description and a Glue version",
            json!({ "Description": "deduplicates customers", "GlueVersion": "1.0" }),
        ),
        ("a capacity in DPUs", json!({ "MaxCapacity": 10.0 })),
        (
            "a worker type and a worker count",
            json!({ "WorkerType": "G.2X", "NumberOfWorkers": 4 }),
        ),
        (
            "an encryption configuration and a retry count",
            json!({
                "TransformEncryption": {
                    "MlUserDataEncryption": { "MlUserDataEncryptionMode": "DISABLED" },
                },
                "MaxRetries": 2,
            }),
        ),
        ("tags", json!({ "Tags": { "owner": "data-science" } })),
    ];

    let mut minted: Vec<(&str, String)> = Vec::with_capacity(rows.len());
    for (index, (case, extra)) in rows.iter().enumerate() {
        let name = format!("transform-{index}");
        let id = given_transform(&router, &name, extra.clone()).await;
        assert!(
            has_transform_id_form(&id),
            "case {case:?}: expected {ML_TRANSFORM_ID_PREFIX} and \
             {ML_TRANSFORM_ID_TOKEN_CHARS} lowercase hexadecimal characters, got {id:?}"
        );

        // The id the create answered with is the whole address of the record it stored.
        let read = ok(&router, "GetMLTransform", &json!({ "TransformId": &id })).await;
        assert_eq!(
            read.get("TransformId").and_then(Value::as_str),
            Some(id.as_str()),
            "case {case:?}: the read must report the minted id, got {read}"
        );
        assert_eq!(
            read.get("Name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: the read must report the created transform, got {read}"
        );
        minted.push((case, id));
    }

    for (case, id) in &minted {
        assert_eq!(
            minted.iter().filter(|(_, other)| other == id).count(),
            1,
            "case {case:?}: every create mints its own id, {id:?} was minted twice"
        );
    }

    // What the listing reports is the same id in the same form, for every stored transform.
    let page = ok(&router, "ListMLTransforms", &json!({})).await;
    let listed: Vec<String> = page
        .get("TransformIds")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListMLTransforms must report TransformIds, got {page}"))
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| panic!("a TransformId is a string, got {page}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        listed.len(),
        minted.len(),
        "case {:?}: the listing must report every stored transform, got {listed:?}",
        "the whole listing"
    );
    for id in &listed {
        assert!(
            has_transform_id_form(id),
            "case {:?}: every listed id carries the minted form, got {id:?}",
            "the whole listing"
        );
        assert!(
            minted.iter().any(|(_, created)| created == id),
            "case {:?}: the listing reports the ids the creates minted, got {id:?}",
            "the whole listing"
        );
    }
}
