// SPDX-License-Identifier: CC0-1.0

//! Observe the IoT control plane and EC2 inventory independently on one local engine.

use crate::describe_endpoint::percent_encode;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

struct Local(MultiServiceRouter);

fn fields<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    xml.split(&format!("<{tag}>"))
        .skip(1)
        .map(|part| {
            part.split_once(&format!("</{tag}>"))
                .expect("closed XML tag")
                .0
        })
        .collect()
}

fn field(xml: &str, tag: &str) -> String {
    let values = fields(xml, tag);
    assert_eq!(values.len(), 1, "expected one {tag} in {xml}");
    values[0].to_owned()
}

impl Local {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_iot_awsiotservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            engine,
        ));
        Self(router)
    }

    async fn dispatch(
        &self,
        service: &str,
        method: &str,
        path: &str,
        body: String,
        expected: u16,
    ) -> String {
        let host = format!("{service}.us-east-1.amazonaws.com");
        let req = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header(
                "content-type",
                if service == "iot" {
                    "application/json"
                } else {
                    "application/x-www-form-urlencoded"
                },
            )
            .body(bytes::Bytes::from(body))
            .expect("local request");
        let response = self.0.dispatch(req).await;
        let status = response.status().as_u16();
        let data = String::from_utf8_lossy(&response.into_body()).into_owned();
        assert_eq!(
            status, expected,
            "{service} {method} {path} returned {data}"
        );
        data
    }

    async fn iot(&self, method: &str, path: &str, payload: Value, status: u16) -> Value {
        let body = if payload.is_null() {
            String::new()
        } else {
            payload.to_string()
        };
        let raw = self.dispatch("iot", method, path, body, status).await;
        if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&raw).expect("JSON")
        }
    }

    async fn query(&self, service: &str, action: &str, args: &[(&str, &str)]) -> String {
        let version = if service == "iam" {
            "2010-05-08"
        } else {
            "2016-11-15"
        };
        let mut body = format!("Action={action}&Version={version}");
        for (k, v) in args {
            body.push_str(&format!("&{k}={}", percent_encode(v)));
        }
        self.dispatch(service, "POST", "/", body, 200).await
    }

    async fn role(&self, name: &str, principal: &str, tags: bool) -> String {
        let trust = json!({"Version":"2012-10-17","Statement":[{
            "Effect":"Allow","Principal":{"Service":principal},"Action":"sts:AssumeRole"
        }]});
        let role = self
            .query(
                "iam",
                "CreateRole",
                &[
                    ("RoleName", name),
                    ("AssumeRolePolicyDocument", &trust.to_string()),
                ],
            )
            .await;
        let mut policy = json!({"Version":"2012-10-17","Statement":[{
            "Effect":"Allow","Action":["ec2:CreateNetworkInterface","ec2:DeleteNetworkInterface",
                "ec2:DescribeSubnets","ec2:DescribeSecurityGroups","ec2:DescribeNetworkInterfaces",
                "ec2:DescribeVpcs","ec2:DescribeVpcAttribute"],"Resource":"*"
        },{
            "Effect":"Allow","Action":"ec2:CreateNetworkInterfacePermission","Resource":"*",
            "Condition":{"StringEquals":{"ec2:ResourceTag/VPCDestinationENI":"true"}}
        }]});
        if tags {
            policy["Statement"].as_array_mut().unwrap().push(json!({
                "Effect":"Allow","Action":"ec2:CreateTags","Resource":"*",
                "Condition":{"StringEquals":{"ec2:CreateAction":"CreateNetworkInterface",
                    "aws:RequestTag/VPCDestinationENI":"true"}}
            }));
        }
        self.query(
            "iam",
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "Placement"),
                ("PolicyDocument", &policy.to_string()),
            ],
        )
        .await;
        field(&role, "Arn")
    }

    async fn vpc(&self, cidr: &str) -> String {
        field(
            &self.query("ec2", "CreateVpc", &[("CidrBlock", cidr)]).await,
            "vpcId",
        )
    }

    async fn subnet(&self, vpc: &str, cidr: &str, az: &str) -> String {
        field(
            &self
                .query(
                    "ec2",
                    "CreateSubnet",
                    &[
                        ("VpcId", vpc),
                        ("CidrBlock", cidr),
                        ("AvailabilityZone", az),
                    ],
                )
                .await,
            "subnetId",
        )
    }

    async fn group(&self, vpc: &str, name: &str) -> String {
        field(
            &self
                .query(
                    "ec2",
                    "CreateSecurityGroup",
                    &[
                        ("VpcId", vpc),
                        ("GroupName", name),
                        ("GroupDescription", "IoT placement"),
                    ],
                )
                .await,
            "groupId",
        )
    }

    async fn fixture(&self) -> Value {
        let vpc = self.vpc("10.30.0.0/16").await;
        let first = self.subnet(&vpc, "10.30.1.0/24", "us-east-1a").await;
        let second = self.subnet(&vpc, "10.30.2.0/24", "us-east-1b").await;
        let group = self.group(&vpc, "iot-placement").await;
        let role = self.role("Placement", "iot.amazonaws.com", true).await;
        json!({"vpcId":vpc,"subnetIds":[first,second],"securityGroups":[group],"roleArn":role})
    }

    async fn inventory(&self) -> String {
        self.query("ec2", "DescribeNetworkInterfaces", &[]).await
    }

    async fn create(&self, cfg: &Value, status: u16) -> Value {
        let body = json!({"destinationConfiguration":{"vpcConfiguration":cfg}});
        self.iot("POST", "/destinations", body, status).await["topicRuleDestination"].clone()
    }

    async fn get(&self, arn: &str) -> Value {
        self.iot("GET", &format!("/destinations/{arn}"), Value::Null, 200)
            .await["topicRuleDestination"]
            .clone()
    }

    async fn update(&self, arn: &str, status: &str, code: u16) {
        self.iot(
            "PATCH",
            "/destinations",
            json!({"arn":arn,"status":status}),
            code,
        )
        .await;
    }

    async fn remove(&self, arn: &str) {
        self.iot("DELETE", &format!("/destinations/{arn}"), Value::Null, 200)
            .await;
    }
}

fn check_interfaces(xml: &str, cfg: &Value) -> Vec<String> {
    let ids = fields(xml, "networkInterfaceId");
    let expected = cfg["subnetIds"].as_array().unwrap();
    assert_eq!(ids.len(), expected.len(), "{xml}");
    let mut subnets = fields(xml, "subnetId");
    let mut desired: Vec<_> = expected.iter().map(|v| v.as_str().unwrap()).collect();
    subnets.sort_unstable();
    desired.sort_unstable();
    assert_eq!(subnets, desired);
    assert_eq!(
        fields(xml, "vpcId"),
        vec![cfg["vpcId"].as_str().unwrap(); ids.len()]
    );
    assert_eq!(
        fields(xml, "groupId"),
        vec![cfg["securityGroups"][0].as_str().unwrap(); ids.len()]
    );
    assert_eq!(fields(xml, "key"), vec!["VPCDestinationENI"; ids.len()]);
    assert_eq!(fields(xml, "value"), vec!["true"; ids.len()]);
    ids.into_iter().map(String::from).collect()
}

#[tokio::test]
async fn vpc_rule_destination_recreates_and_releases_interfaces() {
    let local = Local::new();
    let cfg = local.fixture().await;
    let created = local.create(&cfg, 200).await;
    assert_eq!(created["status"], "IN_PROGRESS", "{created}");
    let arn = created["arn"].as_str().unwrap();
    assert!(arn.contains(":ruledestination/vpc/"));
    let detail = local.get(arn).await;
    assert_eq!(detail["status"], "ENABLED", "{detail}");
    assert_eq!(detail["vpcProperties"], cfg);
    assert!(detail.get("httpUrlProperties").is_none());
    let page = local.iot("GET", "/destinations", Value::Null, 200).await;
    let summary = &page["destinationSummaries"][0];
    assert_eq!(summary["arn"], arn);
    assert_eq!(summary["status"], "ENABLED");
    assert_eq!(summary["vpcDestinationSummary"], cfg);
    assert!(summary.get("httpUrlSummary").is_none());
    let original = check_interfaces(&local.inventory().await, &cfg);
    assert_ne!(original[0], original[1]);
    local.update(arn, "ENABLED", 200).await;
    assert!(check_interfaces(&local.inventory().await, &cfg)
        .iter()
        .all(|id| original.contains(id)));
    local.update(arn, "IN_PROGRESS", 400).await;
    local.update(arn, "DISABLED", 200).await;
    assert_eq!(local.get(arn).await["status"], "DISABLED");
    assert!(fields(&local.inventory().await, "networkInterfaceId").is_empty());
    local.update(arn, "ENABLED", 200).await;
    assert_eq!(local.get(arn).await["status"], "ENABLED");
    assert!(check_interfaces(&local.inventory().await, &cfg)
        .iter()
        .all(|id| !original.contains(id)));
    local.remove(arn).await;
    local
        .iot("GET", &format!("/destinations/{arn}"), Value::Null, 401)
        .await;
    assert!(fields(&local.inventory().await, "networkInterfaceId").is_empty());
}

#[tokio::test]
async fn vpc_rule_destination_rejects_bad_configurations_before_placement() {
    let local = Local::new();
    let original = local.fixture().await;
    let mut cfg = original.clone();
    cfg["subnetIds"][1] = cfg["subnetIds"][0].clone();
    local.create(&cfg, 400).await;
    cfg["subnetIds"] = json!([]);
    local.create(&cfg, 400).await;
    cfg = original.clone();
    cfg["roleArn"] = json!(local.role("WrongTrust", "lambda.amazonaws.com", true).await);
    local.create(&cfg, 400).await;
    cfg["roleArn"] = json!(local.role("NoTagging", "iot.amazonaws.com", false).await);
    local.create(&cfg, 400).await;
    local.iot("POST","/destinations",json!({"destinationConfiguration":{
        "vpcConfiguration":original,"httpUrlConfiguration":{"confirmationUrl":"https://example.test/confirm"}
    }}),400).await;
    assert!(fields(&local.inventory().await, "networkInterfaceId").is_empty());
    let list = local.iot("GET", "/destinations", Value::Null, 200).await;
    assert_eq!(list["destinationSummaries"], json!([]));
}

#[tokio::test]
async fn vpc_rule_destination_rolls_back_partial_allocation() {
    let local = Local::new();
    let mut cfg = local.fixture().await;
    let other = local.vpc("10.31.0.0/16").await;
    cfg["subnetIds"][1] = json!(local.subnet(&other, "10.31.1.0/24", "us-east-1b").await);
    cfg.as_object_mut().unwrap().remove("securityGroups");
    let created = local.create(&cfg, 200).await;
    let arn = created["arn"].as_str().unwrap();
    let detail = local.get(arn).await;
    assert_eq!(detail["status"], "ERROR", "{detail}");
    assert!(detail["statusReason"].is_string());
    assert!(fields(&local.inventory().await, "networkInterfaceId").is_empty());
    local.remove(arn).await;
}
