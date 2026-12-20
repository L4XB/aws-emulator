// SPDX-License-Identifier: CC0-1.0

//! Observe the listener's selected destination via two independent address registrations.
use crate::vpclattice_service_slice::Lattice;
use serde_json::{json, Value};
use service_common::served_http_addresses::{AddressAnswer, ServedAddresses, ServesHttp};
use std::sync::Arc;

struct Backend(&'static str);

impl ServesHttp for Backend {
    fn serve(&self, _: &str, _: &str) -> Option<AddressAnswer> {
        Some(AddressAnswer {
            status: 200,
            content_type: None,
            body: self.0.as_bytes().to_vec(),
        })
    }
}

fn action(ids: &[String], a: i32, b: i32) -> Value {
    json!({"forward":{"targetGroups":[
        {"targetGroupIdentifier":ids[0],"weight":a},
        {"targetGroupIdentifier":ids[1],"weight":b}
    ]}})
}

#[tokio::test]
async fn nonzero_weights_share_requests_independently_per_rule() {
    let (api, engine) = Lattice::with_engine();
    let addresses = ServedAddresses::of(&*engine).unwrap();
    let vpc = "vpc-0a1b2c3d";
    let mut ids = Vec::new();
    let mut handles = Vec::new();
    for (name, ip) in [("alpha", "10.0.1.12"), ("beta", "10.0.1.13")] {
        handles.push(addresses.publish(ip, 8080, Arc::new(Backend(name))));
        let group = api.call("POST","/targetgroups",Some(json!({
            "name":name,"type":"IP","config":{"vpcIdentifier":vpc,"protocol":"HTTP","port":8080}
        }))).await;
        let id = group.str_field("id");
        let register = api
            .call(
                "POST",
                &format!("/targetgroups/{id}/registertargets"),
                Some(json!({"targets":[{"id":ip,"port":8080}]})),
            )
            .await;
        assert_eq!(register.status, 200);
        ids.push(id);
    }
    let network = api
        .create_service_network(json!({"name":"weights-net"}))
        .await
        .str_field("id");
    let service = api.create_service(json!({"name":"routing"})).await;
    let host = service.body["dnsEntry"]["domainName"].as_str().unwrap();
    let svc = service.str_field("id");
    assert_eq!(api.associate(&svc, &network).await.status, 200);
    let attached = api
        .call(
            "POST",
            "/servicenetworkvpcassociations",
            Some(json!({
                "serviceNetworkIdentifier":network, "vpcIdentifier":vpc
            })),
        )
        .await;
    assert_eq!(attached.status, 200);
    let path = format!("/services/{svc}/listeners");
    let listener = api
        .call(
            "POST",
            &path,
            Some(json!({
                "name":"main","protocol":"HTTP","port":80,"defaultAction":action(&ids,1,1)
            })),
        )
        .await;
    let rules = format!("{path}/{}/rules", listener.str_field("id"));
    let rule = api
        .call(
            "POST",
            &rules,
            Some(json!({
                "name":"feature","priority":13,"action":action(&ids,1,1),
                "match":{"httpMatch":{"pathMatch":{"match":{"exact":"/feature"}}}}
            })),
        )
        .await;
    let location = format!("{rules}/{}", rule.str_field("id"));
    tokio::time::sleep(
        service_com_amazonaws_vpclattice_mercurycontrolplane::state::CREATE_TRANSITION,
    )
    .await;
    // Interleaving requests would starve one path under a shared global cursor.
    for _ in 0..3 {
        for expected in ["alpha", "beta"] {
            for path in ["/default", "/feature"] {
                let response = api.fetch("GET", host, path, "", &[]).await;
                assert_eq!(response.status, 200);
                assert_eq!(response.body, expected);
            }
        }
    }
    for (a, b) in [(7, 3), (1, 4), (0, 7), (8, 0), (3, 3), (19, 1)] {
        let changed = api
            .call("PATCH", &location, Some(json!({"action":action(&ids,a,b)})))
            .await;
        assert_eq!(changed.status, 200);
        let mut alpha = 0;
        for i in 1..=a + b {
            let response = api.fetch("GET", host, "/feature", "", &[]).await;
            assert_eq!(response.status, 200);
            assert!(matches!(response.body.as_str(), "alpha" | "beta"));
            alpha += i32::from(response.body == "alpha");
            assert!((alpha * (a + b) - i * a).abs() <= (a + b) / 2);
        }
        assert_eq!(alpha, a);
    }
    // A repeated write of the same action must not rewind the sequence.
    for expected in ["alpha", "beta"] {
        let rewrite = api
            .call("PATCH", &location, Some(json!({"action":action(&ids,1,1)})))
            .await;
        assert_eq!(rewrite.status, 200);
        assert_eq!(
            api.fetch("GET", host, "/feature", "", &[]).await.body,
            expected
        );
    }
    let stopped = api
        .call("PATCH", &location, Some(json!({"action":action(&ids,0,0)})))
        .await;
    assert_eq!(stopped.status, 200);
    assert_eq!(
        api.fetch("GET", host, "/feature", "", &[]).await.status,
        503
    );
    assert_eq!(
        api.fetch("GET", host, "/default", "", &[]).await.status,
        200
    );
}
