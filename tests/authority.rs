use dekopon_broker::{AttestorGrant, IdentityDirectory};
use dekopon_chat_provider::Chat;
use dekopon_core::{AttestedSubject, CapabilityId, PrincipalId, ProviderId, RiskLevel, Subject};
use dekopon_policy::{
    HttpRequestFacts, PolicyContext, PolicyConversation, PolicyEngine, PolicyRequest, PolicyTarget,
    PolicyWorld, RequestBody,
};
use dekopon_provider_sdk::provider;
use dekopon_provider_sdk::{CommandRunOutcome, EffectKind};

fn broker_fixture() -> serde_yaml_ng::Value {
    serde_yaml_ng::from_str(include_str!("fixtures/broker.yaml")).expect("valid broker fixture")
}

fn fixture_secret_world(world: PolicyWorld) -> PolicyWorld {
    world.with_secrets(
        [
            "slack-history",
            "slack-history-agent",
            "slack-threads",
            "slack-threads-agent",
            "slack-roster",
            "slack-roster-agent",
            "discord-history",
            "discord-history-agent",
            "slack-canvas-locate",
            "slack-canvas-read",
        ]
        .map(|name| {
            format!("drn:secret:chat/{name}")
                .parse()
                .expect("fixture secret")
        }),
    )
}

fn fixture_world() -> PolicyWorld {
    let capabilities = provider::manifest::<Chat>()
        .expect("fixture provider manifest")
        .capabilities
        .into_iter()
        .map(|capability| capability.id)
        .chain(["chat.send".parse().expect("future post action")])
        .map(|capability| (capability, "chat".parse().expect("provider")));
    fixture_secret_world(
        PolicyWorld::new(
            ["test-user", "other-user"].map(|name| name.parse().expect("principal")),
            capabilities,
        )
        .expect("policy world"),
    )
}

#[test]
fn attested_mapped_subjects_pass_invocation_authority_gates() {
    let fixture = broker_fixture();
    let grant: AttestorGrant =
        serde_yaml_ng::from_value(fixture["identities"][0]["attestor"].clone())
            .expect("attestor grant");
    grant.validate().expect("valid grant");
    let directory = IdentityDirectory::new([
        (
            "drn:slack:user:tfixture:ufixture"
                .parse()
                .expect("slack subject"),
            "test-user".parse().expect("principal"),
        ),
        (
            "drn:discord:user::123456789012345678"
                .parse()
                .expect("discord subject"),
            "test-user".parse().expect("principal"),
        ),
    ])
    .expect("fixture identity mapping");
    let engine = PolicyEngine::new(include_str!("fixtures/policies.cedar"), &fixture_world())
        .expect("policy");
    for (subject, transport, action) in [
        (
            "drn:slack:user:tfixture:ufixture",
            "slack.test",
            "chat.slack.history.read",
        ),
        (
            "drn:slack:user:tfixture:ufixture",
            "slack.test",
            "chat.slack.members.read",
        ),
        (
            "drn:discord:user::123456789012345678",
            "discord.test",
            "chat.discord.history.read",
        ),
    ] {
        let subject: Subject = subject.parse().expect("valid subject");
        assert!(
            grant.permits(&AttestedSubject::one(subject.clone()).expect("attested subject")),
            "attestor must admit mapped {subject:?}"
        );
        let principal = directory.resolve(&subject).expect("mapped subject").clone();
        let decision = engine.authorize(PolicyRequest {
            principal,
            target: PolicyTarget::Capability {
                capability: action.parse().expect("action"),
                provider: "chat".parse().expect("provider"),
                effect: EffectKind::ReadOnly,
                risk: RiskLevel::Low,
            },
            context: PolicyContext {
                via: Some("dekopon-gatewayd".into()),
                agent: Some("fixture-agent".into()),
                transport: Some(transport.into()),
                ..Default::default()
            },
        });
        assert!(
            decision.allowed,
            "mapped attested {subject:?} may invoke {action}: {decision:?}"
        );
    }
    let foreign: Subject = "drn:discord:user::987654321098765432"
        .parse()
        .expect("foreign subject");
    assert!(
        !grant.permits(&AttestedSubject::one(foreign.clone()).expect("attested subject")),
        "unmapped namespace must not become an attestation"
    );
    assert!(directory.resolve(&foreign).is_none());
}

#[test]
fn cedar_allows_only_the_matching_transport_and_read_action() {
    let fixture = broker_fixture();
    let principal: PrincipalId = "test-user".parse().expect("principal");
    let provider: ProviderId = "chat".parse().expect("provider");
    let engine = PolicyEngine::new(include_str!("fixtures/policies.cedar"), &fixture_world())
        .expect("broker policy");
    for (action, transport) in [
        ("chat.slack.history.read", "slack.test"),
        ("chat.discord.history.read", "discord.test"),
    ] {
        for (current_transport, allowed) in [
            (transport, true),
            (
                if transport == "slack.test" {
                    "discord.test"
                } else {
                    "slack.test"
                },
                false,
            ),
            ("other", false),
        ] {
            let capability: CapabilityId = action.parse().expect("action");
            let decision = engine.authorize(PolicyRequest {
                principal: principal.clone(),
                target: PolicyTarget::Capability {
                    capability,
                    provider: provider.clone(),
                    effect: EffectKind::ReadOnly,
                    risk: RiskLevel::Low,
                },
                context: PolicyContext {
                    via: Some("dekopon-gatewayd".into()),
                    agent: Some("fixture-agent".into()),
                    transport: Some(current_transport.into()),
                    ..Default::default()
                },
            });
            assert_eq!(
                decision.allowed, allowed,
                "{action} on {current_transport}: {decision:?}"
            );
        }
    }
    let posted = engine.authorize(PolicyRequest {
        principal,
        target: PolicyTarget::Capability {
            capability: "chat.send".parse().expect("post"),
            provider,
            effect: EffectKind::ExternalWrite,
            risk: RiskLevel::High,
        },
        context: PolicyContext {
            via: Some("dekopon-gatewayd".into()),
            agent: Some("fixture-agent".into()),
            transport: Some("slack.test".into()),
            ..Default::default()
        },
    });
    assert!(!posted.allowed, "read grant cannot authorize a future post");
    assert_eq!(
        fixture["capabilities"]["chat"]["capabilities"]
            .as_mapping()
            .expect("capabilities")
            .len(),
        10
    );
}

#[test]
fn threads_read_is_granted_separately_from_history_read() {
    let principal: PrincipalId = "test-user".parse().expect("principal");
    let provider: ProviderId = "chat".parse().expect("provider");
    let authorize = |engine: &PolicyEngine, action: &str, transport: &str| {
        engine
            .authorize(PolicyRequest {
                principal: principal.clone(),
                target: PolicyTarget::Capability {
                    capability: action.parse().expect("action"),
                    provider: provider.clone(),
                    effect: EffectKind::ReadOnly,
                    risk: RiskLevel::Low,
                },
                context: PolicyContext {
                    via: Some("dekopon-gatewayd".into()),
                    agent: Some("fixture-agent".into()),
                    transport: Some(transport.into()),
                    ..Default::default()
                },
            })
            .allowed
    };
    let policies = include_str!("fixtures/policies.cedar");
    let full = PolicyEngine::new(policies, &fixture_world()).expect("fixture policy");
    assert!(authorize(&full, "chat.slack.threads.read", "slack.test"));
    assert!(!authorize(&full, "chat.slack.threads.read", "discord.test"));
    assert!(authorize(&full, "chat.slack.members.read", "slack.test"));
    assert!(!authorize(&full, "chat.slack.members.read", "discord.test"));
    let history_only = policies
        .split("\n\n")
        .filter(|block| !block.contains("chat.slack.threads.read"))
        .collect::<Vec<_>>()
        .join("\n\n");
    assert!(history_only.contains("chat.slack.history.read"));
    let history_only =
        PolicyEngine::new(&history_only, &fixture_world()).expect("history-only policy");
    assert!(authorize(
        &history_only,
        "chat.slack.history.read",
        "slack.test"
    ));
    assert!(!authorize(
        &history_only,
        "chat.slack.threads.read",
        "slack.test"
    ));
}

const LOCATE: &str = "chat.slack.canvas.locate";
const READ: &str = "chat.slack.canvas.read";

fn canvas_request(action: &str) -> PolicyRequest {
    PolicyRequest {
        principal: "test-user".parse().expect("principal"),
        target: PolicyTarget::Capability {
            capability: action.parse().expect("capability"),
            provider: "chat".parse().expect("provider"),
            effect: EffectKind::ReadOnly,
            risk: RiskLevel::Low,
        },
        context: PolicyContext {
            via: Some("dekopon-gatewayd".into()),
            agent: Some("fixture-agent".into()),
            transport: Some("slack.test".into()),
            conversation: Some(PolicyConversation {
                kind: "thread".into(),
                container: Some("tfixture".into()),
                id: "cfixture".into(),
                thread: Some("1760000000.000001".into()),
            }),
            ..Default::default()
        },
    }
}

#[test]
fn canvas_capabilities_require_the_scoped_principal_agent_transport_and_attested_thread() {
    let policies = include_str!("fixtures/policies.cedar");
    let engine = PolicyEngine::new(policies, &fixture_world()).expect("broker policy");
    for action in [LOCATE, READ] {
        let allowed = canvas_request(action);
        assert!(engine.authorize(allowed.clone()).allowed);
        let variants: &[fn(&mut PolicyRequest)] = &[
            |request| request.principal = "other-user".parse().expect("other principal"),
            |request| request.context.agent = Some("foreign-agent".into()),
            |request| request.context.transport = Some("discord.test".into()),
            |request| request.context.conversation = None,
            |request| {
                request.context.conversation.as_mut().unwrap().container = Some("tforeign".into())
            },
            |request| request.context.conversation.as_mut().unwrap().id = "cforeign".into(),
            |request| request.context.conversation.as_mut().unwrap().thread = None,
            |request| request.context.conversation.as_mut().unwrap().kind = "channel".into(),
        ];
        for (index, variant) in variants.iter().enumerate() {
            let mut request = allowed.clone();
            variant(&mut request);
            assert!(
                !engine.authorize(request).allowed,
                "{action}, variant {index}"
            );
        }
    }
    let read_without_lookup_grant = policies
        .split("\n\n")
        .filter(|block| !block.contains("@id(\"slack-canvas-locate-on-attested-thread\")"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let engine =
        PolicyEngine::new(&read_without_lookup_grant, &fixture_world()).expect("read-only policy");
    assert!(engine.authorize(canvas_request(READ)).allowed);
    assert!(!engine.authorize(canvas_request(LOCATE)).allowed);
}

#[test]
fn canvas_content_policy_fences_host_path_method_query_and_closed_markdown_body() {
    let engine = PolicyEngine::new(include_str!("fixtures/policies.cedar"), &fixture_world())
        .expect("policy");
    let body = r#"{"canvas_id":"F0FIXTURE","content_type":"markdown"}"#;
    let path = "/api/canvases.getContent";
    for (method, host, path, query, body, allowed) in [
        ("POST", "slack.com", path, "", body, true),
        ("GET", "slack.com", path, "", body, false),
        ("POST", "fixture.invalid", path, "", body, false),
        ("POST", "slack.com", "/api/canvases.edit", "", body, false),
        ("POST", "slack.com", path, "canvas_id=F0OTHER", body, false),
        ("POST", "slack.com", path, "", "[]", false),
        ("POST", "slack.com", path, "", "{}", false),
        (
            "POST",
            "slack.com",
            path,
            "",
            r#"{"canvas_id":"F0FIXTURE","content_type":"html"}"#,
            false,
        ),
        (
            "POST",
            "slack.com",
            path,
            "",
            r#"{"canvas_id":"F0FIXTURE","content_type":"markdown","extra":false}"#,
            false,
        ),
        (
            "POST",
            "slack.com",
            path,
            "",
            r#"{"canvas_id":5,"content_type":"markdown"}"#,
            false,
        ),
    ] {
        let decision = engine.authorize_http(
            canvas_request(READ),
            HttpRequestFacts {
                method: method.into(),
                host: host.into(),
                path: path.into(),
                query: query.into(),
                headers: vec![],
                body: RequestBody::Buffered(body.as_bytes().to_vec()),
                content_type: Some("application/json".into()),
            },
        );
        assert_eq!(
            decision.allowed, allowed,
            "{method} {host} {path}?{query} {body}: {decision:?}"
        );
    }
}

#[test]
fn message_commands_are_proposed_and_permitted_only_under_their_own_grant() {
    let fixture = broker_fixture();
    let manifest = provider::manifest::<Chat>().expect("manifest");
    let policies = include_str!("fixtures/policies.cedar");
    let engine = PolicyEngine::new(policies, &fixture_world()).expect("fixture policy");
    let secrets: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(include_str!("fixtures/secret-map.yaml")).expect("secret map");
    let bound = secrets["secrets"]
        .as_sequence()
        .expect("secrets")
        .iter()
        .flat_map(|secret| secret["bindings"].as_sequence().expect("bindings"))
        .flat_map(|binding| binding["capabilities"].as_sequence().expect("capabilities"))
        .map(|capability| capability.as_str().expect("capability").to_owned())
        .collect::<Vec<_>>();
    assert!(!bound.is_empty());
    let ts = "1700000000.000100";
    for (verb, argv, input) in [
        (
            "post",
            vec!["slack", "message", "post", "hi"],
            serde_json::json!({"text": "hi"}),
        ),
        (
            "edit",
            vec!["slack", "message", "edit", ts, "hi"],
            serde_json::json!({"ts": ts, "text": "hi"}),
        ),
        (
            "delete",
            vec!["slack", "message", "delete", ts],
            serde_json::json!({"ts": ts}),
        ),
        (
            "permalink",
            vec!["slack", "message", "permalink", ts],
            serde_json::json!({"ts": ts}),
        ),
    ] {
        let action = format!("chat.slack.message.{verb}");
        let argv = argv.into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert!(
            matches!(
                provider::command::<Chat>(&argv, false),
                CommandRunOutcome::Proposed { capability, input: proposed, secret_use: None }
                    if capability.as_str() == action && proposed == input
            ),
            "{action}"
        );
        let entry = &fixture["capabilities"]["chat"]["capabilities"][action.as_str()];
        assert!(entry["constraints"]["timeoutMs"].is_u64(), "{action}");
        assert!(entry["constraints"]["http"].is_null(), "{action}");
        assert!(!bound.contains(&action), "{action}");
        let declared = manifest
            .capabilities
            .iter()
            .find(|capability| capability.id.as_str() == action)
            .expect("declared capability");
        let request = PolicyRequest {
            principal: "test-user".parse().expect("principal"),
            target: PolicyTarget::Capability {
                capability: action.parse().expect("capability"),
                provider: "chat".parse().expect("provider"),
                effect: declared.effect,
                risk: declared.risk,
            },
            context: canvas_request(&action).context,
        };
        assert!(engine.authorize(request.clone()).allowed, "{action}");
        let variants: &[fn(&mut PolicyRequest)] = &[
            |request| request.principal = "other-user".parse().expect("other principal"),
            |request| request.context.agent = Some("foreign-agent".into()),
            |request| request.context.transport = Some("discord.test".into()),
            |request| request.context.conversation = None,
        ];
        for (index, variant) in variants.iter().enumerate() {
            let mut refused = request.clone();
            variant(&mut refused);
            assert!(
                !engine.authorize(refused).allowed,
                "{action}, variant {index}"
            );
        }
        let ungranted = policies
            .split("\n\n")
            .filter(|block| !block.contains(&format!("\"{action}\"")))
            .collect::<Vec<_>>()
            .join("\n\n");
        assert_ne!(ungranted.len(), policies.len(), "{action} has a grant");
        let ungranted = PolicyEngine::new(&ungranted, &fixture_world()).expect("policy");
        assert!(!ungranted.authorize(request).allowed, "{action}");
    }
}
