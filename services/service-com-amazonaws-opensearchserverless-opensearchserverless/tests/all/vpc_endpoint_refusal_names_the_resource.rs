// SPDX-License-Identifier: CC0-1.0

//! How this service NAMES a managed interface endpoint in a refusal, end to end over the
//! wire.
//!
//! Every case drives the real request path through [`crate::collection_lifecycle::call`] —
//! `MultiServiceRouter::dispatch` with `POST /`, `X-Amz-Target:
//! OpenSearchServerless.<Operation>` and an `awsJson1_0` body — so the protocol codec and
//! the handler both take part, exactly as they do for an SDK client.
//!
//! The rule under test: a refusal about an OpenSearch Serverless-managed interface endpoint
//! names the resource by its modelled type name, `VpcEndpoint`
//! (`smithy_query(query="shape", shape="VpcEndpointDetail")`) — never as prose — in the
//! whole of its otherwise fixed text, whichever operation refuses and whichever cause it
//! refuses for.
//!
//! The table spans what the rule generalises over: both writes that refuse on a status
//! (`DeleteVpcEndpoint`, `UpdateVpcEndpoint`), both statuses no write is accepted in
//! (`PENDING`, `DELETING`), the name-already-taken conflict of the create, and the
//! id-addressed refusals of an endpoint nothing holds — the not-found of the delete and the
//! conflict of the update, which models no not-found error.
//!
//! Each row stands up the endpoint it needs and makes its refused call straight afterwards:
//! a transient status is one the clock moves on, so nothing here waits for a status and
//! nothing asserts how long a step took.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};
use crate::vpc_endpoint::{await_active, create_endpoint};

/// The prose spelling no refusal of this service may use for the resource.
const PROSE: &str = "VPC endpoint";

/// A well-formed `VpcEndpointId` (`^vpce-[0-9a-z]*$`) nothing ever minted.
const UNMINTED_ID: &str = "vpce-00000000000000000";

/// The name the endpoint a row stands up carries, and the VPC it is placed in — one VPC
/// holds at most one managed endpoint, and each row has an emulator of its own.
const ENDPOINT_NAME: &str = "named-endpoint";
const VPC_ID: &str = "vpc-0123456789abcdef0";

/// What a row needs to be stored before it makes its refused call.
#[derive(Clone, Copy, Debug)]
enum Setup {
    /// Nothing: the row addresses an id nothing holds.
    Nothing,
    /// One endpoint, left in the `PENDING` status its create reports.
    Pending,
    /// One settled endpoint whose deletion has been accepted, so it reads `DELETING`.
    Deleting,
}

impl Setup {
    /// Store what this row needs, answering the id of the endpoint it left, if any.
    async fn stand_up(self, router: &MultiServiceRouter, case: &str) -> Option<String> {
        match self {
            Setup::Nothing => None,
            Setup::Pending => Some(created_endpoint(router, case).await),
            Setup::Deleting => {
                let id = created_endpoint(router, case).await;
                // A delete is accepted from `ACTIVE` or `FAILED` only, so the endpoint is
                // settled before its deletion is asked for.
                await_active(router, case, &id).await;
                let (status, code, answer) = call(
                    router,
                    "DeleteVpcEndpoint",
                    json!({ "id": &id, "clientToken": "the-accepted-deletes-token" }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case}: expected the delete accepted, got {status} {code} with {answer}"
                );
                Some(id)
            }
        }
    }
}

/// Create the one endpoint a row stands up, answering its minted id.
async fn created_endpoint(router: &MultiServiceRouter, case: &str) -> String {
    let detail = create_endpoint(
        router,
        case,
        json!({
            "name": ENDPOINT_NAME,
            "vpcId": VPC_ID,
            "subnetIds": ["subnet-1a2b3c4d"],
        }),
    )
    .await;
    text(&detail, "id")
}

/// One row: what it stores, the call it then makes, and the refusal that call must state.
struct Row {
    case: &'static str,
    setup: Setup,
    operation: &'static str,
    /// The request, with `"id"` filled in from the endpoint the row stood up when it has
    /// one.
    request: Value,
    code: &'static str,
    message: String,
}

#[tokio::test]
async fn every_refusal_about_an_endpoint_names_it_as_vpc_endpoint() {
    let not_deletable =
        "VpcEndpoint cannot be deleted because it is not in 'ACTIVE' or 'FAILED' status."
            .to_string();
    let not_updatable =
        "VpcEndpoint cannot be updated because it is not in 'ACTIVE' or 'FAILED' status."
            .to_string();
    let rows: Vec<Row> = vec![
        Row {
            case: "a delete of an endpoint still being brought up",
            setup: Setup::Pending,
            operation: "DeleteVpcEndpoint",
            request: json!({}),
            code: "ConflictException",
            message: not_deletable.clone(),
        },
        Row {
            case: "a delete of an endpoint already being deleted, under another clientToken",
            setup: Setup::Deleting,
            operation: "DeleteVpcEndpoint",
            request: json!({ "clientToken": "another-delete-token" }),
            code: "ConflictException",
            message: not_deletable,
        },
        Row {
            case: "an update of an endpoint still being brought up",
            setup: Setup::Pending,
            operation: "UpdateVpcEndpoint",
            request: json!({ "addSubnetIds": ["subnet-22222222"] }),
            code: "ConflictException",
            message: not_updatable.clone(),
        },
        Row {
            case: "an update of an endpoint already being deleted",
            setup: Setup::Deleting,
            operation: "UpdateVpcEndpoint",
            request: json!({ "addSubnetIds": ["subnet-22222222"] }),
            code: "ConflictException",
            message: not_updatable,
        },
        Row {
            case: "a create whose name an endpoint already holds",
            setup: Setup::Pending,
            operation: "CreateVpcEndpoint",
            request: json!({
                "name": ENDPOINT_NAME,
                "vpcId": "vpc-5e4d3c2b",
                "subnetIds": ["subnet-1a2b3c4d"],
            }),
            code: "ConflictException",
            message: format!("A VpcEndpoint with name '{ENDPOINT_NAME}' already exists."),
        },
        Row {
            case: "a delete addressing an id nothing holds",
            setup: Setup::Nothing,
            operation: "DeleteVpcEndpoint",
            request: json!({ "id": UNMINTED_ID }),
            code: "ResourceNotFoundException",
            message: format!("VpcEndpoint with ID '{UNMINTED_ID}' cannot be found."),
        },
        Row {
            case: "an update addressing an id nothing holds",
            setup: Setup::Nothing,
            operation: "UpdateVpcEndpoint",
            request: json!({ "id": UNMINTED_ID, "addSubnetIds": ["subnet-22222222"] }),
            code: "ConflictException",
            message: format!("The VpcEndpoint with Id '{UNMINTED_ID}' is not exist."),
        },
    ];

    for row in &rows {
        // One emulator per row, so each row is answered only out of what it stored itself
        // and the endpoint it stands up is the one its call addresses.
        let router = emulator();
        let stored = row.setup.stand_up(&router, row.case).await;
        let mut request = row.request.clone();
        // Every addressed row is addressed by `id`; the create addresses no stored endpoint
        // (its conflict is about the name it asks for), so it is left as written.
        if let Some(id) = stored.filter(|_| row.operation != "CreateVpcEndpoint") {
            request["id"] = json!(id);
        }

        let (status, code, answer) = call(&router, row.operation, request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, row.code),
            "case {}: expected {CLIENT_ERROR} {}, got {status} {code} with {answer}",
            row.case,
            row.code
        );
        let message = text(&answer, "message");
        assert_eq!(
            message, row.message,
            "case {}: expected {:?}, got {answer}",
            row.case, row.message
        );
        assert!(
            !message.contains(PROSE),
            "case {}: expected the resource named as VpcEndpoint rather than {PROSE:?}, got {answer}",
            row.case
        );
    }
}
