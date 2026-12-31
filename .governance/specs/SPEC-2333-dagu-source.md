# External Dagu action occurrences (#2333)

Active under #2251 and SPEC-2202 R5. The reference service action endpoint
accepts dagu as a source of individual events. It does not install a schedule.

1. Validate a bounded workflow ID and schedule ID against an existing action
   with a declared enabled schedule. Match reference errors for missing IDs,
   undeclared or disabled schedules and manual-only actions. Preserve native
   authenticated operator, confirmed action, exact parameters, revision,
   declaration, and idempotency controls. Never resolve commands from callers.
2. A Dagu delivery is one occurrence. Store its metadata with the bound
   owner and return its actual identity on replay. Do not create a second
   recurrence. Verify real effects and deduplication through restart.
3. Compare against a real isolated reference HTTP server and native gateway.
   Use a private fixture and a real process, no Dagu installation or operator
   setup. Record separate gaps for execution modes, payload support and client
   response parity under #2278 and #2280. No production data or deployment.

Integration with current develop preserves the newer cooperative workflow and
command-owner boundaries, calendar and permission validation, and every existing
receipt requirement. Dagu remains a single externally delivered occurrence;
command, handler, payloadRef and unknown-permission modes remain unqualified
until separately proven. Preserve earlier native Windows startup failure.
