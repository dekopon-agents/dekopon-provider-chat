use dekopon_capability::{ChatSlot, ChatSlotValues, HttpConstraints};
use dekopon_http_host::{BufferedHttpClient, ErrorCode, HttpHostCeilings, Request};
use std::time::Duration;

fn constraints(capability: &str) -> HttpConstraints {
    let fixture: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(include_str!("fixtures/broker.yaml")).expect("broker fixture");
    let id = format!("chat.{capability}");
    let http = fixture["capabilities"]["chat"]["capabilities"][&id]["constraints"]["http"].clone();
    let mut constraints: HttpConstraints =
        serde_yaml_ng::from_value(http).expect("fixture HTTP constraints");
    constraints.allowed_hosts = vec!["unresolvable.invalid".into()];
    constraints
}

fn bindings(capability: &str) -> Vec<serde_yaml_ng::Value> {
    let secrets: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(include_str!("fixtures/secret-map.yaml")).expect("secret map");
    let id = format!("chat.{capability}");
    secrets["secrets"]
        .as_sequence()
        .expect("secrets")
        .iter()
        .flat_map(|secret| secret["bindings"].as_sequence().expect("bindings"))
        .filter(|binding| {
            binding["capabilities"]
                .as_sequence()
                .is_some_and(|ids| ids.iter().any(|bound| bound == id.as_str()))
        })
        .cloned()
        .collect()
}

fn slots(thread: bool) -> ChatSlotValues {
    let mut slots = ChatSlotValues::default();
    slots.insert(ChatSlot::ConversationId, "Cclaim".into());
    if thread {
        slots.insert(ChatSlot::ConversationThread, "1760000000.000001".into());
    }
    slots
}

async fn denied(thread: bool, method: &str, uri: &str) {
    denied_by("slack.history.read", thread, method, uri).await;
}

async fn denied_by(capability: &str, thread: bool, method: &str, uri: &str) {
    denied_under(constraints(capability), thread, method, uri).await;
}

async fn denied_under(grant: HttpConstraints, thread: bool, method: &str, uri: &str) {
    let mut client = BufferedHttpClient::authorized(
        grant,
        HttpHostCeilings {
            max_requests: 34,
            ..HttpHostCeilings::default()
        },
        Duration::from_secs(2),
    )
    .expect("valid constraint")
    .with_chat_slots(slots(thread));
    let error = client
        .send(Request {
            method: method.into(),
            uri: format!("https://unresolvable.invalid{uri}"),
            headers: vec![],
            body: vec![],
        })
        .await
        .expect_err("template denies before DNS");
    assert!(matches!(error.code, ErrorCode::Denied));
    assert!(client.into_evidence().is_empty());
}

#[tokio::test]
async fn missing_thread_and_foreign_channel_or_timestamp_deny_before_dns() {
    denied(false, "GET", "/api/conversations.replies?limit=5").await;
    denied(
        true,
        "GET",
        "/api/conversations.replies?limit=5&channel=Cforeign",
    )
    .await;
    denied(
        true,
        "GET",
        "/api/conversations.replies?limit=5&ts=1760000000.000002",
    )
    .await;
    denied(true, "GET", "/api/conversations.history?limit=5").await;
    denied(true, "GET", "/api/conversations.replies?limit=5&cursor=abc").await;
    denied(
        false,
        "GET",
        "/api/conversations.replies?limit=5&oldest=1760000000.000009",
    )
    .await;
}

#[tokio::test]
async fn a_three_request_grant_without_oldest_denies_the_later_read_by_its_query() {
    let mut grant = constraints("slack.history.read");
    grant.max_requests = 3;
    grant.request_templates = serde_yaml_ng::from_str(
        "[{method: GET, path: /api/conversations.replies, query: {pinned: {channel: conversation.id, ts: conversation.thread}, allowed: [limit, cursor]}}]",
    )
    .expect("narrow templates");
    denied_under(
        grant,
        true,
        "GET",
        "/api/conversations.replies?limit=20&oldest=1760000000.000009",
    )
    .await;
}

#[tokio::test]
async fn auth_test_with_a_query_or_non_get_method_denies_before_dns() {
    denied(true, "GET", "/api/auth.test?user=Uforeign").await;
    denied(true, "GET", "/api/auth.revoke").await;
    denied(true, "POST", "/api/auth.test").await;
}

#[tokio::test]
async fn discord_foreign_channel_denies_before_dns() {
    let grant = constraints("discord.history.read");
    let mut slots = ChatSlotValues::default();
    slots.insert(ChatSlot::ConversationApiChannel, "channel-claimed".into());
    let mut client =
        BufferedHttpClient::authorized(grant, HttpHostCeilings::default(), Duration::from_secs(2))
            .expect("grant")
            .with_chat_slots(slots);
    let err = client
        .send(Request {
            method: "GET".into(),
            uri: "https://unresolvable.invalid/api/v10/channels/foreign/messages?limit=1".into(),
            headers: vec![],
            body: vec![],
        })
        .await
        .expect_err("foreign channel must deny");
    assert!(matches!(err.code, ErrorCode::Denied));
    assert!(client.into_evidence().is_empty());
}

#[tokio::test]
async fn discord_channel_uses_attested_full_uri() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let channel = "channel-claimed";
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let receiver = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("request");
        let mut bytes = [0; 2048];
        let n = socket.read(&mut bytes).expect("bytes");
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .expect("reply");
        String::from_utf8_lossy(&bytes[..n]).to_string()
    });
    let mut grant = constraints("discord.history.read");
    grant.allowed_hosts = vec![address.to_string()];
    grant.allow_plaintext_loopback = true;
    let mut slots = ChatSlotValues::default();
    slots.insert(ChatSlot::ConversationApiChannel, channel.into());
    let mut client =
        BufferedHttpClient::authorized(grant, HttpHostCeilings::default(), Duration::from_secs(3))
            .expect("grant")
            .with_chat_slots(slots);
    let result = client
        .send(Request {
            method: "GET".into(),
            uri: format!(
                "http://{address}/api/v10/channels/{{conversation.apiChannel}}/messages?limit=1"
            ),
            headers: vec![],
            body: vec![],
        })
        .await
        .expect("claimed read");
    assert_eq!(result.status, 200);
    let captured = receiver.join().expect("receiver");
    assert!(
        captured.starts_with(&format!(
            "GET /api/v10/channels/{channel}/messages?limit=1 HTTP/1.1\r\n"
        )),
        "{captured}"
    );
}

#[tokio::test]
async fn attested_root_slots_only_send_their_own_replies_uri() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    for (channel, root) in [
        ("DagentDm", "1760000000.000001"),
        ("CagentRoot", "1760000001.000002"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener");
        let address = listener.local_addr().expect("fixture address");
        let receiver = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("one request");
            let mut bytes = [0; 2048];
            let n = socket.read(&mut bytes).expect("request bytes");
            let request = String::from_utf8_lossy(&bytes[..n]).to_string();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .expect("reply");
            request
        });
        let mut grant = constraints("slack.history.read");
        grant.allowed_hosts = vec![address.to_string()];
        grant.allow_plaintext_loopback = true;
        let mut claim = ChatSlotValues::default();
        claim.insert(ChatSlot::ConversationId, channel.into());
        claim.insert(ChatSlot::ConversationThread, root.into());
        let mut client = BufferedHttpClient::authorized(
            grant,
            HttpHostCeilings::default(),
            Duration::from_secs(3),
        )
        .expect("valid grant")
        .with_chat_slots(claim);
        let response = client
            .send(Request {
                method: "GET".into(),
                uri: format!(
                    "http://{address}/api/conversations.replies?limit=1&oldest=1760000001.000009"
                ),
                headers: vec![],
                body: vec![],
            })
            .await
            .expect("claimed root read");
        assert_eq!(response.status, 200);
        let captured = receiver.join().expect("receiver");
        assert!(
            captured.starts_with(&format!(
                "GET /api/conversations.replies?limit=1&oldest=1760000001.000009&channel={channel}&ts={root} HTTP/1.1\r\n"
            )),
            "{captured}"
        );
        assert!(!captured.contains("conversations.history"));
    }
}

#[tokio::test]
async fn attested_slots_admit_only_a_query_free_auth_test() {
    for capability in ["slack.history.read", "slack.members.read"] {
        admits_auth_test(capability).await;
    }
}

async fn admits_auth_test(capability: &str) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener");
    let address = listener.local_addr().expect("fixture address");
    let receiver = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("one request");
        let mut bytes = [0; 2048];
        let n = socket.read(&mut bytes).expect("request bytes");
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .expect("reply");
        String::from_utf8_lossy(&bytes[..n]).to_string()
    });
    let mut grant = constraints(capability);
    grant.allowed_hosts = vec![address.to_string()];
    grant.allow_plaintext_loopback = true;
    let mut client = BufferedHttpClient::authorized(
        grant,
        HttpHostCeilings {
            max_requests: 34,
            ..HttpHostCeilings::default()
        },
        Duration::from_secs(3),
    )
    .expect("valid grant")
    .with_chat_slots(slots(true));
    let response = client
        .send(Request {
            method: "GET".into(),
            uri: format!("http://{address}/api/auth.test"),
            headers: vec![],
            body: vec![],
        })
        .await
        .expect("identity read");
    assert_eq!(response.status, 200);
    let captured = receiver.join().expect("receiver");
    assert!(
        captured.starts_with("GET /api/auth.test HTTP/1.1\r\n"),
        "{captured}"
    );
}

async fn threads_wire(thread: bool, uri: &str) -> String {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener");
    let address = listener.local_addr().expect("fixture address");
    let receiver = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("one request");
        let mut bytes = [0; 2048];
        let n = socket.read(&mut bytes).expect("request bytes");
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .expect("reply");
        String::from_utf8_lossy(&bytes[..n]).to_string()
    });
    let mut grant = constraints("slack.threads.read");
    grant.allowed_hosts = vec![address.to_string()];
    grant.allow_plaintext_loopback = true;
    let mut client =
        BufferedHttpClient::authorized(grant, HttpHostCeilings::default(), Duration::from_secs(3))
            .expect("valid grant")
            .with_chat_slots(slots(thread));
    let response = client
        .send(Request {
            method: "GET".into(),
            uri: format!("http://{address}{uri}"),
            headers: vec![],
            body: vec![],
        })
        .await
        .expect("claimed read");
    assert_eq!(response.status, 200);
    receiver.join().expect("receiver")
}

#[tokio::test]
async fn threads_history_and_replies_take_the_channel_from_the_attested_slot() {
    for (thread, uri, wire) in [
        (
            false,
            "/api/conversations.history?limit=100",
            "/api/conversations.history?limit=100&channel=Cclaim",
        ),
        (
            true,
            "/api/conversations.history?limit=100&cursor=next%3D1",
            "/api/conversations.history?limit=100&cursor=next%3D1&channel=Cclaim",
        ),
        (
            true,
            "/api/conversations.history?latest=1760000000.000009&limit=100",
            "/api/conversations.history?latest=1760000000.000009&limit=100&channel=Cclaim",
        ),
        (
            false,
            "/api/conversations.replies?ts=1760000000.000002&limit=20",
            "/api/conversations.replies?ts=1760000000.000002&limit=20&channel=Cclaim",
        ),
        (
            true,
            "/api/conversations.replies?ts=1760000000.000002&limit=20&oldest=1760000000.000009",
            "/api/conversations.replies?ts=1760000000.000002&limit=20&oldest=1760000000.000009&channel=Cclaim",
        ),
        (true, "/api/auth.test", "/api/auth.test"),
    ] {
        let captured = threads_wire(thread, uri).await;
        assert!(
            captured.starts_with(&format!("GET {wire} HTTP/1.1\r\n")),
            "{captured}"
        );
    }
}

#[tokio::test]
async fn threads_guest_channel_unlisted_keys_and_auth_test_queries_deny_before_dns() {
    for uri in [
        "/api/conversations.history?limit=100&channel=Cforeign",
        "/api/conversations.replies?ts=1760000000.000002&limit=20&channel=Cforeign",
        "/api/conversations.history?oldest=1760000000.000001&limit=100",
        "/api/conversations.history?ts=1760000000.000001&limit=100",
        "/api/conversations.replies?ts=1760000000.000002&latest=1760000000.000003",
        "/api/conversations.replies?ts=1760000000.000002&limit=20&cursor=abc",
        "/api/conversations.list?limit=100",
        "/api/conversations.info",
        "/api/auth.test?channel=Cforeign",
        "/api/auth.test?user=Uforeign",
    ] {
        denied_by("slack.threads.read", true, "GET", uri).await;
    }
    denied_by(
        "slack.threads.read",
        true,
        "POST",
        "/api/conversations.history?limit=100",
    )
    .await;
    denied_by(
        "slack.history.read",
        true,
        "GET",
        "/api/conversations.history?limit=100",
    )
    .await;
}

#[test]
fn slack_thread_read_budgets_cover_eleven_reads_and_the_identity_request() {
    for capability in ["slack.history.read", "slack.threads.read"] {
        assert_eq!(constraints(capability).max_requests, 12, "{capability}");
        let injections = bindings(capability)
            .iter()
            .map(|binding| binding["maxInjections"].as_u64().expect("maxInjections"))
            .collect::<Vec<_>>();
        assert_eq!(injections, [12, 12], "{capability}");
    }
}

#[tokio::test]
async fn roster_requests_outside_the_template_deny_before_dns() {
    for (method, uri) in [
        (
            "GET",
            "/api/conversations.members?limit=200&channel=Cforeign",
        ),
        ("GET", "/api/conversations.members?limit=200&user=Uother"),
        ("GET", "/api/users.info?user=U1&include_locale=true"),
        ("GET", "/api/users.list?limit=200"),
        ("GET", "/api/conversations.replies?limit=5"),
        ("POST", "/api/conversations.members?limit=200"),
        ("POST", "/api/users.info?user=U1"),
        ("GET", "/api/auth.test?user=U1"),
        ("POST", "/api/auth.test"),
    ] {
        denied_by("slack.members.read", true, method, uri).await;
    }
}

#[test]
fn roster_budget_of_34_fits_the_template_grant_and_its_credentials() {
    let fixture: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(include_str!("fixtures/broker.yaml")).expect("broker fixture");
    assert_eq!(fixture["hostLimits"]["maxHttpRequests"], 34);
    let grant = constraints("slack.members.read");
    assert_eq!(grant.max_requests, 34);
    BufferedHttpClient::authorized(
        grant,
        HttpHostCeilings {
            max_requests: 34,
            ..HttpHostCeilings::default()
        },
        Duration::from_secs(2),
    )
    .expect("34 requests fit a raised ceiling");
    let bindings = bindings("slack.members.read");
    assert_eq!(bindings.len(), 2);
    for binding in bindings {
        assert_eq!(binding["maxInjections"], 34);
        assert!(
            binding["allowedPaths"]
                .as_sequence()
                .expect("allowedPaths")
                .iter()
                .any(|path| path["match"] == "exact" && path["path"] == "/api/auth.test")
        );
    }
}

#[tokio::test]
async fn canvas_lookup_cannot_redirect_the_attested_thread_or_page() {
    const LOOKUP: &str = "slack.canvas.locate";
    let path = "/api/conversations.replies?oldest=1760000000.000002&inclusive=true&limit=10";
    denied_by(LOOKUP, false, "GET", path).await;
    denied_by(LOOKUP, true, "POST", path).await;
    for extra in [
        "&channel=Cforeign",
        "&ts=1760000000.000002",
        "&cursor=another-page",
    ] {
        denied_by(LOOKUP, true, "GET", &format!("{path}{extra}")).await;
    }
    denied_by(LOOKUP, true, "GET", "/api/conversations.history?limit=10").await;
}
