# Startup preference handover (#2287)

Active under SPEC-2202 R5–R7 and #2209. Rehearse a bounded handover of the
real private runtime-startup-settings.v1 file using a disposable workspace,
the previous writer and reader, and the supervisor from #2259. Never infer
approval from a missing file, a generic true preference or stale PID records.
Require explicit generated approval bound to the exact catalog for enabling.
Refuse malformed, unsupported, redirected or conflicting input. Preserve a
byte-identical backup under the workspace lease and protect accepted writes
with generation checks. Exercise an actual native change and export only
the known preference to a separate previous-reader copy. Test interrupted
publication, retry, catalog drift, invalid backup and unchanged legacy bytes.
Never allow this partial export to authorize full restoration over unknown
lifecycle, metadata, authorization, database or configuration changes.
Keep broader #2287 open for those remaining formats. No live inputs.
