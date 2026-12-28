use dekopon_chat_provider::Chat;
use dekopon_provider_sdk::{CommandRunOutcome, EffectKind, RiskLevel, provider};
use dekopon_provider_sdk_testkit::{Harness, Native};
use serde_json::{Value, json};

use super::{COMPONENT_REQUIRED, component_path};

const TS: &str = "1700000000.000100";

fn run(words: &[&str], stdin_piped: bool) -> CommandRunOutcome {
    let argv = words
        .iter()
        .map(|word| (*word).to_owned())
        .collect::<Vec<_>>();
    provider::command::<Chat>(&argv, stdin_piped)
}

const POSTS: [(&str, &str); 3] = [
    ("slack", "chat.slack.message.post"),
    ("discord", "chat.discord.message.post"),
    ("whatsapp", "chat.whatsapp.message.post"),
];

fn commands() -> impl Iterator<Item = (Vec<&'static str>, &'static str, Value)> {
    let posts = POSTS.into_iter().flat_map(|(service, capability)| {
        let text = "- a list item\nsecond line 🧭  ";
        [
            (
                vec![service, "message", "post", text],
                capability,
                json!({"text": text}),
            ),
            (vec![service, "message", "post"], capability, json!({})),
        ]
    });
    posts.chain([
        (
            vec!["slack", "message", "edit", TS, "fixed text"],
            "chat.slack.message.edit",
            json!({"ts": TS, "text": "fixed text"}),
        ),
        (
            vec!["slack", "message", "delete", TS],
            "chat.slack.message.delete",
            json!({"ts": TS}),
        ),
        (
            vec!["slack", "message", "permalink", TS],
            "chat.slack.message.permalink",
            json!({"ts": TS}),
        ),
    ])
}

#[test]
fn native_message_commands_propose_their_capability_with_exactly_the_named_inputs() {
    for (words, capability, input) in commands() {
        assert!(
            matches!(
                run(&words, false),
                CommandRunOutcome::Proposed { capability: proposed, input: value, secret_use: None }
                    if proposed.as_str() == capability && value == input
            ),
            "{words:?}"
        );
    }
}

#[test]
fn native_message_manifest_marks_writes_medium_and_permalink_read_only_low() {
    let manifest = provider::manifest::<Chat>().expect("manifest");
    let posts = POSTS.map(|(_, id)| {
        (
            id,
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(null),
        )
    });
    for (id, effect, risk, required) in posts.into_iter().chain([
        (
            "chat.slack.message.edit",
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(["ts", "text"]),
        ),
        (
            "chat.slack.message.delete",
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(["ts"]),
        ),
        (
            "chat.slack.message.permalink",
            EffectKind::ReadOnly,
            RiskLevel::Low,
            json!(["ts"]),
        ),
    ]) {
        let capability = manifest
            .capabilities
            .iter()
            .find(|capability| capability.id.as_str() == id)
            .expect("message capability in manifest");
        assert_eq!(capability.effect, effect, "{id}");
        assert_eq!(capability.risk, risk, "{id}");
        assert_eq!(capability.input_schema["additionalProperties"], false);
        assert_eq!(capability.input_schema["required"], required, "{id}");
    }
}

#[test]
fn native_post_names_the_command_on_blank_or_piped_input_and_refuses_a_second_argument() {
    for (service, _) in POSTS {
        for (text, piped, reason) in [
            ("", false, "TEXT must not be blank"),
            (" \t\n", false, "TEXT must not be blank"),
            (
                "update",
                true,
                "pass TEXT as an argument; stdin is not read",
            ),
        ] {
            let words = [service, "message", "post", text];
            let CommandRunOutcome::Failed { error } = run(&words, piped) else {
                panic!("{words:?} must fail");
            };
            assert_eq!(
                error.message,
                format!("chat {service} message post: {reason}")
            );
        }
        let CommandRunOutcome::Rendered { status, stderr, .. } =
            run(&[service, "message", "post", "update", "extra"], false)
        else {
            panic!("unexpected second argument accepted for {service}");
        };
        assert_eq!(status, 2);
        assert!(stderr.contains("unexpected argument 'extra'"));
    }
}

#[test]
fn native_message_commands_refuse_a_bad_timestamp_missing_or_blank_text_and_piped_stdin() {
    for words in [
        &["slack", "message", "edit", "notats", "hi"][..],
        &["slack", "message", "delete", "1700000000.1"],
        &["slack", "message", "permalink", "0700000000.000100"],
        &["slack", "message", "delete", "1700000000.000100;pwd"],
    ] {
        let CommandRunOutcome::Failed { error } = run(words, false) else {
            panic!("{words:?} must be a usage error");
        };
        assert!(
            error
                .message
                .contains("TS must be a Slack timestamp like 1760000000.000100"),
            "{words:?}: {}",
            error.message
        );
    }
    assert!(matches!(
        run(&["slack", "message", "edit", TS], false),
        CommandRunOutcome::Rendered { status: 2, .. }
    ));
    for words in [
        &["slack", "message", "edit", TS, "  "][..],
        &["slack", "message", "post", ""],
    ] {
        let CommandRunOutcome::Failed { error } = run(words, false) else {
            panic!("{words:?} must be a usage error");
        };
        assert!(error.message.contains("TEXT"), "{}", error.message);
    }
    for (words, _, _) in commands() {
        assert!(
            matches!(run(&words, true), CommandRunOutcome::Failed { .. }),
            "{words:?}"
        );
    }
}

#[test]
fn message_capabilities_make_no_http_request_and_refuse_bad_input() {
    let component = component_path().expect(COMPONENT_REQUIRED);
    for (_, capability, input) in commands() {
        let output = Harness::<Chat>::get(&component)
            .call(capability, input.clone())
            .expect("component call");
        assert_eq!(output.status, 0, "{capability}: {}", output.stderr);
        assert!(output.http_calls.is_empty(), "{capability}");
        assert!(output.http_request.is_none(), "{capability}");
        assert!(output.stdout.is_empty(), "{capability}");
        let native = Native::<Chat>::new();
        let result = native.call(capability, &input.to_string());
        assert_eq!(result.status, 0, "{capability}: {}", result.stderr);
        assert!(native.requests().is_empty(), "{capability}");
    }
    let invalid_posts = POSTS.into_iter().flat_map(|(_, id)| {
        [
            (id, json!({"text": " "})),
            (id, json!({"text": "hi", "channel": "C1"})),
            (id, json!({"text": "hi", "number": "123"})),
            (id, json!({"text": "hi", "user": "U1"})),
        ]
    });
    for (capability, input) in invalid_posts.chain([
        (
            "chat.slack.message.edit",
            json!({"ts": "notats", "text": "hi"}),
        ),
        ("chat.slack.message.edit", json!({"ts": TS})),
        ("chat.slack.message.delete", json!({"ts": "1700000000.1"})),
        ("chat.slack.message.permalink", json!({})),
    ]) {
        let output = Harness::<Chat>::get(&component)
            .call(capability, input.clone())
            .expect("component call");
        assert_ne!(output.status, 0, "{capability} {input}");
        assert!(output.http_calls.is_empty(), "{capability} {input}");
    }
}

#[test]
fn native_help_lists_the_message_commands_and_limits_edit_and_delete_to_own_messages() {
    let CommandRunOutcome::Rendered { stdout, status, .. } = run(&["--help"], false) else {
        panic!("expected rendered help");
    };
    assert_eq!(status, 0);
    for line in [
        "  chat slack message post [TEXT]   ",
        "  chat slack message edit TS TEXT  replace the text of your message TS\n",
        "  chat slack message delete TS     delete your message TS\n",
        "  chat slack message permalink TS  ",
    ] {
        assert!(stdout.contains(line), "{line}");
    }
    let CommandRunOutcome::Rendered { stdout, status, .. } =
        run(&["slack", "message", "--help"], false)
    else {
        panic!("expected rendered help");
    };
    assert_eq!(status, 0);
    for verb in ["post", "edit", "delete", "permalink"] {
        assert!(
            stdout
                .lines()
                .any(|line| line.trim_start().starts_with(verb)),
            "{verb}"
        );
    }
}
