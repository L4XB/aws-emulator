// SPDX-License-Identifier: CC0-1.0

//! The AWS-MANAGED PUBLIC HUB slice of this service's state: the hub Amazon Web Services
//! publishes its model catalogue in, the ARN form its content carries, and the catalogue
//! entry a reference to one of its models resolves to.
//!
//! The public hub is NOT a resource of the caller's account. `SageMakerPublicHubContentArn`
//! (`smithy_query(query="shape",shape="SageMakerPublicHubContentArn")`) pins that in its
//! own pattern — `^arn:…:sagemaker:\w+(?:-\w+)+:aws:hub-content\/<hub>\/Model\/<name>$` —
//! where the account segment is the literal `aws` rather than an account id, and the only
//! content type the pattern spells is `Model`. So a request may address a model of that
//! catalogue without the account having created anything, which is what makes a reference
//! to public content possible at all.
//!
//! The emulator ships no copy of that catalogue (it is Amazon's, it is published per
//! Region and it changes continuously), so the entry a model id addresses is MATERIALISED
//! on the first call that addresses it, under the `aws` account namespace the pattern
//! mandates — but ONLY for a model id the catalogue publishes
//! ([`publishes_model`]): a well-formed ARN naming content the catalogue does
//! not publish resolves to nothing, and the call that addresses it is refused rather than
//! served against a source that does not exist. From then on the entry is ordinary stored
//! state of the hub-content store:
//! the record the reference resolved to, which the reference's own readers report through
//! `SageMakerPublicHubContentArn`, rather than a value one operation answered with and no
//! other call can observe. The entries live under this hub's name and are bounded by the
//! same per-hub ceiling as any other hub's contents ([`HUB_CONTENT_QUOTA`]), which the call
//! that would publish one checks.
//!
//! No `Hub` RECORD is written for it: a hub record is a hub of the account — `ListHubs`
//! enumerates them and `DeleteHub` releases them — and this hub is Amazon's. So the public
//! hub's own reads still refuse (they resolve the hub record first): serving them
//! (`DescribeHub`, `ListHubContents` over the published hub) is a separate concern, with
//! its own open issue.

use super::*;

/// The hub Amazon Web Services publishes its public model catalogue in.
///
/// The model itself names it: `CreateHubContentPresignedUrls$HubName`'s documentation says
/// "For public content, use SageMakerPublicHub"
/// (`smithy_query(query="doc",shape="CreateHubContentPresignedUrlsRequest",member="HubName")`).
pub const PUBLIC_HUB_NAME: &str = "SageMakerPublicHub";

/// The account SEGMENT every ARN of public hub content carries, from
/// `SageMakerPublicHubContentArn`'s own pattern (`…:sagemaker:<region>:aws:hub-content/…`):
/// the literal `aws`, not an account id — the content belongs to Amazon Web Services and to
/// no account of this emulator.
pub const PUBLIC_HUB_ACCOUNT: &str = "aws";

/// Whether `hub_name` is the hub Amazon Web Services publishes ([`PUBLIC_HUB_NAME`]).
///
/// The ARN pattern admits any hub name in the `aws` account namespace, but AWS publishes
/// the one hub, so a source naming another hub there addresses nothing.
#[must_use]
pub fn is_public_hub(hub_name: &str) -> bool {
    hub_name == PUBLIC_HUB_NAME
}

/// The namespaces the public catalogue publishes models under: the leading dash-separated
/// segment of a published model id.
///
/// A model id of the public catalogue is `<namespace>-<task>-<model name>` — the framework
/// that serves the model or the provider that publishes it, the task it performs, and the
/// model itself (`autogluon-classification-ensemble`, `pytorch-ic-resnet18`,
/// `huggingface-text2text-flan-t5-base`, `meta-textgeneration-llama-3-8b-instruct`). The
/// namespaces are the frameworks SageMaker serves public models on and the providers whose
/// models the catalogue carries; the member's pattern admits any name at all, so this is
/// what separates a model id the catalogue publishes from one it does not.
const PUBLISHED_MODEL_NAMESPACES: &[&str] = &[
    "ai21",
    "alexa",
    "amazon",
    "autogluon",
    "catboost",
    "cohere",
    "databricks",
    "deepseek",
    "google",
    "huggingface",
    "lightgbm",
    "meta",
    "mistral",
    "model",
    "mxnet",
    "nvidia",
    "openai",
    "pytorch",
    "qwen",
    "sklearn",
    "stabilityai",
    "tensorflow",
    "writer",
    "xgboost",
];

/// How many dash-separated segments a published model id carries at least: the namespace,
/// the task and the model's own name, the three parts of the id form documented on
/// [`PUBLISHED_MODEL_NAMESPACES`].
const PUBLISHED_MODEL_SEGMENTS: usize = 3;

/// The TASKS the public catalogue publishes models for: the second dash-separated segment
/// of a published model id.
///
/// A published model id is `<namespace>-<task>-<model name>`, and the middle segment names
/// the problem the model solves, spelled the way the catalogue spells it — image
/// classification as `ic`, text classification as `tc`, extractive question answering as
/// `eqa`, semantic segmentation as `semseg`, text-to-text generation as `text2text`
/// (`pytorch-ic-resnet18`, `huggingface-eqa-bert-base-cased`,
/// `huggingface-text2text-flan-t5-base`, `autogluon-classification-ensemble`). The
/// catalogue publishes models for the tasks it serves and for no others, so an id whose
/// middle segment is not one of these addresses no content of the catalogue however
/// well-formed the ARN carrying it is: recorded wire behaviour refuses a reference whose
/// source names a task segment this set does not carry, in the same breath as it resolves
/// ids under the segments below.
///
/// The set is the catalogue's, not the pattern's, so it is as wide as the task segments
/// published ids are known to carry and no wider: a segment missing from it refuses a
/// source the catalogue may well publish, which is the direction that reports an absent
/// source rather than inventing one, and a segment is added here by being observed on a
/// published id.
const PUBLISHED_MODEL_TASKS: &[&str] = &[
    "asr",
    "audioembedding",
    "classification",
    "depth2img",
    "eqa",
    "fillmask",
    "ic",
    "icembedding",
    "inpainting",
    "is",
    "llm",
    "ner",
    "od",
    "regression",
    "semseg",
    "sentencesimilarity",
    "spc",
    "summarization",
    "tc",
    "tcembedding",
    "text2text",
    "textembedding",
    "textgeneration",
    "translation",
    "txt2img",
    "upscaling",
    "zstc",
];

/// Whether the public catalogue publishes a model called `model`.
///
/// The catalogue is Amazon's and this emulator holds no copy of it, so membership is
/// decided from the published id FORM: the id names one of the namespaces
/// ([`PUBLISHED_MODEL_NAMESPACES`]), one of the tasks the catalogue publishes models for
/// ([`PUBLISHED_MODEL_TASKS`]), and the model's own name beside them.
/// Published ids are lower case while `SageMakerPublicHubContentArn`'s pattern admits
/// either case, so both segments are matched without regard to case.
///
/// Everything else the pattern admits — a bare word, a name under no published namespace,
/// a name under no published task — addresses no content of the catalogue, and the call
/// that addresses it is refused rather than served against a source that does not exist.
#[must_use]
pub fn publishes_model(model: &str) -> bool {
    let mut segments = model.split('-').filter(|segment| !segment.is_empty());
    let Some(namespace) = segments.next() else {
        return false;
    };
    let Some(task) = segments.next() else {
        return false;
    };
    PUBLISHED_MODEL_NAMESPACES
        .iter()
        .any(|published| published.eq_ignore_ascii_case(namespace))
        && PUBLISHED_MODEL_TASKS
            .iter()
            .any(|published| published.eq_ignore_ascii_case(task))
        && segments.count() + 2 >= PUBLISHED_MODEL_SEGMENTS
}

/// The ARN of ONE version of one public hub content:
/// `arn:aws:sagemaker:<region>:aws:hub-content/<hub>/Model/<model>/<version>`.
///
/// The same shape as a hub content of the account ([`hub_content_arn`]) with the account
/// segment the pattern above mandates, so the one difference between a public content's
/// ARN and a private one's is WHOSE content it is.
#[must_use]
pub fn public_hub_content_arn(region: &str, model: &str, version: &str) -> String {
    format!(
        "arn:aws:{ARN_SERVICE}:{region}:{PUBLIC_HUB_ACCOUNT}:{HUB_CONTENT_KIND}/\
         {PUBLIC_HUB_NAME}/{HUB_CONTENT_TYPE_MODEL}/{model}/{version}"
    )
}

/// The hub content document the public catalogue publishes for `model` at `version`.
///
/// `HubContentDocument` "describes information about the hub content such as type,
/// associated containers, scripts, and more". The emulator holds no copy of Amazon's
/// catalogue and invents no container image or artifact location, so the document it
/// publishes states only what the catalogue entry IS — the model published under this
/// entry and the version of it — and declares no dependency locations, so every reader
/// reports exactly the locations the entry carries, which is none.
fn public_hub_model_document(model: &str, version: &str) -> String {
    ::serde_json::json!({ "ModelId": model, "Version": version }).to_string()
}

/// The `UserContext` a record Amazon Web Services published carries.
///
/// `UserContext` is "information about the user who created or modified a SageMaker
/// resource", and no identity of this account created the public catalogue: every member
/// is ABSENT rather than filled with this emulator's own identity, which would claim a
/// creator the content does not have.
fn aws_published_user_context() -> UserContext {
    UserContext {
        user_profile_arn: None,
        user_profile_name: None,
        domain_id: None,
        iam_identity: None,
    }
}

/// The `SageMakerPublicHubContentArn` a reader reports for a stored content that
/// REFERENCES public content: the source ARN the reference was created with, carrying the
/// version the reference resolved to.
///
/// The ARN a request sends names the content without a version — the member's pattern
/// admits none — while a reference stands for ONE version of that content, the one it
/// resolved above `MinVersion`. Recorded wire behaviour reports the source at that version:
/// the recorded `DescribeHubContent` of a reference diverged on this member alone while the
/// stored request value was replayed verbatim, and matches once the resolved version is
/// appended. So this is the one rendering every reader of a stored reference (the describe,
/// the listing and the search) answers with, and no reader can report a different source
/// from another.
#[must_use]
pub fn referenced_public_content_arn(content: &HubContent) -> Option<String> {
    let source = content.sage_maker_public_hub_content_arn.as_deref()?;
    Some(format!("{source}/{}", content.version))
}

/// The catalogue entry the public hub publishes for `model`, and the key the hub-content
/// store holds it under — or `None` when `hub_name` is not the hub Amazon Web Services
/// publishes, or when the catalogue publishes no model called `model`
/// ([`publishes_model`]).
///
/// The published version is the revision the request ADDRESSES: [`HUB_CONTENT_FIRST_VERSION`]
/// for a request that states no floor, and the floor itself for one that states a higher
/// `MinVersion` ("the minimum version of the hub content to reference"). Amazon's catalogue
/// publishes many revisions of a public model and this emulator holds no copy of it, so the
/// revision it materialises is the one the caller asked for rather than a single revision
/// every caller has to accept: a floor no entry satisfies would otherwise refuse every
/// reference to a public model whose published revisions have moved past `1.0.0`.
///
/// The version is rendered from the floor's own dotted COMPONENTS rather than from its
/// text, so what is published is a `HubContentVersion` whatever spelling the floor arrived
/// in.
///
/// The entry is `Available` the instant it is published: nothing is imported, so the clock
/// owes it no transition.
#[must_use]
pub fn public_hub_publication(
    region: &str,
    hub_name: &str,
    model: &str,
    min_version: Option<(u32, u32, u32)>,
    now: SystemTime,
) -> Option<(HubContentKey, HubContent)> {
    if !is_public_hub(hub_name) || !publishes_model(model) {
        return None;
    }
    let version = match min_version.filter(|floor| *floor > version_key(HUB_CONTENT_FIRST_VERSION))
    {
        Some((major, minor, patch)) => format!("{major}.{minor}.{patch}"),
        None => HUB_CONTENT_FIRST_VERSION.to_string(),
    };
    let version = version.as_str();
    let document = public_hub_model_document(model, version);
    Some((
        HubContentKey {
            hub_name: PUBLIC_HUB_NAME.to_string(),
            hub_content_type: HUB_CONTENT_TYPE_MODEL.to_string(),
            hub_content_name: model.to_string(),
            version: version_key(version),
            version_text: version.to_string(),
        },
        HubContent {
            name: model.to_string(),
            arn: public_hub_content_arn(region, model, version),
            content_type: HUB_CONTENT_TYPE_MODEL.to_string(),
            version: version.to_string(),
            // The schema the service has a document validator for
            // ([`hub_content_document_validator`]): a catalogue entry carries a document a
            // reader of this service can parse.
            document_schema_version: HUB_CONTENT_FIRST_VERSION.to_string(),
            // A display name and a description are Amazon's prose about the model, which
            // this emulator does not hold: absent rather than a sentence built out of the
            // model id.
            display_name: None,
            description: None,
            dependencies: hub_content_dependencies(&document),
            document,
            markdown: None,
            // `HubContentSupportStatus`'s member for content the service still serves
            // (`smithy_query(query="shape",shape="HubContentSupportStatus")`): a published
            // catalogue entry is one a caller may use.
            support_status: Some(HUB_CONTENT_SUPPORT_STATUS_SUPPORTED.to_string()),
            search_keywords: None,
            status: HUB_CONTENT_STATUS_AVAILABLE.to_string(),
            creation_time: now,
            // Nothing has revised the entry, so it was originally created when it was
            // published.
            original_creation_time: now,
            last_modified_time: now,
            available_at: now,
            // The entry IS the public content, so it references none, and nothing the
            // account sent bounds it.
            sage_maker_public_hub_content_arn: None,
            reference_min_version: None,
            tags: Vec::new(),
            created_by: aws_published_user_context(),
            last_modified_by: aws_published_user_context(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the public catalogue publishes the first released revision of a model id it
    /// publishes in the hub Amazon Web Services publishes, and nothing for a model id it
    /// does not publish or in any other hub of that namespace.
    #[test]
    fn the_public_hub_publishes_a_model_under_the_aws_namespace() {
        // Rows differ along the hub the source names (the published one, another hub of the
        // `aws` namespace, one differing only in case) and the shape of the model id (ids
        // under several published namespaces and tasks, a single character, the longest the
        // pattern admits, a bare namespace, a namespace and a task with no model name, a
        // name under no published namespace, and names under no published task).
        let longest = "a".repeat(64);
        let cases: [(&str, &str, &str, bool); 15] = [
            ("published-hub", PUBLIC_HUB_NAME, "autogluon-classification-ensemble", true),
            ("other-model", PUBLIC_HUB_NAME, "xgboost-classification-model", true),
            // An entry under a namespace whose ids carry more than three segments.
            ("many-segments", PUBLIC_HUB_NAME, "huggingface-text2text-flan-t5-base", true),
            // Published ids are lower case, the member's pattern admits either.
            ("namespace-upper-case", PUBLIC_HUB_NAME, "Meta-textgeneration-llama-3-8b", true),
            ("shortest-model", PUBLIC_HUB_NAME, "a", false),
            ("longest-model", PUBLIC_HUB_NAME, longest.as_str(), false),
            ("namespace-alone", PUBLIC_HUB_NAME, "autogluon", false),
            ("namespace-and-task-only", PUBLIC_HUB_NAME, "autogluon-classification", false),
            ("unpublished-namespace", PUBLIC_HUB_NAME, "definitely-nonexistent-probe-model", false),
            ("namespace-merely-starts-the-same", PUBLIC_HUB_NAME, "metaphor-textgeneration-xl", false),
            // A task the catalogue serves no models for, however published the namespace.
            ("unpublished-task", PUBLIC_HUB_NAME, "pytorch-handwriting-recognizer", false),
            // A task segment the published set does not carry, under a namespace it does.
            ("task-not-in-the-published-set", PUBLIC_HUB_NAME, "huggingface-storytelling-flan-xl", false),
            // A task that merely BEGINS like a published one.
            ("task-merely-starts-the-same", PUBLIC_HUB_NAME, "pytorch-icicle-detector", false),
            ("another-hub", "OtherPublicHub", "autogluon-classification-ensemble", false),
            ("case-differs", "sagemakerpublichub", "autogluon-classification-ensemble", false),
        ];
        for (case, hub, model, published) in cases {
            let publication = public_hub_publication(
                "us-east-1",
                hub,
                model,
                None,
                SystemTime::UNIX_EPOCH,
            );
            assert_eq!(
                publication.is_some(),
                published,
                "case {case}: expected published={published}, got {publication:?}"
            );
            let Some((key, content)) = publication else {
                continue;
            };
            assert_eq!(
                (key.hub_name.as_str(), key.hub_content_type.as_str(), key.hub_content_name.as_str()),
                (PUBLIC_HUB_NAME, HUB_CONTENT_TYPE_MODEL, model),
                "case {case}: the entry is a Model of the published hub, got {key:?}"
            );
            assert_eq!(
                content.version, HUB_CONTENT_FIRST_VERSION,
                "case {case}: the published version, got {content:?}"
            );
            assert_eq!(
                content.arn,
                format!(
                    "arn:aws:sagemaker:us-east-1:aws:hub-content/{PUBLIC_HUB_NAME}/Model/\
                     {model}/{HUB_CONTENT_FIRST_VERSION}"
                ),
                "case {case}: the ARN carries the aws account namespace, got {content:?}"
            );
            assert_eq!(
                content.status, HUB_CONTENT_STATUS_AVAILABLE,
                "case {case}: a published entry imports nothing, got {content:?}"
            );
            assert!(
                content.sage_maker_public_hub_content_arn.is_none(),
                "case {case}: the entry IS the public content, got {content:?}"
            );
        }
    }

    /// RULE: every namespace the catalogue publishes under publishes a model id formed
    /// `<namespace>-<task>-<model name>`, and a name under no such namespace is published
    /// by none of them.
    #[test]
    fn every_published_namespace_publishes_an_id_formed_under_it() {
        for namespace in PUBLISHED_MODEL_NAMESPACES {
            let published = format!("{namespace}-classification-ensemble");
            assert!(
                publishes_model(&published),
                "case {namespace}: the catalogue publishes ids under its own namespace, \
                 got {published} unpublished"
            );
            // The namespace alone names no model: the task and the model name are part of
            // every published id.
            assert!(
                !publishes_model(namespace),
                "case {namespace}: a bare namespace names no model"
            );
            // A longer name that merely BEGINS with the namespace is a different namespace.
            let lookalike = format!("{namespace}ish-classification-ensemble");
            assert!(
                !publishes_model(&lookalike),
                "case {namespace}: {lookalike} is under no published namespace"
            );
        }
    }

    /// RULE: every task the catalogue publishes models for publishes a model id formed
    /// `<namespace>-<task>-<model name>` under it, and an id whose task segment is not one
    /// of them — including one that merely begins like a published task — is published
    /// under none.
    #[test]
    fn every_published_task_publishes_an_id_under_it() {
        for task in PUBLISHED_MODEL_TASKS {
            let published = format!("huggingface-{task}-probe-model");
            assert!(
                publishes_model(&published),
                "case {task}: the catalogue publishes ids for the tasks it serves, \
                 got {published} unpublished"
            );
            // The namespace and the task alone name no model: the model's own name is part
            // of every published id.
            let unnamed = format!("huggingface-{task}");
            assert!(
                !publishes_model(&unnamed),
                "case {task}: a namespace and a task name no model"
            );
            // A longer segment that merely BEGINS with the task is a different task.
            let lookalike = format!("huggingface-{task}ish-probe-model");
            assert!(
                !publishes_model(&lookalike),
                "case {task}: {lookalike} is under no published task"
            );
        }

        // Published ids written OUT rather than built from the table above, so the positive
        // side does not merely restate the set the implementation consults: one id per
        // published id form — a provider's own model, a sequence-to-sequence model, a
        // tabular ensemble, an image classifier and a detector.
        for published in [
            "meta-textgeneration-llama-3-8b-instruct",
            "huggingface-text2text-flan-t5-base",
            "autogluon-classification-ensemble",
            "pytorch-ic-resnet18",
            "tensorflow-od-faster-rcnn-resnet50-v1-640x640-coco17",
        ] {
            assert!(
                publishes_model(published),
                "case {published}: the catalogue publishes this id form"
            );
        }
    }

    /// RULE: the published catalogue materialises the revision the request ADDRESSES — the
    /// first released one when the request states no floor, and the floor itself when it
    /// states a higher one — so no `MinVersion` a reference states resolves to nothing.
    #[test]
    fn the_published_revision_is_the_one_the_request_addresses() {
        // Rows: no floor, floors below / at / above the first released revision, a floor
        // whose dotted components order differently from its text, and the greatest floor
        // the member's `^\d{1,4}.\d{1,4}.\d{1,4}$` form spells.
        let cases: [(&str, Option<&str>, &str); 7] = [
            ("no-floor", None, HUB_CONTENT_FIRST_VERSION),
            ("floor-below", Some("0.0.1"), HUB_CONTENT_FIRST_VERSION),
            (
                "floor-at",
                Some(HUB_CONTENT_FIRST_VERSION),
                HUB_CONTENT_FIRST_VERSION,
            ),
            ("floor-just-above", Some("1.0.1"), "1.0.1"),
            ("floor-far-above", Some("9999.9999.9999"), "9999.9999.9999"),
            ("floor-ordered-by-components", Some("1.10.0"), "1.10.0"),
            ("floor-a-whole-major-above", Some("2.0.0"), "2.0.0"),
        ];
        for (case, floor, expected) in cases {
            let publication = public_hub_publication(
                "us-west-2",
                PUBLIC_HUB_NAME,
                "autogluon-classification-ensemble",
                floor.map(version_key),
                SystemTime::UNIX_EPOCH,
            );
            let (key, content) = publication.unwrap_or_else(|| {
                panic!("case {case}: a floor of {floor:?} must still publish an entry")
            });
            assert_eq!(
                (content.version.as_str(), key.version_text.as_str()),
                (expected, expected),
                "case {case}: expected the entry at {expected}, got {content:?}"
            );
            assert_eq!(
                key.version,
                version_key(expected),
                "case {case}: the store key orders by the published components, got {key:?}"
            );
            assert!(
                content.arn.ends_with(&format!("/{expected}")),
                "case {case}: the entry's ARN names the published revision, got {content:?}"
            );
        }
    }
}
