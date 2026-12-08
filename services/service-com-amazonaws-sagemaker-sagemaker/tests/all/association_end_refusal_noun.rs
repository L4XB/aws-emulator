// SPDX-License-Identifier: CC0-1.0

//! WHOSE noun a lineage not-found sentence carries: the OPERATION's, not the ARN's.
//!
//! RULE: a lineage refusal about an ARN that resolves to no entity is worded by the
//! operation that states it. `AddAssociation` resolves an ARN as one END OF AN EDGE — a
//! resource the account either holds or does not — and reports it with the KIND-AGNOSTIC
//! noun `Resource`, at either end and for every entity kind an `AssociationEntityArn`
//! admits. `QueryLineage` ASKS ABOUT ONE ENTITY and names the entity type of the kind the
//! same ARN carries. So ONE ARN is refused by TWO nouns, depending on which operation was
//! asked.
//!
//! The rows differ along what the rule generalises over: the entity kind the ARN names (all
//! five), how the ARN came to resolve to nothing (never created, created and then deleted,
//! and an ARN of another account, partition or Region — one no resource of this account can
//! be addressed by at all), and, for the edge, which end carried it. Every case goes over
//! the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`) through the same
//! router a client reaches.

use serde_json::json;

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::lineage_entity_noun_in_refusals::{
    arn_of, association_end_sentence, create_entity, KINDS,
};

/// The Region every request in this suite signs for.
const REGION: &str = "us-east-1";

/// Require that `AddAssociation` refuses the edge whose unresolvable end is `absent` with
/// the END-OF-EDGE sentence, and records nothing.
async fn assert_edge_refusal(emulator: &Emulator, case: &str, source: &str, destination: &str, absent: &str) {
    let (status, parsed) = emulator
        .call_in(
            REGION,
            "AddAssociation",
            &json!({ "SourceArn": source, "DestinationArn": destination }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an end naming no entity must be refused, got {status} with {parsed}"
    );
    assert_eq!(
        error_code(&parsed),
        "ResourceNotFound",
        "case {case:?}: expected ResourceNotFound, got {parsed}"
    );
    assert_eq!(
        message(&parsed),
        association_end_sentence(absent),
        "case {case:?}: expected {:?}, got {parsed}",
        association_end_sentence(absent)
    );

    // The refusal recorded no edge: the destination lists no association at all.
    let (status, listed) = emulator
        .call_in(
            REGION,
            "ListAssociations",
            &json!({ "DestinationArn": destination }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status} with {listed}"
    );
    assert_eq!(
        listed
            .get("AssociationSummaries")
            .and_then(|summaries| summaries.as_array())
            .map(Vec::len),
        Some(0),
        "case {case:?}: a refused add must record nothing, got {listed}"
    );
}

/// The kind-agnostic noun is what an unresolvable END OF AN EDGE is reported by, whichever
/// kind it names, whichever end carried it and however it came to resolve to nothing.
#[tokio::test]
async fn an_unresolvable_edge_end_is_reported_by_the_kind_agnostic_noun() {
    let emulator = Emulator::new();

    // One stored end, so every row has an end that DOES resolve and the refusal is about
    // the other one.
    let stored = create_entity(&emulator, REGION, &KINDS[0], "edge-end-present").await;

    for kind in KINDS {
        // Rows: how the ARN came to name nothing. The deleted one is created first, so the
        // row proves the refusal is about the STORE and not about the ARN's shape.
        let name = format!("edgeend{}", kind.segment.replace('-', ""));
        let created = create_entity(&emulator, REGION, kind, &name).await;
        let mut unresolvable = vec![("never-created", arn_of(REGION, kind, ACCOUNT, "aws", "never-created"))];
        unresolvable.push((
            "another-account",
            arn_of(REGION, kind, "210987654321", "aws", "foreign-account"),
        ));
        unresolvable.push((
            "another-partition",
            arn_of(REGION, kind, ACCOUNT, "aws-us-gov", "foreign-partition"),
        ));
        unresolvable.push((
            "another-region",
            arn_of("eu-west-2", kind, ACCOUNT, "aws", "foreign-region"),
        ));

        for (reason, absent) in &unresolvable {
            for (position, source, destination) in [
                ("as-source", absent.clone(), stored.clone()),
                ("as-destination", stored.clone(), absent.clone()),
            ] {
                let case = format!("{}-{reason}-{position}", kind.segment);
                assert_edge_refusal(&emulator, &case, &source, &destination, absent).await;
            }
        }

        // And the same ARN while it IS stored: the edge is recorded, so the rows above are
        // about resolution and not about this kind being refusable at all.
        let (status, recorded) = emulator
            .call_in(
                REGION,
                "AddAssociation",
                &json!({ "SourceArn": created, "DestinationArn": stored }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {}-stored: a stored end must be recorded, got {status} with {recorded}",
            kind.segment
        );
        let (status, released) = emulator
            .call_in(
                REGION,
                "DeleteAssociation",
                &json!({ "SourceArn": created, "DestinationArn": stored }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {}-stored: the edge must be releasable, got {status} with {released}",
            kind.segment
        );
    }
}

/// ONE ARN, TWO nouns: the edge's end reports the kind-agnostic noun while the lineage
/// query's start reports the kind the same ARN carries — the noun is the operation's.
#[tokio::test]
async fn one_unresolvable_arn_is_worded_by_the_operation_that_was_asked() {
    let emulator = Emulator::new();
    let stored = create_entity(&emulator, REGION, &KINDS[0], "two-nouns-present").await;

    for kind in KINDS {
        let absent = arn_of(REGION, kind, ACCOUNT, "aws", "two-nouns-absent");
        let case = format!("{}-two-nouns", kind.segment);
        assert_edge_refusal(&emulator, &case, &absent, &stored, &absent).await;

        let (status, parsed) = emulator
            .call_in(REGION, "QueryLineage", &json!({ "StartArns": [&absent] }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a start naming no entity must be refused, got {status} with {parsed}"
        );
        assert_eq!(
            message(&parsed),
            format!("{} '{absent}' does not exist.", kind.noun),
            "case {case:?}: the query names the ARN's own kind, got {parsed}"
        );
    }
}
