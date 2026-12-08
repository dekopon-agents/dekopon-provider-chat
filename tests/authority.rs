use dekopon_broker::{AttestorGrant, IdentityDirectory};
use dekopon_core::{AttestedSubject, CapabilityId, PrincipalId, ProviderId, RiskLevel, Subject};
use dekopon_policy::{PolicyContext, PolicyEngine, PolicyRequest, PolicyTarget, PolicyWorld};
use dekopon_provider_sdk::EffectKind;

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
        ]
        .map(|name| {
            format!("drn:secret:chat/{name}")
                .parse()
                .expect("fixture secret")
        }),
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
    let world = PolicyWorld::new(
        ["test-user".parse().expect("principal")],
        [
            (
                "chat.slack.history.read".parse().expect("slack action"),
                "chat".parse().expect("provider"),
            ),
            (
                "chat.discord.history.read".parse().expect("discord action"),
                "chat".parse().expect("provider"),
            ),
            (
                "chat.slack.threads.read".parse().expect("threads action"),
                "chat".parse().expect("provider"),
            ),
            (
                "chat.slack.members.read".parse().expect("roster action"),
                "chat".parse().expect("provider"),
            ),
        ],
    )
    .expect("world");
    let engine = PolicyEngine::new(
        include_str!("fixtures/policies.cedar"),
        &fixture_secret_world(world),
    )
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
    let world = PolicyWorld::new(
        [principal.clone()],
        [
            (
                "chat.slack.history.read".parse().expect("action"),
                provider.clone(),
            ),
            (
                "chat.discord.history.read".parse().expect("action"),
                provider.clone(),
            ),
            (
                "chat.slack.threads.read".parse().expect("action"),
                provider.clone(),
            ),
            (
                "chat.slack.members.read".parse().expect("action"),
                provider.clone(),
            ),
            (
                "chat.send".parse().expect("future post action"),
                provider.clone(),
            ),
        ],
    )
    .expect("policy world");
    let engine = PolicyEngine::new(
        include_str!("fixtures/policies.cedar"),
        &fixture_secret_world(world),
    )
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
        4
    );
}

#[test]
fn threads_read_is_granted_separately_from_history_read() {
    let principal: PrincipalId = "test-user".parse().expect("principal");
    let provider: ProviderId = "chat".parse().expect("provider");
    let world = || {
        fixture_secret_world(
            PolicyWorld::new(
                [principal.clone()],
                [
                    "chat.slack.history.read",
                    "chat.slack.threads.read",
                    "chat.slack.members.read",
                    "chat.discord.history.read",
                ]
                .map(|action| (action.parse().expect("action"), provider.clone())),
            )
            .expect("policy world"),
        )
    };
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
    let full = PolicyEngine::new(policies, &world()).expect("fixture policy");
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
    let history_only = PolicyEngine::new(&history_only, &world()).expect("history-only policy");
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
