# Guidance for coding agents

The Chat provider exposes scoped history, Slack sibling-thread reads, native canvas reads and Slack attachment import proposals. [README.md](README.md) describes its interface.

## Contract

- This file and its linked documents are the repository contract, including for a cloud agent in a bare checkout.
- Core's [boundaries](https://github.com/dekopon-agents/dekopon/blob/main/AGENTS.md#boundaries-that-must-survive), [proportionate remedies](https://github.com/dekopon-agents/dekopon/blob/main/AGENTS.md#proportionate-remedies), [Rust guidelines](https://github.com/dekopon-agents/dekopon/blob/main/AGENTS.md#rust-guidelines) and [comments](https://github.com/dekopon-agents/dekopon/blob/main/AGENTS.md#comments) apply.
- Tags, releases and version bumps need owner authorization. PRs never push `main`.

## Chat boundaries

- Only broker-attested conversation slots select a channel. `get last` and plain `import` take no thread from the model. `import --thread ROOT` and `get thread TS` each take one canonical Slack timestamp. The gateway resolves `ROOT` only in the attested conversation, and `chat.slack.threads.read`'s templates pin `channel` to the attested conversation, so it reads only threads of that conversation. No model-facing channel, workspace or URL input; no generic HTTP passthrough or history fallback.
- Slack history reads `conversations.replies` at the claimed thread and conditionally calls `auth.test` to identify the bot's own progress cards and footers. Slack threads lists roots with `conversations.history`, with the same conditional `auth.test` for cards, and reads one with `conversations.replies`, under its own capability. Slack members lists the attested conversation with `conversations.members`, calls `auth.test` once to mark the agent's own entry, and reads `users.info` only for listed ids, under its own capability; a failed `auth.test` leaves the list standing with the reason. Discord reads the attested API channel. Each history capability has its own credential binding and GET request template. The component performs no external writes or file downloads.
- The guest never sets `authorization`. The broker injects destination-bound credentials after request validation. Never expose tokens, private response headers or private URLs. Report status and numeric `Retry-After` seconds. From error bodies expose only Slack's `error` code matching `^[a-z0-9_]{1,64}$`.
- History attachment entries list only `id`, `name`, `mime` and `size`. A separate local import grant permits the Slack gateway to resolve an exact message and file ID in the current thread, and another, `chat.slack.threads.import`, in a named thread of the attested conversation. The component validates the proposal and uses no HTTP for import. Bound messages, pages and output text. The broker bounds decoded response bytes. Report failed history pages as errors.
- Canvas reads use a separately granted lookup whose GET template pins the current conversation and thread. Match both caller-provided IDs and the native canvas MIME type before fetching Markdown. The content binding and request fence allow only the Markdown POST. Keep private file URLs out of output. Apply the same error code and delay rules in both steps, including the 512-byte lookup reply.

## Build and verify

The shared [provider-workflows](https://github.com/dekopon-agents/provider-workflows) CI runs `ci / validate`. From the provider checkout, clone it as a sibling if absent with `git clone --depth 1 https://github.com/dekopon-agents/provider-workflows ../provider-workflows`. Run these steps before pushing:

```console
cargo fmt --all --check
cargo deny --all-features check bans licenses sources advisories
cargo clippy -p dekopon-chat-provider --all-targets --locked -- -D warnings
cargo clippy -p dekopon-chat-provider --lib --target wasm32-unknown-unknown --locked -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc -p dekopon-chat-provider --no-deps --locked
../provider-workflows/build.sh
DEKOPON_PROVIDER_COMPONENT="$PWD/chat-provider.wasm" cargo test -p dekopon-chat-provider --locked
python3 tests/verify_broker.py
```

`build.sh` uses this worktree's target directory. No test contacts the Slack or Discord API. A component test must read `DEKOPON_PROVIDER_COMPONENT` with `expect`, without fallback or skip; use the published testkit's `Harness` and `Native::requests()` to check the full request URI, request count and absence of guest credentials. Native-only tests say so in their names. Test names state the invariant; typed errors are matched by variant, not by Display. Fixture credentials are synthetic, never read from local secrets.

## Change rules

- No comments or doc comments by default except when core's comments rule warrants them. Clap `///` is CLI help text.
- The seven `=0.133.0` Dekopon pins (SDK, testkit, broker, core, policy, HTTP host and capability) and `tests/verify_broker.py`'s brokerd 0.133.0 version check move together. Regenerate Cargo.lock with Cargo. The raw Wasmtime component test pin follows the broker host’s locked Wasmtime version.
- Leave CHANGELOG.md for release prep. User-visible PR commits carry one physical `Changelog:` trailer per entry.
- No live tests, credential changes, grants, publication or rollout in a source PR.
