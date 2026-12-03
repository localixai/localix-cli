# ACP schemas

The official JSON Schemas of the Agent Client Protocol, copied unchanged from
`agentclientprotocol/agent-client-protocol` at commit `c9fef68` (2026-11-21):

- `v1.schema.json` is `schema/v1/schema.json` (stable v1).
- `v2.schema.json` is `schema/v2/schema.json` (v2).

They are licensed under the Apache License 2.0 by their authors. The ACP tests
(`apps/cli/tests/suite/acp/wire.rs`) check every message `llx acp` sends against the definition
its method names, so a change that breaks the wire fails `cargo test`. Update both files together
from a newer commit, and note the commit here.

`v2.unstable.schema.json` is `schema/v2/schema.unstable.json` from the `@agentclientprotocol/sdk`
2.9.1 package (SHA-256 `dccabd97e7867822dfb086a5090771d4bdc44e795a9143306623bb0db20b6199`): the
v2 draft with the methods not yet stable (`auth/status`, `auth/status_update`, `providers/*`). A
v2 message whose method the stable schema does not define is held to this one.
