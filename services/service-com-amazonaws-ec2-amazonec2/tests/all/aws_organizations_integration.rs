// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the Amazon EC2 integration with AWS Organizations —
//! `EnableAwsOrganizationsManagement`, `DisableAwsOrganizationsManagement`,
//! `EnableAwsOrganizationsFeature`, `DisableAwsOrganizationsFeature` and
//! `GetAwsOrganizationsFeatureState` — driven over the wire the service speaks (`ec2Query`,
//! through [`super::ec2_query`]).
//!
//! The rule under test: **THE INTEGRATION IS AN ACCOUNT SETTING OF A REGION, AT TWO LEVELS,
//! AND EACH LEVEL IS READ BACK OUT OF WHAT THE WRITER STORED.** In detail:
//!
//! 1. ROUND TRIP: a feature is `enabled` in a Region exactly when something enabled it there
//!    and nothing has disabled it since — "no feature is enabled by default"
//!    (`EnableAwsOrganizationsManagement`) — and `GetAwsOrganizationsFeatureState` reports that
//!    state together with the feature it was asked about;
//! 2. THE FEATURES AN ENABLE NAMES: "to enable image organization path stamping in the same
//!    call, pass `image-organization-path-stamping` in the `Features` parameter", so an enable
//!    that names features turns them on with the integration and one that names none turns on
//!    the integration alone;
//! 3. THE ORDER THE TWO LEVELS GO IN: "you must first turn on the integration with
//!    `EnableAwsOrganizationsManagement`" (`EnableAwsOrganizationsFeature`), and "you must
//!    first disable every feature of the integration with `DisableAwsOrganizationsFeature`.
//!    While any feature is enabled, this operation returns `OperationNotPermitted`"
//!    (`DisableAwsOrganizationsManagement`) — and a refused call stores nothing;
//! 4. PER REGION: "feature enablement is per Region, so enable the feature in each Region
//!    where you want it to apply", so a Region reports only what was enabled in IT;
//! 5. THE CATALOG: a `Feature` outside the modelled `AwsOrganizationsFeature` value set is
//!    refused before any handler runs, with the refusal naming the one word the catalog holds,
//!    and stores nothing;
//! 6. `DryRun` performs nothing and is answered 412 `DryRunOperation`;
//! 7. THE STAMP: "Amazon EC2 records the path when the owning account creates the AMI, if the
//!    account's organization has image organization path stamping enabled in that Amazon Web
//!    Services Region" (`Image$OwnerOrganizationPaths`) — and the path is the owning account's
//!    ORGANIZATION path, which AWS Organizations owns. This suite mounts EC2 alone, so no
//!    organization is reachable from it: that is the owner with no path to record, and an AMI
//!    created here carries none whether or not stamping is on. The other half — the path an
//!    AMI records once the account's organization exists — is pinned by this crate's
//!    [`super::image_organization_path_stamping`], which mounts the service that OWNS
//!    organizations beside this one.
//!
//! Each table row is a distinct input along what its rule generalises over: the history behind
//! the Region (nothing, the integration alone, the integration with features, a feature
//! enabled afterwards, a feature disabled again, a repeated enable), the Region the call was
//! signed for, which operation carries the feature, and the shape of the word the request sends
//! for it. No row is the specification.

use ec2::state::{
    AWS_ORGANIZATIONS_FEATURE_DISABLED, AWS_ORGANIZATIONS_FEATURE_ENABLED,
    AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING, DRY_RUN_OPERATION,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{Param, param};

/// Regions spanning the partitions and the naming shapes a Region name takes, so no assertion
/// below is a property of one Region string.
const REGIONS: [&str; 4] = ["us-west-2", "eu-central-1", "ap-southeast-1", "us-gov-west-1"];

/// The HTTP status EC2 answers a refusal about the request with.
const REFUSAL_STATUS: u16 = 400;

/// The HTTP status `DryRunOperation` carries.
const DRY_RUN_STATUS: u16 = 412;

/// EC2's code for a request whose order of operations forbids it.
const OPERATION_NOT_PERMITTED: &str = "OperationNotPermitted";

/// EC2's code for a value outside what a parameter accepts, which the request walk refuses a
/// word outside a modelled enum's value set with.
const VALUE_OUTSIDE_THE_CATALOG: &str = "ValidationError";

/// The sentence EC2 refuses a feature of an integration that is not turned on with. Spelled
/// out here rather than read from the crate, because the wording IS the requirement.
const MANAGEMENT_NOT_ENABLED_MESSAGE: &str =
    "The Amazon EC2 integration with Amazon Web Services Organizations is not enabled for this \
     Region. Call EnableAwsOrganizationsManagement first.";

/// The sentence EC2 refuses a disable of the integration with while a feature is still enabled.
const FEATURES_STILL_ENABLED_MESSAGE: &str =
    "The Amazon EC2 integration with Amazon Web Services Organizations still has features \
     enabled for this Region. Call DisableAwsOrganizationsFeature for each enabled feature \
     first.";

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call of `action` in `region`, with whatever extra parameters the case needs.
async fn op(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    extra: &[Param],
) -> (u16, String) {
    call(router, region, action, extra).await
}

/// One `Feature.N` form field list, as `EnableAwsOrganizationsManagement` takes it (the list's
/// member is spelled `Feature` on the wire).
fn feature_list(features: &[&str]) -> Vec<Param> {
    features
        .iter()
        .enumerate()
        .map(|(index, feature)| param(&format!("Feature.{}", index + 1), feature))
        .collect()
}

/// How a Region reached the state a case starts from: the sequence of calls behind it.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// `EnableAwsOrganizationsManagement`, with the features the call names.
    EnableManagement(&'static [&'static str]),
    /// `DisableAwsOrganizationsManagement`.
    DisableManagement,
    /// `EnableAwsOrganizationsFeature` for the stamping feature.
    EnableFeature,
    /// `DisableAwsOrganizationsFeature` for the stamping feature.
    DisableFeature,
}

/// Run `history` in `region`, asserting each call was served, so a case starts from the state
/// it names.
async fn run_history(router: &MultiServiceRouter, case: &str, region: &str, history: &[Step]) {
    for (index, step) in history.iter().enumerate() {
        let (status, body) = match step {
            Step::EnableManagement(features) => {
                op(
                    router,
                    region,
                    "EnableAwsOrganizationsManagement",
                    &feature_list(features),
                )
                .await
            }
            Step::DisableManagement => {
                op(router, region, "DisableAwsOrganizationsManagement", &[]).await
            }
            Step::EnableFeature => {
                op(
                    router,
                    region,
                    "EnableAwsOrganizationsFeature",
                    &[param(
                        "Feature",
                        AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
                    )],
                )
                .await
            }
            Step::DisableFeature => {
                op(
                    router,
                    region,
                    "DisableAwsOrganizationsFeature",
                    &[param(
                        "Feature",
                        AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
                    )],
                )
                .await
            }
        };
        assert_eq!(
            status, 200,
            "case {case:?} history step {index} ({step:?}) in {region}: expected HTTP 200, \
             got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?} history step {index} ({step:?}) in {region}: expected the call to \
             answer return=true, got {body}"
        );
    }
}

/// The state `GetAwsOrganizationsFeatureState` reports for the stamping feature in `region`,
/// asserting the read was served and answered the feature it was asked about.
async fn reported_state(router: &MultiServiceRouter, case: &str, region: &str) -> String {
    let (status, body) = op(
        router,
        region,
        "GetAwsOrganizationsFeatureState",
        &[param(
            "Feature",
            AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
        )],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAwsOrganizationsFeatureState in {region}, \
         got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "feature").as_deref(),
        Some(AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING),
        "case {case:?}: expected the read to answer the feature it was asked about, got {body}"
    );
    element(&body, "state")
        .unwrap_or_else(|| panic!("case {case:?}: expected a state in {body}"))
}

/// RULES 1 and 2: the state a Region reports is what its history stored, and nothing else.
#[tokio::test]
async fn the_feature_state_a_region_reports_is_what_its_history_stored() {
    /// One row: the calls behind the Region, and the state the feature must then report.
    struct Row {
        case: &'static str,
        history: &'static [Step],
        expected: &'static str,
    }
    const STAMPING: &str = AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING;
    let rows = [
        Row {
            case: "a Region nothing has touched",
            history: &[],
            expected: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "the integration alone, naming no feature",
            history: &[Step::EnableManagement(&[])],
            expected: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "the integration turned on with the feature in the same call",
            history: &[Step::EnableManagement(&[STAMPING])],
            expected: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
        Row {
            case: "the integration, then the feature on its own",
            history: &[Step::EnableManagement(&[]), Step::EnableFeature],
            expected: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
        Row {
            case: "the feature enabled and disabled again",
            history: &[
                Step::EnableManagement(&[]),
                Step::EnableFeature,
                Step::DisableFeature,
            ],
            expected: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "the feature enabled twice over",
            history: &[
                Step::EnableManagement(&[STAMPING]),
                Step::EnableFeature,
                Step::EnableFeature,
            ],
            expected: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
        Row {
            case: "a repeated enable of the integration keeps the feature it had",
            history: &[
                Step::EnableManagement(&[STAMPING]),
                Step::EnableManagement(&[]),
            ],
            expected: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
        Row {
            case: "the integration turned off after every feature was",
            history: &[
                Step::EnableManagement(&[STAMPING]),
                Step::DisableFeature,
                Step::DisableManagement,
            ],
            expected: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "the integration turned on again after being turned off",
            history: &[
                Step::EnableManagement(&[STAMPING]),
                Step::DisableFeature,
                Step::DisableManagement,
                Step::EnableManagement(&[]),
            ],
            expected: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
    ];

    for Row {
        case,
        history,
        expected,
    } in rows
    {
        let router = emulator();
        let region = REGIONS[0];
        run_history(&router, case, region, history).await;
        let reported = reported_state(&router, case, region).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the feature to report {expected}, got {reported}"
        );
    }
}

/// RULE 3: the two levels have an order, each half of it refused `OperationNotPermitted`, and
/// a refused call stores nothing.
#[tokio::test]
async fn the_order_the_two_levels_go_in_is_enforced() {
    // A feature cannot be enabled before the integration is, whichever history left the Region
    // with the integration off.
    let histories: [(&str, &[Step]); 3] = [
        ("a Region nothing has touched", &[]),
        (
            "a Region whose integration was turned off again",
            &[Step::EnableManagement(&[]), Step::DisableManagement],
        ),
        (
            "a Region whose integration was turned off after its feature was",
            &[
                Step::EnableManagement(&[AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING]),
                Step::DisableFeature,
                Step::DisableManagement,
            ],
        ),
    ];
    for (case, history) in histories {
        let router = emulator();
        let region = REGIONS[1];
        run_history(&router, case, region, history).await;

        let (status, body) = op(
            &router,
            region,
            "EnableAwsOrganizationsFeature",
            &[param(
                "Feature",
                AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
            )],
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS} enabling a feature before the \
             integration, got {status} with body {body}"
        );
        assert_eq!(
            (error_code(&body), error_message(&body)),
            (
                OPERATION_NOT_PERMITTED.to_string(),
                MANAGEMENT_NOT_ENABLED_MESSAGE.to_string()
            ),
            "case {case:?}: expected the order refusal, got {body}"
        );
        let reported = reported_state(&router, case, region).await;
        assert_eq!(
            reported, AWS_ORGANIZATIONS_FEATURE_DISABLED,
            "case {case:?}: expected the refused enable to store nothing, got {reported}"
        );
    }

    // The integration cannot be turned off while a feature of it is enabled, whichever call
    // enabled that feature.
    let enabled_by: [(&str, &[Step]); 2] = [
        (
            "a feature enabled with the integration",
            &[Step::EnableManagement(&[
                AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
            ])],
        ),
        (
            "a feature enabled on its own afterwards",
            &[Step::EnableManagement(&[]), Step::EnableFeature],
        ),
    ];
    for (case, history) in enabled_by {
        let router = emulator();
        let region = REGIONS[2];
        run_history(&router, case, region, history).await;

        let (status, body) = op(&router, region, "DisableAwsOrganizationsManagement", &[]).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS} disabling the integration with a \
             feature still enabled, got {status} with body {body}"
        );
        assert_eq!(
            (error_code(&body), error_message(&body)),
            (
                OPERATION_NOT_PERMITTED.to_string(),
                FEATURES_STILL_ENABLED_MESSAGE.to_string()
            ),
            "case {case:?}: expected the order refusal, got {body}"
        );
        let reported = reported_state(&router, case, region).await;
        assert_eq!(
            reported, AWS_ORGANIZATIONS_FEATURE_ENABLED,
            "case {case:?}: expected the refused disable to leave the feature enabled, \
             got {reported}"
        );

        // With the feature disabled first, the same call is served, and the feature of a
        // Region with no integration is already in the state a disable asks for: asking again
        // is served too.
        run_history(&router, case, region, &[Step::DisableFeature]).await;
        run_history(&router, case, region, &[Step::DisableManagement]).await;
        run_history(&router, case, region, &[Step::DisableFeature]).await;
        let reported = reported_state(&router, case, region).await;
        assert_eq!(
            reported, AWS_ORGANIZATIONS_FEATURE_DISABLED,
            "case {case:?}: expected the feature to report disabled afterwards, got {reported}"
        );
    }
}

/// RULE 4: the integration and its features are held per Region, so a Region reports only what
/// was enabled in it.
#[tokio::test]
async fn each_region_holds_its_own_integration() {
    for enabled_in in REGIONS {
        let case = format!("the feature enabled in {enabled_in} alone");
        let router = emulator();
        run_history(
            &router,
            &case,
            enabled_in,
            &[Step::EnableManagement(&[
                AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
            ])],
        )
        .await;

        for region in REGIONS {
            let expected = if region == enabled_in {
                AWS_ORGANIZATIONS_FEATURE_ENABLED
            } else {
                AWS_ORGANIZATIONS_FEATURE_DISABLED
            };
            let reported = reported_state(&router, &case, region).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {region} to report {expected}, got {reported}"
            );
        }

        // The integration is per Region too: another Region cannot enable a feature on an
        // integration it has not turned on itself.
        let elsewhere = REGIONS
            .into_iter()
            .find(|region| *region != enabled_in)
            .expect("the table holds more than one Region");
        let (status, body) = op(
            &router,
            elsewhere,
            "EnableAwsOrganizationsFeature",
            &[param(
                "Feature",
                AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING,
            )],
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected {elsewhere} to refuse the feature, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            OPERATION_NOT_PERMITTED,
            "case {case:?}: expected the order refusal in {elsewhere}, got {body}"
        );
    }
}

/// How one case sends a feature word: the operation that carries it, and the form fields
/// that put the word in that operation's own member.
type FeatureCarrier = (&'static str, fn(&str) -> Vec<Param>);

/// RULE 5: a word outside the modelled catalog is refused, whichever member carries it, and
/// stores nothing.
#[tokio::test]
async fn a_feature_outside_the_catalog_is_refused() {
    // Values differing along what makes them no catalog member: the empty word, a case
    // variant, a truncation, a longer word, a spelling with other separators, and an unknown
    // feature.
    let values = [
        "",
        "IMAGE-ORGANIZATION-PATH-STAMPING",
        "image-organization-path-stampin",
        "image-organization-path-stamping-v2",
        "image_organization_path_stamping",
        "some-other-feature",
    ];
    // Every member that carries a feature: the three operations whose `Feature` is a single
    // `@required` enum member, and the list `EnableAwsOrganizationsManagement` takes.
    let carriers: [FeatureCarrier; 4] = [
        ("EnableAwsOrganizationsFeature", |value| {
            vec![param("Feature", value)]
        }),
        ("DisableAwsOrganizationsFeature", |value| {
            vec![param("Feature", value)]
        }),
        ("GetAwsOrganizationsFeatureState", |value| {
            vec![param("Feature", value)]
        }),
        ("EnableAwsOrganizationsManagement", |value| {
            feature_list(&[value])
        }),
    ];

    for value in values {
        for (action, params) in carriers {
            let case = format!("{action} with Feature={value:?}");
            let router = emulator();
            let region = REGIONS[3];
            // The integration is on, so nothing but the value itself can refuse the call.
            run_history(&router, &case, region, &[Step::EnableManagement(&[])]).await;

            let (status, body) = op(&router, region, action, &params(value)).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                VALUE_OUTSIDE_THE_CATALOG,
                "case {case:?}: expected {VALUE_OUTSIDE_THE_CATALOG}, got {body}"
            );
            // Whichever member carried it, the refusal names the one word the catalog holds:
            // every modelled `AwsOrganizationsFeature` member, in a single member or in the
            // enable's list, is checked against the model's value set before any handler runs.
            let message = error_message(&body);
            assert!(
                message.contains(AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING),
                "case {case:?}: expected the refusal to name the catalog, got {message:?}"
            );
            let reported = reported_state(&router, &case, region).await;
            assert_eq!(
                reported, AWS_ORGANIZATIONS_FEATURE_DISABLED,
                "case {case:?}: expected the refused call to store nothing, got {reported}"
            );
        }
    }
}

/// RULE 6: `DryRun` performs nothing and is answered 412 `DryRunOperation`, on every operation
/// of the integration and whichever state the Region is in.
#[tokio::test]
async fn a_dry_run_performs_nothing() {
    /// One row: the history behind the Region, the call made as a dry run, and the state the
    /// feature must still report afterwards.
    struct Row {
        case: &'static str,
        history: &'static [Step],
        action: &'static str,
        feature: bool,
        expected_after: &'static str,
    }
    const STAMPING: &str = AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING;
    let rows = [
        Row {
            case: "enabling the integration",
            history: &[],
            action: "EnableAwsOrganizationsManagement",
            feature: false,
            expected_after: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "enabling a feature",
            history: &[Step::EnableManagement(&[])],
            action: "EnableAwsOrganizationsFeature",
            feature: true,
            expected_after: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "disabling a feature",
            history: &[Step::EnableManagement(&[STAMPING])],
            action: "DisableAwsOrganizationsFeature",
            feature: true,
            expected_after: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
        Row {
            case: "disabling the integration",
            history: &[Step::EnableManagement(&[])],
            action: "DisableAwsOrganizationsManagement",
            feature: false,
            expected_after: AWS_ORGANIZATIONS_FEATURE_DISABLED,
        },
        Row {
            case: "reading a feature's state",
            history: &[Step::EnableManagement(&[STAMPING])],
            action: "GetAwsOrganizationsFeatureState",
            feature: true,
            expected_after: AWS_ORGANIZATIONS_FEATURE_ENABLED,
        },
    ];

    for Row {
        case,
        history,
        action,
        feature,
        expected_after,
    } in rows
    {
        let router = emulator();
        let region = REGIONS[0];
        run_history(&router, case, region, history).await;

        let mut params = vec![param("DryRun", "true")];
        if feature {
            params.push(param("Feature", STAMPING));
        }
        let (status, body) = op(&router, region, action, &params).await;
        assert_eq!(
            status, DRY_RUN_STATUS,
            "case {case:?}: expected HTTP {DRY_RUN_STATUS} from a dry-run {action}, \
             got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            DRY_RUN_OPERATION,
            "case {case:?}: expected {DRY_RUN_OPERATION}, got {body}"
        );
        let reported = reported_state(&router, case, region).await;
        assert_eq!(
            reported, expected_after,
            "case {case:?}: expected the dry run to change nothing, got {reported}"
        );
    }
}

/// One `RegisterImage` of an instance store-backed AMI named `name` in `region`, answering the
/// AMI id it minted.
async fn register_image(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> String {
    let (status, body) = op(
        router,
        region,
        "RegisterImage",
        &[param("Name", name), param("RootDeviceName", "/dev/sda1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from RegisterImage in {region}, got {status} with \
         body {body}"
    );
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: expected an imageId in {body}"))
}

/// The `<path>` elements `DescribeImages` reports for `image_id` — the organization paths the
/// AMI recorded, which is none at all for an AMI created with no path.
async fn reported_organization_paths(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    image_id: &str,
) -> Vec<String> {
    let (status, body) = op(
        router,
        region,
        "DescribeImages",
        &[param("ImageId.1", image_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeImages in {region}, got {status} with \
         body {body}"
    );
    assert_eq!(
        element(&body, "imageId").as_deref(),
        Some(image_id),
        "case {case:?}: expected the describe to report {image_id}, got {body}"
    );
    elements(&body, "path")
}

/// RULE 7, this crate's half: the stamp is the OWNER's organization path, and an owner that
/// belongs to no organization has none to record — so an AMI created with EC2 mounted alone
/// carries no path whether or not stamping is enabled in the Region it was created in.
#[tokio::test]
async fn an_ami_records_no_organization_path_without_an_organization() {
    /// One row: the history behind the Region the AMI is created in, and the AMI's name.
    struct Row {
        case: &'static str,
        history: &'static [Step],
        name: &'static str,
    }
    const STAMPING: &str = AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING;
    let rows = [
        Row {
            case: "stamping never enabled",
            history: &[],
            name: "ami-without-the-feature",
        },
        Row {
            case: "the integration on, stamping off",
            history: &[Step::EnableManagement(&[])],
            name: "ami-with-the-integration-only",
        },
        Row {
            case: "stamping enabled, but the owner is in no organization",
            history: &[Step::EnableManagement(&[STAMPING])],
            name: "ami-with-stamping-on",
        },
        Row {
            case: "stamping enabled and disabled again",
            history: &[
                Step::EnableManagement(&[STAMPING]),
                Step::DisableFeature,
            ],
            name: "ami-after-stamping-was-turned-off",
        },
    ];

    for Row {
        case,
        history,
        name,
    } in rows
    {
        let router = emulator();
        let region = REGIONS[0];
        run_history(&router, case, region, history).await;
        let image_id = register_image(&router, case, region, name).await;
        let paths = reported_organization_paths(&router, case, region, &image_id).await;
        assert!(
            paths.is_empty(),
            "case {case:?}: expected the AMI to record no organization path, got {paths:?}"
        );
    }
}
