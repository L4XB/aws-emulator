// SPDX-License-Identifier: CC0-1.0

//! Exercise all four custom-domain operations and the two independent readers.
//! Every challenge is issued and resolved within one in-memory service router.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CREATE: &str = "CreateCustomDomainAssociation";
const UPDATE: &str = "UpdateCustomDomainAssociation";
const DELETE: &str = "DeleteCustomDomainAssociation";
const LIST: &str = "ListCustomDomainAssociations";
const HOST: &str = "reports.team.dns-proof.org";

struct Local {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Local {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_redshiftserverless_redshiftserverless::EmulatedService::new(
                engine.clone(),
            ),
        );
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine.clone()),
        );
        router.register_service(
            service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine.clone()),
        );
        router.register_service(
            service_com_amazonaws_route53domains_route53domains_v20140515::EmulatedService::new(
                engine,
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    async fn send(
        &self,
        service: &str,
        path: &str,
        target: Option<&str>,
        body: String,
    ) -> (u16, String) {
        let host = if service == "route53" {
            "route53.amazonaws.com".to_owned()
        } else {
            format!("{service}.us-east-1.amazonaws.com")
        };
        let mut b = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        b = if let Some(t) = target {
            b.header("x-amz-target", t)
                .header("content-type", "application/x-amz-json-1.1")
        } else {
            b.header("content-type", "application/xml")
        };
        let mut request = b.body(body.into_bytes()).unwrap();
        service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            service,
            "us-east-1",
            &self.callback,
        )
        .await
        .unwrap();
        let response = self.router.dispatch(request.map(Bytes::from)).await;
        (
            response.status().as_u16(),
            String::from_utf8(response.into_body().to_vec()).unwrap(),
        )
    }

    async fn call(&self, op: &str, params: Value, expected: u16) -> Value {
        let (name, prefix) = match op {
            "RequestCertificate" | "DescribeCertificate" => ("acm", "CertificateManager"),
            "RegisterDomain" => ("route53domains", "Route53Domains_v20140515"),
            _ => ("redshift-serverless", "RedshiftServerless"),
        };
        let (status, body) = self
            .send(
                name,
                "/",
                Some(&format!("{prefix}.{op}")),
                params.to_string(),
            )
            .await;
        assert_eq!(status, expected, "{op}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    async fn group(&self, name: &str) -> Value {
        self.call("CreateNamespace", json!({"namespaceName":name}), 200)
            .await;
        self.call(
            "CreateWorkgroup",
            json!({"namespaceName":name,"workgroupName":name}),
            200,
        )
        .await["workgroup"]
            .clone()
    }

    async fn zone(&self) -> String {
        let (status,response)=self.send("route53","/2013-04-01/hostedzone",None,
            r#"<CreateHostedZoneRequest xmlns="https://route53.amazonaws.com/doc/2013-04-01/"><Name>team.dns-proof.org</Name><CallerReference>test</CallerReference></CreateHostedZoneRequest>"#.into()).await;
        assert_eq!(status, 201, "{response}");
        let contact = json!({"ContactType":"PERSON","FirstName":"Test","LastName":"Owner","Email":"fixture@example.invalid"});
        self.call(
            "RegisterDomain",
            json!({"DomainName":"dns-proof.org","DurationInYears":1,"AdminContact":contact,
            "RegistrantContact":contact,"TechContact":contact}),
            200,
        )
        .await;
        response
            .split_once("/hostedzone/")
            .unwrap()
            .1
            .split('<')
            .next()
            .unwrap()
            .to_string()
    }

    async fn detail(&self, arn: &str) -> Value {
        self.call("DescribeCertificate", json!({"CertificateArn":arn}), 200)
            .await["Certificate"]
            .clone()
    }

    async fn certificate(&self, zone: &str, domain: &str) -> String {
        let response = self
            .call(
                "RequestCertificate",
                json!({"DomainName":domain,"ValidationMethod":"DNS"}),
                200,
            )
            .await;
        let arn = response["CertificateArn"].as_str().unwrap();
        let detail = self.detail(arn).await;
        let record = &detail["DomainValidationOptions"][0]["ResourceRecord"];
        let name = record["Name"].as_str().unwrap();
        let value = record["Value"].as_str().unwrap();
        let (code,body)=self.send("route53",&format!("/2013-04-01/hostedzone/{zone}/rrset"),None,
                format!(r#"<ChangeResourceRecordSetsRequest xmlns="https://route53.amazonaws.com/doc/2013-04-01/"><ChangeBatch><Changes><Change><Action>UPSERT</Action><ResourceRecordSet><Name>{name}</Name><Type>CNAME</Type><TTL>60</TTL><ResourceRecords><ResourceRecord><Value>{value}</Value></ResourceRecord></ResourceRecords></ResourceRecordSet></Change></Changes></ChangeBatch></ChangeResourceRecordSetsRequest>"#)).await;
        assert_eq!(code, 200, "{body}");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let item = self.detail(arn).await;
            if item["Status"] == "ISSUED" {
                return arn.to_string();
            }
            assert!(
                item["Status"] == "PENDING_VALIDATION" && Instant::now() < deadline,
                "{}",
                item["Status"]
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn users(&self, arn: &str) -> Vec<Value> {
        self.detail(arn).await["InUseBy"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

fn association(group: &str, domain: &str, arn: &str) -> Value {
    json!({"workgroupName":group,"customDomainName":domain,"customDomainCertificateArn":arn})
}

#[tokio::test]
async fn rotation_and_removal_are_visible_to_acm_and_workgroup_readers() {
    let api = Local::new();
    let zone = api.zone().await;
    let group = api.group("analytics").await;
    let old = api.certificate(&zone, HOST).await;
    let req = association("analytics", HOST, &old);
    let linked = api.call(CREATE, req.clone(), 200).await;
    assert_eq!(linked["customDomainName"], HOST);
    assert_eq!(linked["customDomainCertificateArn"], old);
    // Redshift encodes this member as RFC 3339. ACM returns the same instant
    // using the default AWS JSON epoch-seconds representation.
    let until = aws_smithy_types::DateTime::from_str(
        linked["customDomainCertificateExpiryTime"]
            .as_str()
            .unwrap(),
        aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap();
    let issued_until = api.detail(&old).await["NotAfter"].as_f64().unwrap();
    assert!((until.as_secs_f64() - issued_until).abs() < 0.001);
    assert_eq!(api.users(&old).await, vec![group["workgroupArn"].clone()]);
    api.call(CREATE, req, 409).await;
    let wrong = api.certificate(&zone, "other.team.dns-proof.org").await;
    api.call(UPDATE, association("analytics", HOST, &wrong), 400)
        .await;
    assert!(api.users(&wrong).await.is_empty());
    let read = api
        .call("GetWorkgroup", json!({"workgroupName":"analytics"}), 200)
        .await;
    assert_eq!(read["workgroup"]["customDomainCertificateArn"], old);
    assert_eq!(read["workgroup"]["endpoint"], group["endpoint"]);
    let next = api.certificate(&zone, "*.team.dns-proof.org").await;
    let changed = api
        .call(UPDATE, association("analytics", HOST, &next), 200)
        .await;
    assert_eq!(changed["customDomainCertificateArn"], next);
    assert!(api.users(&old).await.is_empty());
    assert_eq!(api.users(&next).await, vec![group["workgroupArn"].clone()]);
    let rows = api
        .call(LIST, json!({"customDomainCertificateArn":next}), 200)
        .await;
    assert_eq!(rows["associations"], json!([changed]));
    api.call(
        DELETE,
        json!({"workgroupName":"analytics","customDomainName":"wrong.team.dns-proof.org"}),
        404,
    )
    .await;
    let unlink = json!({"workgroupName":"analytics","customDomainName":HOST});
    api.call(DELETE, unlink.clone(), 200).await;
    api.call(DELETE, unlink, 404).await;
    assert!(api.users(&next).await.is_empty());
    assert_eq!(
        api.call(LIST, json!({}), 200).await["associations"],
        json!([])
    );
    let now = api
        .call("GetWorkgroup", json!({"workgroupName":"analytics"}), 200)
        .await;
    assert!(now["workgroup"]["customDomainName"].is_null());
    assert_eq!(now["workgroup"]["endpoint"], group["endpoint"]);
}

#[tokio::test]
async fn domain_ownership_pagination_and_workgroup_cleanup() {
    let api = Local::new();
    let zone = api.zone().await;
    let before = api.group("alpha").await;
    api.group("beta").await;
    api.group("empty").await;
    let arn = api.certificate(&zone, "*.team.dns-proof.org").await;
    api.call(CREATE, association("missing", HOST, &arn), 404)
        .await;
    api.call(UPDATE, association("alpha", HOST, &arn), 404)
        .await;
    api.call(CREATE, association("alpha", HOST, &arn), 200)
        .await;
    api.call(
        CREATE,
        association("beta", &HOST.to_ascii_uppercase(), &arn),
        409,
    )
    .await;
    api.call(
        CREATE,
        association("beta", "deep.other.team.dns-proof.org", &arn),
        400,
    )
    .await;
    api.call(
        CREATE,
        association("beta", "other.team.dns-proof.org", &arn),
        200,
    )
    .await;
    let first = api.call(LIST, json!({"maxResults":1}), 200).await;
    assert_eq!(first["associations"][0]["workgroupName"], "alpha");
    let last = api
        .call(
            LIST,
            json!({"maxResults":1,"nextToken":first["nextToken"]}),
            200,
        )
        .await;
    assert_eq!(last["associations"][0]["workgroupName"], "beta");
    assert!(last["nextToken"].is_null());
    api.call(LIST, json!({"nextToken":"invalid"}), 400).await;
    let exact = api
        .call(
            LIST,
            json!({"customDomainName":HOST,"customDomainCertificateArn":arn}),
            200,
        )
        .await;
    assert_eq!(exact["associations"], first["associations"]);
    assert_eq!(api.users(&arn).await.len(), 2);
    api.call("DeleteWorkgroup", json!({"workgroupName":"alpha"}), 200)
        .await;
    let remaining = api.users(&arn).await;
    assert_eq!(remaining.len(), 1);
    assert!(!remaining.contains(&before["workgroupArn"]));
    assert_eq!(
        api.call(LIST, json!({"customDomainName":HOST}), 200).await["associations"],
        json!([])
    );
}
