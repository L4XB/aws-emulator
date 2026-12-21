// SPDX-License-Identifier: CC0-1.0

//! A campaign asset export, over this service's own `rpcv2Cbor` wire, and the download
//! plane the archive it packages is served from.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * `StartCampaignAssetExportTask` records a task for a campaign that exists, mints an
//!   `Id` of the modelled form and reports it `IN_PROGRESS`, and a repeat carrying the
//!   same `ClientToken` is one request that reports that same task;
//! * `GetCampaignAssetExportTask` reports that stored task: `IN_PROGRESS` until its
//!   packaging is due and `COMPLETED` after, with `CreatedAt`, and with the presigned
//!   `DownloadUrl` and `ExpiresAt` its members document for the completed status only;
//! * the read is authorized on the campaign: a task reached through a campaign that does
//!   not exist, through another campaign, or through the other catalog answers
//!   `ResourceNotFoundException`, as does a well-formed task id nothing minted — and so
//!   does every read of a task whose campaign has been deleted;
//! * the announced address serves the ZIP archive the task's execution assembled, holding
//!   the campaign's own definition and one composed asset per blueprint of its template
//!   that every campaign setting it draws on is set for, with a blocked blueprint left out
//!   and the setting it waits on named;
//! * an archive is a SNAPSHOT: a later `UpdateCampaign` reaches a task started after it
//!   and not one started before.
//!
//! The catalog is the fixture for which blueprints a campaign has: the expectations are
//! stated as blueprint ids and cross-checked against `state::catalog()`, so a row cannot
//! quietly describe a template the emulator does not serve.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    CreateCampaignInput, GetCampaignAssetExportTaskInput, GetCampaignAssetExportTaskOutput,
    StartCampaignAssetExportTaskInput, StartCampaignAssetExportTaskOutput, UpdateCampaignInput,
    GET_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA, START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
};
use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::state;

use super::campaign_lifecycle::{
    assert_refusal, create_input, created_id, effective_templates, Answer, Emulator, CATALOG,
    OTHER_CATALOG,
};

/// How often a read is repeated while waiting for the task's packaging to fall due. The
/// wait is for the CONDITION, never for a fixed time.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long that wait may take before the suite calls it a failure — generous, so a loaded
/// host does not fail a run the emulator served correctly.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// A `CampaignAssetExportTaskId` of the modelled form that nothing minted, for the read
/// that must answer `ResourceNotFoundException` for it.
const UNMINTED_TASK_ID: &str = "etsk-0000000000001";

/// Whether `id` has the modelled `CampaignAssetExportTaskId` form,
/// `^etsk-[A-Za-z0-9]{13}$` (`smithy_query(query="shape",shape="CampaignAssetExportTaskId")`).
fn is_export_task_id(id: &str) -> bool {
    id.strip_prefix("etsk-").is_some_and(|suffix| {
        suffix.chars().count() == 13
            && suffix.chars().all(|character| character.is_ascii_alphanumeric())
    })
}

/// `StartCampaignAssetExportTask` for one campaign of [`CATALOG`].
async fn start_export(
    emulator: &Emulator,
    catalog: &str,
    identifier: &str,
    client_token: Option<&str>,
) -> Answer {
    emulator
        .call(
            "StartCampaignAssetExportTask",
            START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
            &StartCampaignAssetExportTaskInput {
                catalog: catalog.to_string(),
                campaign_identifier: identifier.to_string(),
                client_token: client_token.map(str::to_string),
            },
        )
        .await
}

/// `GetCampaignAssetExportTask` for one task of one campaign.
async fn get_export(
    emulator: &Emulator,
    catalog: &str,
    identifier: &str,
    task_id: &str,
) -> Answer {
    emulator
        .call(
            "GetCampaignAssetExportTask",
            GET_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
            &GetCampaignAssetExportTaskInput {
                catalog: catalog.to_string(),
                campaign_identifier: identifier.to_string(),
                campaign_asset_export_task_identifier: task_id.to_string(),
            },
        )
        .await
}

/// Start an export and answer the task id it minted, failing the case when the call is
/// refused or the id is not of the modelled form.
async fn started_task_id(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    client_token: Option<&str>,
) -> String {
    let answered = start_export(emulator, CATALOG, identifier, client_token).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: StartCampaignAssetExportTask expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    let output = answered.output::<StartCampaignAssetExportTaskOutput>(case);
    assert_eq!(
        output.status,
        state::EXPORT_TASK_STATUS_IN_PROGRESS,
        "case {case:?}: a task is always IN_PROGRESS at creation, got {:?}",
        output.status
    );
    assert!(
        is_export_task_id(&output.id),
        "case {case:?}: expected an Id of the form etsk- and 13 alphanumerics, got {:?}",
        output.id
    );
    output.id
}

/// Read one task, failing the case when the read is refused.
async fn read_task(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    task_id: &str,
) -> GetCampaignAssetExportTaskOutput {
    let answered = get_export(emulator, CATALOG, identifier, task_id).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetCampaignAssetExportTask({task_id}) expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    answered.output::<GetCampaignAssetExportTaskOutput>(case)
}

/// Read one task until its packaging has fallen due, and answer the completed read.
///
/// It polls for the CONDITION the operation documents a caller polls for ("poll this
/// operation ... until the task reaches a terminal state") rather than waiting a fixed
/// time, and asserts the only other status a task of this emulator can report while it
/// waits.
async fn completed_task(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    task_id: &str,
) -> GetCampaignAssetExportTaskOutput {
    let deadline = Instant::now() + COMPLETION_DEADLINE;
    loop {
        let read = read_task(emulator, case, identifier, task_id).await;
        if read.status == state::EXPORT_TASK_STATUS_COMPLETED {
            return read;
        }
        assert_eq!(
            read.status,
            state::EXPORT_TASK_STATUS_IN_PROGRESS,
            "case {case:?}: a task packaging a campaign this store holds must report \
             IN_PROGRESS until it completes, got {:?} with failure {:?}",
            read.status,
            read.failure_reason
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the export task {task_id} to complete, it still reports \
             {:?}",
            read.status
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Download one completed task's archive and answer the file tree it holds: each entry's
/// path against the document it carries.
async fn archive_files(
    emulator: &Emulator,
    case: &str,
    read: &GetCampaignAssetExportTaskOutput,
) -> BTreeMap<String, Value> {
    let url = read
        .download_url
        .as_deref()
        .unwrap_or_else(|| panic!("case {case:?}: a completed task must announce a DownloadUrl"));
    let fetched = emulator.fetch(url).await;
    assert_eq!(
        fetched.status,
        200,
        "case {case:?}: expected the archive at the announced address, got {} with body {}",
        fetched.status,
        fetched.render()
    );
    assert_eq!(
        fetched.media_type(),
        state::EXPORT_ARCHIVE_MEDIA_TYPE,
        "case {case:?}: expected the archive to be announced as {}, got {:?}",
        state::EXPORT_ARCHIVE_MEDIA_TYPE,
        fetched.media_type()
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(fetched.wire_body().to_vec()))
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the announced address must serve a zip archive ({error})")
        });
    let mut files = BTreeMap::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable archive entry ({error})"));
        let path = entry
            .name()
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable entry name ({error})"))
            .to_string();
        let document: Value = serde_json::from_reader(entry).unwrap_or_else(|error| {
            panic!("case {case:?}: the entry {path} must carry a definition ({error})")
        });
        files.insert(path, document);
    }
    files
}

/// The ids one member of the archive's manifest lists.
fn manifest_ids(manifest: &Value, member: &str) -> Vec<String> {
    manifest[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry["Id"].as_str().map(str::to_string))
        .collect()
}

/// One row of the composition table: which template the campaign draws from, which
/// campaign settings it has, and which of that template's asset blueprints the export can
/// and cannot compose.
struct CompositionCase {
    case: &'static str,
    /// Which effective template of the catalog to draw from, by position.
    template: usize,
    sender_email: Option<&'static str>,
    partner_address: Option<&'static str>,
    privacy_policy_url: Option<&'static str>,
    /// The blueprint ids the archive must hold a composed asset for, and the ones it must
    /// leave out — from the asset templates `state::catalog()` gives each template, which
    /// the suite cross-checks below.
    packaged: &'static [&'static str],
    excluded: &'static [(&'static str, &'static [&'static str])],
}

#[tokio::test]
async fn an_export_task_is_started_polled_and_downloaded() {
    // The rows differ along what the rule generalises over: which template (so which
    // blueprints, and which campaign settings they draw on) the campaign was created
    // from, and which of those settings the campaign carries — none of them, some, and
    // every one.
    let cases = [
        CompositionCase {
            case: "a campaign with none of the settings its blueprints draw on",
            template: 0,
            sender_email: None,
            partner_address: None,
            privacy_policy_url: None,
            packaged: &[],
            excluded: &[
                ("announcement-email", &["SENDER_EMAIL", "PARTNER_ADDRESS"]),
                ("offer-landing-page", &["PRIVACY_POLICY_URL"]),
            ],
        },
        CompositionCase {
            case: "a campaign carrying only the setting one blueprint draws on",
            template: 1,
            sender_email: None,
            partner_address: None,
            privacy_policy_url: Some("https://partner.example/privacy"),
            packaged: &["offer-landing-page"],
            excluded: &[("announcement-email", &["SENDER_EMAIL", "PARTNER_ADDRESS"])],
        },
        CompositionCase {
            case: "a campaign carrying every setting its blueprints draw on",
            template: 3,
            sender_email: Some("campaigns@partner.example"),
            partner_address: Some("1 Partner Way, Seattle WA"),
            privacy_policy_url: Some("https://partner.example/privacy"),
            packaged: &["announcement-email", "offer-landing-page"],
            excluded: &[],
        },
        CompositionCase {
            case: "a social template whose post blueprint draws on no setting at all",
            template: 2,
            sender_email: None,
            partner_address: None,
            privacy_policy_url: None,
            packaged: &["awareness-social-post"],
            excluded: &[("offer-landing-page", &["PRIVACY_POLICY_URL"])],
        },
    ];

    let emulator = Emulator::new();
    let templates = effective_templates();
    for case in cases {
        let template = templates[case.template];
        // The row's two sets together are exactly the template's blueprints, read off the
        // catalog the emulator serves rather than restated.
        let mut named: Vec<&str> = case.packaged.to_vec();
        named.extend(case.excluded.iter().map(|(id, _settings)| *id));
        named.sort_unstable();
        let mut blueprints: Vec<&str> = template
            .asset_templates
            .iter()
            .map(|blueprint| blueprint.id)
            .collect();
        blueprints.sort_unstable();
        assert_eq!(
            named, blueprints,
            "case {:?}: the row must name every asset blueprint of {}, got {named:?} for \
             {blueprints:?}",
            case.case, template.id
        );

        let campaign_id = created_id(
            &emulator,
            case.case,
            &CreateCampaignInput {
                sender_email: case.sender_email.map(str::to_string),
                partner_address: case.partner_address.map(str::to_string),
                privacy_policy_url: case.privacy_policy_url.map(str::to_string),
                ..create_input(case.case, template.id)
            },
        )
        .await;

        let task_id = started_task_id(&emulator, case.case, &campaign_id, None).await;
        let read = completed_task(&emulator, case.case, &campaign_id, &task_id).await;
        assert_eq!(
            read.id, task_id,
            "case {:?}: the read must report the task it was asked for, got {:?}",
            case.case, read.id
        );
        let created_at = read
            .created_at
            .unwrap_or_else(|| panic!("case {:?}: a task reports when it was created", case.case));
        let expires_at = read.expires_at.unwrap_or_else(|| {
            panic!(
                "case {:?}: a completed task reports when its DownloadUrl expires",
                case.case
            )
        });
        assert!(
            expires_at.secs() > created_at.secs(),
            "case {:?}: the announced address must outlive the instant the task was created, \
             got {expires_at:?} for {created_at:?}",
            case.case
        );
        assert!(
            read.failure_reason.is_none(),
            "case {:?}: a completed task reports no FailureReason, got {:?}",
            case.case,
            read.failure_reason
        );

        let files = archive_files(&emulator, case.case, &read).await;
        let manifest = files.get("campaign.json").unwrap_or_else(|| {
            panic!(
                "case {:?}: the archive must carry the campaign's definition, it holds {:?}",
                case.case,
                files.keys().collect::<Vec<_>>()
            )
        });
        assert_eq!(
            manifest["CampaignId"].as_str(),
            Some(campaign_id.as_str()),
            "case {:?}: the manifest must name the campaign that was exported, got {manifest:?}",
            case.case
        );
        assert_eq!(
            manifest["Language"].as_str(),
            Some(template.language_code),
            "case {:?}: the manifest must name the language the campaign's assets are \
             written in, got {manifest:?}",
            case.case
        );
        assert_eq!(
            manifest_ids(manifest, "Assets"),
            case.packaged,
            "case {:?}: expected the composed assets {:?}, got {manifest:?}",
            case.case,
            case.packaged
        );
        let expected_excluded: Vec<String> = case
            .excluded
            .iter()
            .map(|(id, _settings)| (*id).to_string())
            .collect();
        assert_eq!(
            manifest_ids(manifest, "ExcludedAssets"),
            expected_excluded,
            "case {:?}: expected the excluded assets {expected_excluded:?}, got {manifest:?}",
            case.case
        );
        for (id, settings) in case.excluded {
            let named = manifest["ExcludedAssets"]
                .as_array()
                .and_then(|excluded| {
                    excluded
                        .iter()
                        .find(|entry| entry["Id"].as_str() == Some(id))
                        .cloned()
                })
                .unwrap_or_default();
            let unset: Vec<String> = named["UnsetCampaignSettings"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|setting| setting.as_str().map(str::to_string))
                .collect();
            assert_eq!(
                unset, *settings,
                "case {:?}: the excluded asset {id} must name the settings it waits on, got \
                 {named:?}",
                case.case
            );
        }

        // Every composed asset is in the archive at the path the manifest gives it, and
        // carries the campaign's own value for each setting its fields show.
        let mut expected_paths: Vec<String> = vec!["campaign.json".to_string()];
        for id in case.packaged {
            let path = format!("assets/{id}.json");
            let asset = files.get(&path).unwrap_or_else(|| {
                panic!(
                    "case {:?}: the archive must hold the composed asset {path}, it holds {:?}",
                    case.case,
                    files.keys().collect::<Vec<_>>()
                )
            });
            expected_paths.push(path.clone());
            for field in asset["Fields"].as_array().cloned().unwrap_or_default() {
                let Some(setting) = field["CampaignSetting"].as_str() else {
                    continue;
                };
                let carried = match setting {
                    "SENDER_EMAIL" => case.sender_email,
                    "PARTNER_ADDRESS" => case.partner_address,
                    "PRIVACY_POLICY_URL" => case.privacy_policy_url,
                    _ => None,
                };
                assert_eq!(
                    field["Value"].as_str(),
                    carried,
                    "case {:?}: the field {:?} of {path} must carry the campaign's value for \
                     {setting}, got {field:?}",
                    case.case,
                    field["FieldId"]
                );
            }
        }
        expected_paths.sort();
        assert_eq!(
            files.keys().cloned().collect::<Vec<_>>(),
            expected_paths,
            "case {:?}: the archive must hold exactly the campaign's definition and its \
             composed assets",
            case.case
        );
    }
}

#[tokio::test]
async fn a_task_is_read_only_through_the_campaign_it_belongs_to() {
    let emulator = Emulator::new();
    let template = effective_templates()[0].id;
    let case = "a task of one campaign";
    let campaign_id = created_id(&emulator, case, &create_input("exported", template)).await;
    let other_id = created_id(&emulator, case, &create_input("not exported", template)).await;
    let task_id = started_task_id(&emulator, case, &campaign_id, None).await;

    // Every way a well-formed request can name no task of the campaign it authorizes on.
    // The campaign is named by its id and by its ARN, because both forms "resolve to the
    // same stored record".
    let campaign_arn = format!(
        "arn:aws:partnercentral:us-west-2:{}:catalog/{CATALOG}/campaign/{campaign_id}",
        engine::EMULATOR_ACCOUNT_ID
    );
    let reads: &[(&str, &str, &str, &str)] = &[
        (
            "a task of another campaign of the same catalog",
            &other_id,
            &task_id,
            "Campaign asset export task",
        ),
        (
            "a task id nothing minted",
            &campaign_id,
            UNMINTED_TASK_ID,
            "Campaign asset export task",
        ),
        (
            "a campaign this catalog does not hold",
            "camp-zzzzzzzzzzzzz",
            &task_id,
            "Campaign",
        ),
        (
            "a campaign named by an ARN of another account",
            "arn:aws:partnercentral:us-west-2:000000000000:catalog/Sandbox/campaign/camp-aaaaaaaaaaaaa",
            &task_id,
            "Campaign",
        ),
    ];
    for (named, identifier, task, subject) in reads {
        let answered = get_export(&emulator, CATALOG, identifier, task).await;
        assert_refusal(
            named,
            &answered,
            404,
            "ResourceNotFoundException",
            &format!("{subject} {} does not exist.", if *subject == "Campaign" { identifier } else { task }),
        );
    }

    // The same task read through the other catalog names nothing there: a `Catalog` is a
    // different campaign space, so the campaign is what resolves to nothing first.
    let answered = get_export(&emulator, OTHER_CATALOG, &campaign_id, &task_id).await;
    assert_refusal(
        "the other catalog",
        &answered,
        404,
        "ResourceNotFoundException",
        &format!("Campaign {campaign_id} does not exist."),
    );

    // And the read the campaign DOES authorize answers, by id and by ARN alike.
    for identifier in [campaign_id.as_str(), campaign_arn.as_str()] {
        let read = read_task(&emulator, "the campaign that owns it", identifier, &task_id).await;
        assert_eq!(
            read.id, task_id,
            "the read must report the task it was asked for, got {:?}",
            read.id
        );
    }

    // A task is removed with the campaign it belongs to, so every later read of it is
    // answered about the campaign that is gone.
    let deleted = emulator.delete(CATALOG, &campaign_id).await;
    assert_eq!(
        deleted.status,
        200,
        "DeleteCampaign expected 200, got {} with body {}",
        deleted.status,
        deleted.render()
    );
    let answered = get_export(&emulator, CATALOG, &campaign_id, &task_id).await;
    assert_refusal(
        "a task whose campaign was deleted",
        &answered,
        404,
        "ResourceNotFoundException",
        &format!("Campaign {campaign_id} does not exist."),
    );
}

#[tokio::test]
async fn a_repeated_client_token_is_one_export_and_an_archive_is_a_snapshot() {
    let emulator = Emulator::new();
    // A template whose email blueprint draws on two campaign settings, so an update that
    // sets them changes what a LATER export can compose.
    let template = effective_templates()[0];
    let case = "an export repeated under one token";
    let campaign_id = created_id(&emulator, case, &create_input("snapshot", template.id)).await;

    // "Two requests carrying the same token within the dedup window are one request and
    // return the same task id"; a different token is a different request.
    let first = started_task_id(&emulator, case, &campaign_id, Some("tok-export")).await;
    let repeat = start_export(&emulator, CATALOG, &campaign_id, Some("tok-export")).await;
    assert_eq!(
        repeat.status,
        200,
        "the repeat expected 200, got {} with body {}",
        repeat.status,
        repeat.render()
    );
    assert_eq!(
        repeat.output::<StartCampaignAssetExportTaskOutput>(case).id,
        first,
        "a repeat carrying the same ClientToken must report the task the first call started"
    );

    // The campaign gains the settings its email blueprint draws on AFTER the first export
    // was started.
    let updated = emulator
        .update(&UpdateCampaignInput {
            catalog: CATALOG.to_string(),
            campaign_identifier: campaign_id.clone(),
            sender_email: Some("campaigns@partner.example".to_string()),
            partner_address: Some("1 Partner Way, Seattle WA".to_string()),
            privacy_policy_url: Some("https://partner.example/privacy".to_string()),
            ..Default::default()
        })
        .await;
    assert_eq!(
        updated.status,
        200,
        "UpdateCampaign expected 200, got {} with body {}",
        updated.status,
        updated.render()
    );
    let second = started_task_id(&emulator, case, &campaign_id, Some("tok-export-2")).await;
    assert_ne!(
        second, first,
        "a call carrying another ClientToken must start another task"
    );

    // The first task's archive is the campaign as it stood when that task was started, and
    // the second's is the campaign as it stands now.
    let first_read = completed_task(&emulator, "the first export", &campaign_id, &first).await;
    let first_files = archive_files(&emulator, "the first export", &first_read).await;
    let second_read = completed_task(&emulator, "the second export", &campaign_id, &second).await;
    let second_files = archive_files(&emulator, "the second export", &second_read).await;
    assert_eq!(
        manifest_ids(&first_files["campaign.json"], "Assets"),
        Vec::<String>::new(),
        "the archive started before the update must compose no asset blocked on a setting \
         the campaign did not have yet"
    );
    let composed = manifest_ids(&second_files["campaign.json"], "Assets");
    let mut blueprints: Vec<String> = template
        .asset_templates
        .iter()
        .map(|blueprint| blueprint.id.to_string())
        .collect();
    blueprints.sort();
    let mut composed_sorted = composed.clone();
    composed_sorted.sort();
    assert_eq!(
        composed_sorted, blueprints,
        "the archive started after the update must compose every blueprint of {}, got \
         {composed:?}",
        template.id
    );

    // A read is a read: the announced address serves the same archive however often it is
    // fetched, and a second read of the same task mints an address for those same bytes.
    let again = read_task(&emulator, "a second read", &campaign_id, &second).await;
    let again_files = archive_files(&emulator, "a second read", &again).await;
    assert_eq!(
        again_files, second_files,
        "every address a read mints for one task must serve that task's own archive"
    );
}

#[tokio::test]
async fn an_archive_address_serves_nothing_for_a_task_this_store_never_held() {
    let emulator = Emulator::new();
    let case = "an address for a task that was never started";
    let campaign_id = created_id(
        &emulator,
        case,
        &create_input("unminted", effective_templates()[0].id),
    )
    .await;
    let task_id = started_task_id(&emulator, case, &campaign_id, None).await;
    let read = completed_task(&emulator, case, &campaign_id, &task_id).await;
    let url = read
        .download_url
        .as_deref()
        .unwrap_or_else(|| panic!("case {case:?}: a completed task must announce a DownloadUrl"));

    // The address of a task id nothing minted, built by swapping the id in an address this
    // emulator DID hand out, so everything but the task it names still verifies.
    let unminted = url.replace(&task_id, UNMINTED_TASK_ID);
    assert_ne!(
        unminted, url,
        "the announced address must carry the task's own id"
    );
    let answered = emulator.fetch(&unminted).await;
    assert_eq!(
        answered.status,
        404,
        "case {case:?}: an address naming a task this store never held must serve nothing, \
         got {} with body {}",
        answered.status,
        answered.render()
    );

    // And the same path with no SigV4 query presentation at all is not served from this
    // plane either: an archive's only address is a URL this service signed for it.
    let path = state::export_archive_path(&task_id);
    let unsigned = emulator.fetch(&path).await;
    assert_ne!(
        unsigned.status,
        200,
        "case {case:?}: an unsigned address must not serve the archive, got {}",
        unsigned.render()
    );
}
