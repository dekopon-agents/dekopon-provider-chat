# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.17.0] - 2027-01-02

- Show how to check chat after installing by digest (#43)
- Search readable Slack and Discord messages in the current conversation (#44)

## [0.16.0] - 2026-12-30

- Make the README the starting point for Chat setup (#42)

## [0.15.0] - 2026-12-29

- Show how to grant Slack or Discord history without posting (#41)

## [0.14.0] - 2026-12-29

- Mark hidden content in Slack thread previews and after link removal (#40)

## [0.13.0] - 2026-12-29

- Read saved Slack checklist steps with --blocks (#39)

## [0.12.0] - 2026-12-28

- feat: show GIF descriptions and reactions in Slack history (#38)

## [0.11.0] - 2026-12-28

- Propagate chat integration setup errors through the shared panic checks (#37)

## [0.10.0] - 2026-12-27

- feat: post updates in the current Discord or WhatsApp conversation (#36)

## [0.9.0] - 2026-12-26

- Follow the shared workflows at main (#30)
- Build on Dekopon 0.133.0 and import `spawn/run@0.2.0` (#32)
- Leave the bot's own progress cards out of Slack reads (#33)
- `chat slack members` lists the agent first and marks it, and the help says what an id in a message is (#34)
- `chat slack threads` says when it shows only the start of a thread's first message (#35)
- Release from main, without a pull request (#31)

## [0.8.0] - 2026-12-25

### Added

- `chat slack import --thread ROOT TS FILE_ID` opens a file from another thread of the same Slack conversation. It has its own capability, `chat.slack.threads.import`, to configure and grant, and needs Dekopon 0.132.0 or newer.

### Changed

- `chat --help` and the thread commands tell the agent to look in the conversation's other threads before it asks for something again.

## [0.7.0] - 2026-12-23

### Changed

- Slack thread reads need `oldest` allowed on `conversations.replies`, and `maxRequests` and `maxInjections` of 12, to read past the first page.

### Fixed

- `chat slack get last N` and `chat slack get thread TS last N` return the newest N messages of a long thread, or say in `incomplete` that they were not reached.

## [0.6.0] - 2026-12-23

### Fixed

- Slack and Discord history reads say how many characters they show when they shorten a message.
- `chat discord get` returns the bot's long answers instead of empty text, and leaves the gateway's model, steps and time line out of its answers.

## [0.5.0] - 2026-12-22

### Added

- `chat slack message post`, `edit`, `delete` and `permalink` propose posting in the current Slack conversation and managing the agent's own messages there. Each has its own `chat.slack.message.*` capability to configure and grant. The gateway makes the Slack calls, so they need Dekopon 0.126.0 or newer.

## [0.4.0] - 2026-12-15

### Added

- Read Markdown from a native Slack canvas attached to an exact message in the current thread.

### Changed

- Release builds are size-optimized: the component is about a third smaller, with no behavior change.

## [0.3.0] - 2026-12-08

### Added

- `chat slack members` lists the current Slack conversation's members with ids and names, and the root help says how to mention someone with `<@ID>`.
- The agent can read sibling Slack threads under its own grant.

## [0.2.1] - 2026-12-06

### Fixed

- Recognize versioned bot trailers in Slack history.
- Update the build and test dependencies to patched Wasmtime and wasm-tools 1.264.0.

## [0.2.2] - 2026-12-07

### Changed

- `chat --help` describes every chat verb and states the DM rule.

### Security

- Update `serde_json` to 1.0.157 to clear RUSTSEC-2026-0649 and RUSTSEC-2026-0650.

## [0.1.1] - 2026-11-05

### Fixed

- `chat slack get` no longer includes the bot's own `› model · steps · time` footer in the text of its image replies. When a fetched page holds a marked footer, the read sends one query-free `GET /api/auth.test` to learn the bot's user ID, so a Slack read makes at most three requests; the broker grant needs that template and `maxRequests: 3`.

## [0.1.0] - 2026-10-16

### Added

- First release: `chat slack get last N` and `chat discord get last N` read broker-scoped text history through separately granted `chat.slack.history.read` and `chat.discord.history.read` capabilities.
