# ACP schemas

The official JSON Schemas of the Agent Client Protocol, copied unchanged from
`agentclientprotocol/agent-client-protocol` at commit `c9fef68` (2026-11-21):

- `v1.schema.json` is `schema/v1/schema.json` (stable v1).
- `v2.schema.json` is `schema/v2/schema.json` (v2).

They are licensed under the Apache License 2.0 by their authors. The ACP tests
(`apps/cli/tests/suite/acp/wire.rs`) check every message `llx acp` sends against the definition
its method names, so a change that breaks the wire fails `cargo test`. Update both files together
from a newer commit, and note the commit here.
