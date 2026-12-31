mod fixtures;

use dekopon_broker::{AttestorGrant, IdentityDirectory};
use dekopon_chat_provider::Chat;
use dekopon_core::{AttestedSubject, PrincipalId, ProviderId, RiskLevel, SecretSinkKind, Subject};
use dekopon_policy::{
    HttpRequestFacts, PolicyContext, PolicyConversation, PolicyEngine, PolicyRequest, PolicyTarget,
    PolicyWorld, RequestBody, SecretSelection,
};
use dekopon_provider_sdk::provider;
use dekopon_provider_sdk::{CommandRunOutcome, EffectKind};
use fixtures::{TestResult, broker_fixture};

fn fixture_world() -> TestResult<PolicyWorld> {
    let provider: ProviderId = "chat".parse()?;
    let capabilities = provider::manifest::<Chat>()?
        .capabilities
        .into_iter()
        .map(|capability| capability.id)
        .map(|capability| (capability, provider.clone()));
    let world = PolicyWorld::new(
        ["test-user".parse()?, "other-user".parse()?, "room".parse()?],
        capabilities,
    )?;
    let secrets = [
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
    .into_iter()
    .map(|name| format!("drn:secret:chat/{name}").parse())
    .collect::<Result<Vec<_>, _>>()?;
    Ok(world.with_secrets(secrets))
}

#[test]
fn attested_mapped_subjects_pass_invocation_authority_gates() -> TestResult {
    let fixture = broker_fixture()?;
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
    let engine = PolicyEngine::new(include_str!("fixtures/policies.cedar"), &fixture_world()?)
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
    Ok(())
}

#[test]
fn native_history_grants_require_matching_transport_and_deny_posts() -> TestResult {
    let fixture = broker_fixture()?;
    let world = fixture_world()?;
    let principal: PrincipalId = "test-user".parse()?;
    let provider: ProviderId = "chat".parse()?;
    for (service, sink, conversation) in [
        (
            "slack",
            SecretSinkKind::HttpBearer,
            PolicyConversation {
                kind: "thread".into(),
                container: Some("tfixture".into()),
                id: "cfixture".into(),
                thread: Some("1760000000.000001".into()),
            },
        ),
        (
            "discord",
            SecretSinkKind::HttpBot,
            PolicyConversation {
                kind: "channel".into(),
                container: Some("234567890123456789".into()),
                id: "345678901234567890".into(),
                thread: None,
            },
        ),
    ] {
        let prefix = format!("{service}-history");
        let read_id = format!(r#"@id("{prefix}-on-{service}")"#);
        let secret_id = format!(r#"@id("{prefix}-agent-secret")"#);
        let policy = include_str!("fixtures/policies.cedar")
            .split("\n\n")
            .filter(|block| block.starts_with(&read_id) || block.starts_with(&secret_id))
            .collect::<Vec<_>>()
            .join("\n\n");
        let engine = PolicyEngine::new(&policy, &world)?;
        let argv = [service, "get", "last", "1"].map(str::to_owned);
        let CommandRunOutcome::Proposed {
            capability,
            input,
            secret_use: None,
        } = provider::command::<Chat>(&argv, false)
        else {
            panic!("{argv:?} must propose a read without naming a secret");
        };
        assert_eq!(capability.as_str(), format!("chat.{service}.history.read"));
        assert_eq!(input, serde_json::json!({"count":1}));
        let read = PolicyTarget::Capability {
            capability: capability.clone(),
            provider: provider.clone(),
            effect: EffectKind::ReadOnly,
            risk: RiskLevel::Low,
        };
        let post = PolicyTarget::Capability {
            capability: format!("chat.{service}.message.post").parse()?,
            provider: provider.clone(),
            effect: EffectKind::ExternalWrite,
            risk: RiskLevel::Medium,
        };
        let authorize = |target, transport: &str| {
            engine.authorize(PolicyRequest {
                principal: principal.clone(),
                target,
                context: PolicyContext {
                    via: Some("dekopon-gatewayd".into()),
                    agent: Some("fixture-agent".into()),
                    transport: Some(transport.into()),
                    conversation: Some(conversation.clone()),
                    ..Default::default()
                },
            })
        };
        let transport = format!("{service}.test");
        for current in ["slack.test", "discord.test", "other"] {
            let decision = authorize(read.clone(), current);
            assert_eq!(
                decision.allowed,
                current == transport,
                "{service} on {current}: {decision:?}"
            );
        }
        assert!(!authorize(post, &transport).allowed, "{service} post");
        for (selection, allowed) in [
            (SecretSelection::Default, true),
            (SecretSelection::Proposed, false),
        ] {
            let decision = authorize(
                PolicyTarget::SecretUse {
                    secret: format!("drn:secret:chat/{prefix}-agent").parse()?,
                    capability: capability.clone(),
                    provider: provider.clone(),
                    sink,
                    selection,
                },
                &transport,
            );
            assert_eq!(
                decision.allowed, allowed,
                "{service} {selection:?}: {decision:?}"
            );
        }
    }
    assert_eq!(
        fixture["capabilities"]["chat"]["capabilities"]
            .as_mapping()
            .expect("capabilities")
            .len(),
        10
    );
    Ok(())
}

#[test]
fn threads_read_is_granted_separately_from_history_read() -> TestResult {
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
    let full = PolicyEngine::new(policies, &fixture_world()?).expect("fixture policy");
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
        PolicyEngine::new(&history_only, &fixture_world()?).expect("history-only policy");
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
    Ok(())
}

const LOCATE: &str = "chat.slack.canvas.locate";
const READ: &str = "chat.slack.canvas.read";

fn canvas_request(action: &str) -> TestResult<PolicyRequest> {
    Ok(PolicyRequest {
        principal: "test-user".parse()?,
        target: PolicyTarget::Capability {
            capability: action.parse()?,
            provider: "chat".parse()?,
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
    })
}

#[test]
fn canvas_capabilities_require_the_scoped_principal_agent_transport_and_attested_thread()
-> TestResult {
    let policies = include_str!("fixtures/policies.cedar");
    let engine = PolicyEngine::new(policies, &fixture_world()?).expect("broker policy");
    for action in [LOCATE, READ] {
        let allowed = canvas_request(action)?;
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
        PolicyEngine::new(&read_without_lookup_grant, &fixture_world()?).expect("read-only policy");
    assert!(engine.authorize(canvas_request(READ)?).allowed);
    assert!(!engine.authorize(canvas_request(LOCATE)?).allowed);
    Ok(())
}

#[test]
fn canvas_content_policy_fences_host_path_method_query_and_closed_markdown_body() -> TestResult {
    let engine = PolicyEngine::new(include_str!("fixtures/policies.cedar"), &fixture_world()?)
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
            canvas_request(READ)?,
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
    Ok(())
}

#[test]
fn message_commands_are_proposed_and_permitted_only_under_their_own_grant() -> TestResult {
    let fixture = broker_fixture()?;
    let manifest = provider::manifest::<Chat>().expect("manifest");
    let policies = include_str!("fixtures/policies.cedar");
    let engine = PolicyEngine::new(policies, &fixture_world()?).expect("fixture policy");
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
            context: canvas_request(&action)?.context,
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
        let ungranted = PolicyEngine::new(&ungranted, &fixture_world()?).expect("policy");
        assert!(!ungranted.authorize(request).allowed, "{action}");
    }
    Ok(())
}

#[tokio::test]
async fn search_requires_the_speaker_agent_transport_scope_and_mapped_room() -> TestResult {
    use dekopon_broker::{
        Attestation, AuthenticatedContext, Broker, BrokerLimits, ChatScopeClaim, ConstraintCatalog,
        ConstraintSet,
    };
    use dekopon_broker_host::{BrokerHostLimits, BrokerProviderRegistry};
    use dekopon_core::Actor;

    let component = std::env::var_os("DEKOPON_PROVIDER_COMPONENT").expect("built chat component");
    let fixture = broker_fixture()?;
    let limits = BrokerHostLimits {
        max_http_requests: serde_yaml_ng::from_value(
            fixture["hostLimits"]["maxHttpRequests"].clone(),
        )?,
        ..Default::default()
    };
    let registry = BrokerProviderRegistry::load([component], limits).await?;
    let grant = serde_yaml_ng::from_value(fixture["identities"][0]["attestor"].clone())?;
    let mut sets = Vec::new();
    for capability in provider::manifest::<Chat>()?.capabilities {
        let config = &fixture["capabilities"]["chat"]["capabilities"][capability.id.as_str()];
        if !config.is_null() {
            sets.push((
                capability.id,
                ConstraintSet {
                    provider: "chat".parse()?,
                    effect: capability.effect,
                    risk: capability.risk,
                    egress_profile: None,
                    constraints: serde_yaml_ng::from_value(config["constraints"].clone())?,
                },
            ));
        }
    }
    let speaker = "drn:slack:user:tfixture:ufixture";
    let other = "drn:slack:user:tfixture:uother";
    let discord = "drn:discord:user::123456789012345678";
    let identities = IdentityDirectory::new([
        (speaker.parse()?, "test-user".parse()?),
        (discord.parse()?, "test-user".parse()?),
        (other.parse()?, "other-user".parse()?),
        (
            "drn:slack:channel:tfixture:cmapped".parse()?,
            "room".parse()?,
        ),
    ])?;
    let policies = format!(
        r#"{}
@id("search-prompt")
permit(principal, action == Dekopon::Action::"agent.prompt", resource);
@id("only-thread")
permit(principal == Dekopon::Principal::"other-user",
       action == Dekopon::Action::"chat.slack.history.read", resource);
@id("search-agent")
forbid(principal, action in [Dekopon::Action::"chat.slack.threads.read",
                             Dekopon::Action::"chat.discord.history.read"], resource)
unless {{ context has agent && context.agent == "fixture-agent" }};
"#,
        include_str!("fixtures/policies.cedar")
    );
    let broker = Broker::new(
        registry,
        "test-broker".parse()?,
        PolicyEngine::new(&policies, &fixture_world()?)?,
        ConstraintCatalog::new(sets)?,
        identities,
        BrokerLimits::default(),
    )?;
    let peer = AuthenticatedContext::new(
        "test-gateway".parse()?,
        Actor::Service {
            principal: "test-gateway".parse()?,
        },
    )?;

    for (service, user, conversation) in [
        (
            "slack",
            speaker,
            serde_json::json!({"kind":"thread","container":"tfixture","id":"cfixture","thread":"1760000000.000001"}),
        ),
        (
            "discord",
            discord,
            serde_json::json!({"kind":"thread","container":"234","id":"345","thread":"456"}),
        ),
    ] {
        let scope: ChatScopeClaim = serde_json::from_value(serde_json::json!({
            "transport":format!("{service}.test"),"kind":service,"conversation":conversation,"trigger":"message"
        }))?;
        let attest = |user: &str, agent: &str, scope| -> TestResult<_> {
            Ok(Attestation {
                subjects: AttestedSubject::one(user.parse()?)?,
                agent: agent.parse()?,
                scope,
                invocation: None,
            })
        };
        let claim = attest(user, "fixture-agent", Some(scope.clone()))?;
        let argv = [service, "search", "blue tiles"].map(str::to_owned);
        let CommandRunOutcome::Proposed {
            capability,
            input,
            secret_use: None,
        } = broker
            .run_command(&peer, Some(&grant), Some(&claim), "chat", &argv, false)
            .await?
        else {
            panic!("expected one read proposal")
        };
        assert_eq!(input, serde_json::json!({"search":"blue tiles"}));
        let resolve = |user: &str, agent: &str, scope| -> TestResult<_> {
            let claim = attest(user, agent, scope)?;
            let (context, refused) = broker.resolve_context(&peer, Some(&grant), &claim);
            assert!(
                refused.is_none(),
                "session refused: {:?}",
                refused.map(|r| r.reason)
            );
            Ok(context)
        };
        let allowed = resolve(user, "fixture-agent", Some(scope.clone()))?;
        assert!(broker.authorize_invocation(&allowed, &capability).is_ok());
        assert!(
            broker.command_word_help(&allowed)["chat"].contains(&format!("chat {service} search"))
        );
        let denial = |context: &AuthenticatedContext| {
            broker
                .authorize_invocation(context, &capability)
                .err()
                .map(|r| r.reason)
        };
        assert_eq!(
            denial(&resolve(user, "fixture-agent", None)?),
            Some("chat-scope-required")
        );
        assert_eq!(
            denial(&resolve(user, "different", Some(scope.clone()))?),
            Some("policy-denied")
        );
        let mut wrong = scope.clone();
        wrong.transport = "other.test".parse()?;
        assert_eq!(
            denial(&resolve(user, "fixture-agent", Some(wrong))?),
            Some("policy-denied")
        );
        if service == "slack" {
            let restricted = resolve(other, "fixture-agent", Some(scope.clone()))?;
            assert!(
                broker
                    .authorize_invocation(&restricted, &"chat.slack.history.read".parse()?)
                    .is_ok()
            );
            assert_eq!(denial(&restricted), Some("policy-denied"));
            let mut mapped = scope;
            mapped.conversation.id = "cmapped".into();
            let context = resolve(user, "fixture-agent", Some(mapped))?;
            assert_eq!(context.space_binding().unwrap().principal.as_str(), "room");
            assert_eq!(denial(&context), Some("policy-denied"));
        }
    }
    Ok(())
}
