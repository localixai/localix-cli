# Agent Plugins schemas

`hooks.schema.json` is `schemas/1.1.0/hooks.schema.json` of the Agent Plugins specification
(`agentplugins/agent-plugins-spec`), copied unchanged at commit `01193ad` (2026-12-14). The conformance suite
(`apps/cli/tests/suite/aps/`) holds every event input a hook handler receives to the definition of
its event (`#/$defs/<event>Input`), so an input with a property the specification does not define,
or a profile that is not closed, fails. Update it together with the specification version the
suite cites, and note the commit here.
