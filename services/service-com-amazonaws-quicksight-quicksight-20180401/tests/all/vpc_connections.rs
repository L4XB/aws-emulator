// SPDX-License-Identifier: CC0-1.0

//! Verify placement and cleanup through EC2 independently of the QuickSight store.
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;

const REGION: &str = "us-east-1";
const ROOT: &str = "/accounts/000000000000/vpc-connections";

struct Site {
    router: MultiServiceRouter,
    local: EmbeddedEmulator,
    ec2: aws_sdk_ec2::Client,
    vpc: String,
    first: String,
    second: String,
    group: String,
}

async fn subnet(ec2: &aws_sdk_ec2::Client, vpc: &str, cidr: &str, zone: &str) -> String {
    ec2.create_subnet()
        .vpc_id(vpc)
        .cidr_block(cidr)
        .availability_zone(zone)
        .send()
        .await
        .unwrap()
        .subnet()
        .unwrap()
        .subnet_id()
        .unwrap()
        .to_string()
}

async fn group(ec2: &aws_sdk_ec2::Client, vpc: &str, name: &str) -> String {
    ec2.create_security_group()
        .group_name(name)
        .description("Reporting network")
        .vpc_id(vpc)
        .send()
        .await
        .unwrap()
        .group_id()
        .unwrap()
        .to_string()
}

async fn vpc(ec2: &aws_sdk_ec2::Client, cidr: &str) -> String {
    ec2.create_vpc()
        .cidr_block(cidr)
        .send()
        .await
        .unwrap()
        .vpc()
        .unwrap()
        .vpc_id()
        .unwrap()
        .to_string()
}

impl Site {
    async fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_quicksight_quicksight_20180401::EmulatedService::new(
                engine.clone(),
            ),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            engine,
        ));
        let local = EmbeddedEmulator::from_router(router.clone());
        let config = aws_sdk_ec2::Config::builder()
            .behavior_version(aws_sdk_ec2::config::BehaviorVersion::latest())
            .region(aws_sdk_ec2::config::Region::new(REGION))
            .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
            .http_client(local.http_client())
            .credentials_provider(local.aws_credentials_provider())
            .retry_config(aws_sdk_ec2::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_ec2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        let ec2 = aws_sdk_ec2::Client::from_conf(config);
        let vpc = vpc(&ec2, "10.120.0.0/16").await;
        let first = subnet(&ec2, &vpc, "10.120.1.0/24", "us-east-1a").await;
        let second = subnet(&ec2, &vpc, "10.120.2.0/24", "us-east-1b").await;
        let group = group(&ec2, &vpc, "reporting").await;
        Self {
            router,
            local,
            ec2,
            vpc,
            first,
            second,
            group,
        }
    }

    fn definition(&self, id: &str) -> Value {
        json!({"VPCConnectionId":id,"Name":"Private analytics","RoleArn":"arn:aws:iam::000000000000:role/reporting",
               "SecurityGroupIds":[self.group],"SubnetIds":[self.first,self.second]})
    }

    async fn call(&self, method: &str, path: &str, payload: Value, status: u16) -> Value {
        let host = format!("quicksight.{REGION}.amazonaws.com");
        let body = if payload.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(&payload).unwrap()
        };
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", "application/json")
            .body(body)
            .unwrap();
        service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            "quicksight",
            REGION,
            &self.local,
        )
        .await
        .unwrap();
        let reply = self.router.dispatch(request.map(bytes::Bytes::from)).await;
        let doc = serde_json::from_slice(reply.body()).unwrap_or(Value::Null);
        assert_eq!(reply.status().as_u16(), status, "{method} {path}: {doc}");
        doc
    }

    async fn interfaces(&self) -> Vec<aws_sdk_ec2::types::NetworkInterface> {
        self.ec2
            .describe_network_interfaces()
            .send()
            .await
            .unwrap()
            .network_interfaces()
            .iter()
            .filter(|nic| nic.vpc_id() == Some(self.vpc.as_str()))
            .cloned()
            .collect()
    }
}

#[tokio::test]
async fn placement_is_readable_in_ec2_and_delete_releases_only_this_connection() {
    let site = Site::new().await;
    let input = site.definition("north");
    let path = format!("{ROOT}/north");
    let created = site.call("POST", ROOT, input.clone(), 200).await;
    assert_eq!(created["CreationStatus"], "CREATION_SUCCESSFUL");
    site.call("POST", ROOT, input.clone(), 409).await;
    let reply = site.call("GET", &path, Value::Null, 200).await;
    let stored = &reply["VPCConnection"];
    assert_eq!(stored["Arn"], created["Arn"]);
    assert_eq!(stored["VPCId"], site.vpc);
    assert_eq!(stored["RoleArn"], input["RoleArn"]);
    assert_eq!(stored["AvailabilityStatus"], "AVAILABLE");
    let rows = stored["NetworkInterfaces"].as_array().unwrap();
    let live = site.interfaces().await;
    assert_eq!(rows.len(), 2);
    assert_eq!(live.len(), 2);
    for (subnet, zone) in [(&site.first, "us-east-1a"), (&site.second, "us-east-1b")] {
        let item = rows.iter().find(|row| row["SubnetId"] == *subnet).unwrap();
        assert_eq!(item["AvailabilityZone"], zone);
        let other = live
            .iter()
            .find(|nic| nic.network_interface_id() == item["NetworkInterfaceId"].as_str())
            .unwrap();
        assert_eq!(other.subnet_id(), Some(subnet.as_str()));
        assert_eq!(other.groups().len(), 1);
        assert_eq!(other.groups()[0].group_id(), Some(site.group.as_str()));
    }
    site.call(
        "GET",
        "/accounts/999999999999/vpc-connections/north",
        Value::Null,
        404,
    )
    .await;
    site.call("POST", ROOT, site.definition("east"), 200).await;
    let page = site
        .call("GET", &format!("{ROOT}?max-results=1"), Value::Null, 200)
        .await;
    assert_eq!(page["VPCConnectionSummaries"][0]["VPCConnectionId"], "east");
    let token = page["NextToken"].as_str().unwrap();
    let last = site
        .call(
            "GET",
            &format!("{ROOT}?next-token={token}"),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(last["VPCConnectionSummaries"], json!([stored]));
    site.call("DELETE", &path, Value::Null, 200).await;
    site.call("GET", &path, Value::Null, 404).await;
    site.call("DELETE", &path, Value::Null, 404).await;
    let left = site.interfaces().await;
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|other| live
        .iter()
        .all(|nic| nic.network_interface_id() != other.network_interface_id())));
    site.call("DELETE", &format!("{ROOT}/east"), Value::Null, 200)
        .await;
    assert!(site.interfaces().await.is_empty());
}

#[tokio::test]
async fn invalid_placement_publishes_neither_metadata_nor_interfaces() {
    let site = Site::new().await;
    let other = vpc(&site.ec2, "10.130.0.0/16").await;
    let foreign = group(&site.ec2, &other, "isolated").await;
    let elsewhere = subnet(&site.ec2, &other, "10.130.1.0/24", "us-east-1b").await;
    let same_zone = subnet(&site.ec2, &site.vpc, "10.120.3.0/24", "us-east-1a").await;
    for (key, value) in [
        ("SubnetIds", json!([site.first, site.first])),
        ("SubnetIds", json!([site.first, same_zone])),
        ("SubnetIds", json!([site.first, elsewhere])),
        ("SubnetIds", json!([site.first, "subnet-00000000deadbeef"])),
        ("SecurityGroupIds", json!([foreign])),
        ("SecurityGroupIds", json!([site.group, site.group])),
        ("SecurityGroupIds", json!(["sg-00000000deadbeef"])),
    ] {
        let mut input = site.definition("invalid");
        input[key] = value;
        site.call("POST", ROOT, input, 400).await;
        site.call("GET", &format!("{ROOT}/invalid"), Value::Null, 404)
            .await;
        assert!(site.interfaces().await.is_empty());
    }
    let list = site.call("GET", ROOT, Value::Null, 200).await;
    assert_eq!(list["VPCConnectionSummaries"], json!([]));
}
