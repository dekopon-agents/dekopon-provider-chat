use dekopon_capability::ChatSlot;
use dekopon_chat_provider::Chat;
use dekopon_provider_sdk::{CommandRunOutcome, provider};
use dekopon_provider_sdk_testkit::{ChildScript, Harness, HttpScript, Native};
use serde_json::{Value, json};

use super::{COMPONENT_REQUIRED, component_path, response};

const TS: &str = "1760000000.000002";
const FILE: &str = "F0SYNTH";
const LOOKUP: &str = "chat.slack.canvas.locate";
const READ: &str = "chat.slack.canvas.read";
const SCRIPT: &str = "chat slack canvas locate 1760000000.000002 F0SYNTH";
const MARKDOWN: &str = "# Fixture notes\n\n- Review offline tests\n";
const GET: &str =
    "https://slack.com/api/conversations.replies?oldest=1760000000.000002&inclusive=true&limit=10";
const POST: &str = "https://slack.com/api/canvases.getContent";

fn input() -> Value {
    json!({"message_ts": TS, "file_id": FILE})
}

fn attach(ts: &str, id: &str, mime: &str) -> Value {
    json!({"ts": ts, "files": [{"id": id, "mimetype": mime, "url_private": "https://fixture.invalid/hidden"}]})
}

fn page(message: Value) -> Value {
    json!({"ok": true, "has_more": true, "messages": [message]})
}

fn child(result: Value) -> ChildScript {
    ChildScript {
        script: SCRIPT.into(),
        stdout: json!({"input": input(), "result": result})
            .to_string()
            .into_bytes(),
        ..Default::default()
    }
}

#[test]
fn canvas_commands_accept_only_canonical_message_and_file_ids() {
    for (verb, id) in [("read", READ), ("locate", LOOKUP)] {
        let argv = ["slack", "canvas", verb, TS, FILE].map(str::to_owned);
        assert!(matches!(
            provider::command::<Chat>(&argv, false),
            CommandRunOutcome::Proposed { capability, input: value, secret_use: None }
                if capability.as_str() == id && value == input()
        ));
        assert!(matches!(
            provider::command::<Chat>(&argv, true),
            CommandRunOutcome::Failed { .. }
        ));
        for (ts, file) in [
            ("1760000000.1", FILE),
            ("1760000000.000002;pwd", FILE),
            (TS, "F;WHOAMI"),
            (TS, "https://fixture.invalid/file"),
            (TS, "F"),
            (TS, "flower"),
        ] {
            let argv = ["slack", "canvas", verb, ts, file].map(str::to_owned);
            assert!(matches!(
                provider::command::<Chat>(&argv, false),
                CommandRunOutcome::Failed { .. }
            ));
        }
    }
}

#[test]
fn native_locate_matches_exact_canvas_on_exact_message_and_reads_only_one_page() {
    for (result, expected) in [
        (
            page(attach(TS, FILE, "application/vnd.slack-docs")),
            json!({"Ok":"Canvas"}),
        ),
        (
            page(attach(
                "1760000000.000001",
                FILE,
                "application/vnd.slack-docs",
            )),
            json!({"Err":"AttachmentMissing"}),
        ),
        (
            page(attach(TS, "F0OTHER", "application/vnd.slack-docs")),
            json!({"Err":"AttachmentMissing"}),
        ),
        (
            page(attach(TS, FILE, "image/png")),
            json!({"Err":"UnsupportedAttachment"}),
        ),
        (
            json!({"ok":false,"error":"not_in_channel","detail":"private"}),
            json!({"Err":{"History":{"Permission":{"Slack":"not_in_channel"}}}}),
        ),
    ] {
        let native =
            Native::<Chat>::new().http(HttpScript::new("slack.com", "GET", response(result)));
        let output = native.call(LOOKUP, &input().to_string());
        assert_eq!(output.status, 0, "{}", output.stderr);
        let reply: Value = serde_json::from_slice(&output.stdout).expect("lookup reply");
        assert_eq!(reply, json!({"input": input(), "result": expected}));
        assert_request(&native, "GET", GET);
    }
}

#[test]
fn component_lookup_and_read_produce_markdown_with_one_exact_post()
-> Result<(), Box<dyn std::error::Error>> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let fixture: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(include_str!("../fixtures/broker.yaml"))?;
    let template = serde_yaml_ng::from_value(
        fixture["capabilities"]["chat"]["capabilities"][LOOKUP]["constraints"]["http"]
            ["requestTemplates"][0]
            .clone(),
    )?;
    let lookup = Harness::<Chat>::get(&component)
        .template(template)
        .chat_slot(ChatSlot::ConversationId, "Cfixture")
        .chat_slot(ChatSlot::ConversationThread, "1760000000.000001")
        .http(HttpScript::new(
            "localhost",
            "GET",
            response(page(attach(TS, FILE, "application/vnd.slack-docs"))),
        ));
    let origin = lookup.origin().expect("fixture origin").to_owned();
    let lookup = lookup
        .settings(json!({"slackBaseUrl": origin}))
        .call(LOOKUP, input())?;
    assert_eq!(lookup.status, 0, "{}", lookup.stderr);
    assert_eq!(lookup.http_calls.len(), 1);
    let uri = lookup.http_request.expect("lookup request").uri;
    assert!(
        uri.contains("channel=Cfixture") && uri.contains("ts=1760000000.000001"),
        "{uri}"
    );
    let transcript = ChildScript {
        script: SCRIPT.into(),
        stdout: lookup.stdout,
        ..Default::default()
    };
    let read = Harness::<Chat>::get(&component)
        .child(transcript.clone())
        .http(HttpScript::new(
            "localhost",
            "POST",
            response(json!({"ok":true,"content":MARKDOWN})),
        ));
    let origin = read.origin().expect("fixture origin").to_owned();
    let read = read
        .settings(json!({"slackBaseUrl": origin}))
        .call(READ, input())?;
    assert_eq!(read.status, 0, "{}", read.stderr);
    assert_eq!(read.children.len(), 1);
    assert_eq!(read.http_calls.len(), 1);
    let expected = json!({"canvasId": FILE, "messageTs": TS, "markdown": MARKDOWN});
    assert_eq!(serde_json::from_slice::<Value>(&read.stdout)?, expected);

    let native = Native::<Chat>::new()
        .child(transcript)
        .http(HttpScript::new(
            "slack.com",
            "POST",
            response(json!({"ok":true,"content":MARKDOWN})),
        ));
    let output = native.call(READ, &input().to_string());
    assert_eq!(output.status, 0, "{}", output.stderr);
    assert_request(&native, "POST", POST);
    assert_eq!(
        serde_json::from_slice::<Value>(&native.requests()[0].body)?,
        json!({"canvas_id": FILE, "content_type": "markdown"})
    );
    Ok(())
}

#[test]
fn component_never_posts_without_a_successful_exact_lookup()
-> Result<(), Box<dyn std::error::Error>> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let lookup = Harness::<Chat>::get(&component).http(HttpScript::new(
        "localhost",
        "GET",
        super::refusal(429, "", Some("30")),
    ));
    let origin = lookup.origin().expect("fixture origin").to_owned();
    let lookup = lookup
        .settings(json!({"slackBaseUrl": origin}))
        .call(LOOKUP, input())?;
    assert_eq!(lookup.status, 0);
    assert_eq!(lookup.http_calls.len(), 1);
    let limited = Harness::<Chat>::get(&component)
        .child(ChildScript {
            script: SCRIPT.into(),
            stdout: lookup.stdout,
            ..Default::default()
        })
        .call(READ, input())?;
    assert_eq!(limited.status, 75);
    assert_eq!(
        limited.stderr,
        "Slack rate limited the canvas read; try again after 30 seconds\n"
    );
    assert!(limited.http_calls.is_empty());

    let mut denied = child(json!({"Ok":"Canvas"}));
    denied.status = 1;
    denied.stderr = "untrusted child diagnostic".into();
    let mut cases = vec![
        (denied, "canvas attachment lookup failed or was denied"),
        (
            child(json!({"Err":"AttachmentMissing"})),
            "canvas attachment was not found on that message in this thread",
        ),
        (
            child(json!({"Err":"UnsupportedAttachment"})),
            "that attachment is not a native Slack canvas",
        ),
        (
            child(json!({"Err":{"History":{"Permission":{"Slack":"not_in_channel"}}}})),
            "Slack denied the canvas read (not_in_channel)",
        ),
    ];
    let mut oversized = child(json!({"Ok":"Canvas"})).stdout;
    oversized.resize(1024 * 1024, b' ');
    for stdout in [
        b"{".to_vec(),
        child(json!({"Err":{"History":{"Refused":"untrusted child diagnostic"}}})).stdout,
        oversized,
        json!({"input":{"message_ts":"1760000000.000001","file_id": FILE},"result":{"Ok":"Canvas"}}).to_string().into_bytes(),
        json!({"input":{"message_ts": TS,"file_id":"F0OTHER"},"result":{"Ok":"Canvas"}}).to_string().into_bytes(),
        json!({"input":input(),"result":{"Ok":"Canvas"},"extra":true}).to_string().into_bytes(),
    ] {
        cases.push((ChildScript { script: SCRIPT.into(), stdout, ..Default::default() }, "invalid canvas response"));
    }
    for (script, code) in cases {
        let output = Harness::<Chat>::get(&component)
            .child(script)
            .call(READ, input())?;
        assert_ne!(output.status, 0, "{code}");
        assert!(output.stderr.contains(code), "{}", output.stderr);
        assert!(!output.stderr.contains("untrusted child diagnostic"));
        assert!(output.stdout.is_empty());
        assert!(output.http_calls.is_empty());
    }
    Ok(())
}

#[test]
fn native_canvas_post_separates_slack_refusals_without_echoing_response_bytes() {
    let longest = "a".repeat(64);
    #[rustfmt::skip]
    let cases = [
        (403, "", None, 1, "Slack denied the canvas read (403)"),
        (200, "missing_scope", None, 1, "Slack denied the canvas read (missing_scope)"),
        (200, "canvas_disabled_user_team", None, 1, "Slack denied the canvas read (canvas_disabled_user_team)"),
        (200, "canvas_not_found", None, 1, "Slack can't find the thread or canvas (canvas_not_found)"),
        (404, "", None, 1, "Slack can't find the thread or canvas (404)"),
        (503, "", None, 1, "Slack answered 503; try again later"),
        (400, "", None, 1, "Slack answered 400"),
        (200, "invalid_cursor", None, 1, "Slack refused the canvas read: invalid_cursor"),
        (200, &longest, None, 1, &format!("Slack refused the canvas read: {longest}")),
        (200, "private\nbody", None, 1, "Slack refused the canvas read"),
        (429, "", Some("30"), 75, "Slack rate limited the canvas read; try again after 30 seconds"),
        (200, "ratelimited", None, 75, "Slack rate limited the canvas read; try again later"),
    ];
    for (status, error, wait, exit, expected) in cases {
        let reply = super::refusal(status, error, wait);
        let lookup = Native::<Chat>::new().http(HttpScript::new("slack.com", "GET", reply.clone()));
        let located = lookup.call(LOOKUP, &input().to_string());
        assert_request(&lookup, "GET", GET);
        assert_eq!(located.status, 0);
        assert!(located.stdout.len() <= 512);
        assert!(!String::from_utf8_lossy(&located.stdout).contains("private"));
        let get = Native::<Chat>::new().child(ChildScript {
            script: SCRIPT.into(),
            stdout: located.stdout,
            ..Default::default()
        });
        let post = Native::<Chat>::new()
            .child(child(json!({"Ok":"Canvas"})))
            .http(HttpScript::new("slack.com", "POST", reply));
        for native in [&get, &post] {
            let output = native.call(READ, &input().to_string());
            assert_eq!(output.status, exit);
            assert_eq!(output.stderr, format!("{expected}\n"));
            assert!(output.stdout.is_empty());
        }
        assert!(get.requests().is_empty());
        assert_request(&post, "POST", POST);
    }
    let post = Native::<Chat>::new()
        .child(child(json!({"Ok":"Canvas"})))
        .http(HttpScript::new(
            "slack.com",
            "POST",
            response(json!({"ok":true,"content":{"private":"body"}})),
        ));
    let output = post.call(READ, &input().to_string());
    assert_eq!(output.status, 1);
    assert_eq!(output.stderr, "invalid canvas response\n");
    assert_request(&post, "POST", POST);
}

fn assert_request(native: &Native<Chat>, method: &str, uri: &str) {
    let sent = native.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, method);
    assert_eq!(sent[0].uri, uri);
    assert!(
        sent[0]
            .headers
            .iter()
            .all(|header| !header.name.eq_ignore_ascii_case("authorization"))
    );
}
