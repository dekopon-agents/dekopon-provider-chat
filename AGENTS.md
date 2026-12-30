# Guidance for coding agents

[Core's guidance](https://github.com/dekopon-agents/dekopon/blob/main/AGENTS.md) applies here too. This
file has only what's particular to `chat`.

- No input names a channel, a workspace or an address, and there is no general call to Slack's or
  Discord's API. A thread is the one thing an agent may name, by its timestamp. The broker's request
  template fills in the channel, so that timestamp can only reach the conversation the agent is in.
- The component writes nothing itself and downloads no file. A post, an edit, a deletion or an import is a
  proposal, and the gateway does it.
- The component never sets `authorization`. Keep tokens, private URLs and raw headers out of output.
  Report status and numeric `Retry-After` seconds. From error bodies expose only Slack’s validated
  error code.
- A new thing to read gets a capability, a request template and a login binding of its own, in
  `tests/fixtures/`, in the same pull request. Never widen an existing one: everybody who granted it would
  be granting the new power unasked.
- A component test must read `DEKOPON_PROVIDER_COMPONENT` with `expect`. Never fall back or skip it.
  Use the published testkit’s `Harness` and `Native::requests()` to check the full request URI, request
  count and absence of guest credentials. Name the invariant and say in the name when a test is
  native-only. Match typed errors by variant instead of their display text.
- No pull request touches a live chat, a real login or anybody's grants. The logins in tests are made up.
- The Dekopon versions in `Cargo.toml` and the broker version in `tests/verify_broker.py` move together, and
  `wasmtime` follows the version that broker locks.
- Versions stay as they are on `main`. The "Release from main" workflow sets them, and each release needs
  the owner's yes.

The tests need the built component. CI also runs the format, lint and licence checks in
[provider-workflows](https://github.com/dekopon-agents/provider-workflows). It doesn't run
`tests/verify_broker.py`, which starts a real broker with the fixtures: run that after changing one, with
the `dekopon-brokerd` version it names.

```console
git clone --depth 1 https://github.com/dekopon-agents/provider-workflows ../provider-workflows
../provider-workflows/build.sh
DEKOPON_PROVIDER_COMPONENT="$PWD/chat-provider.wasm" cargo test --locked
python3 tests/verify_broker.py
```
