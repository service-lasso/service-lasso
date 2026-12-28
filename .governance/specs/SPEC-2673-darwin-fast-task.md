# SPEC-2673 · Darwin ordinary fast-task completion

Active / Development. #2673 is separate from dormant PTY #2609.

## T1 · Positive observation within original authority
Preserve the existing original process-group SIGKILL attempt. Only its existing
EPERM may be resolved by evidence that the still-unreaped original Child is the
same process (PID, parent, birth and effective/real/saved UID), positively SZOMB,
and the only member in two complete group enumerations with stable identity
before/after each. Unknown, missing, truncated, foreign, live or mismatched
evidence preserves the original failure. No new signal, retry, adoption of a
discovered process, or release of a live original group is permitted. Capture
metadata only after successful original process_group(0) spawn; failure to capture
leaves the existing strict behavior. Linux and Windows behavior stays unchanged.

## T2 · Actual generated native controls
Prove fast success, private output and timeout through the real custodian.
Direct ordinary-group tests retain an original Child and real live descendant,
require refusal while any member survives, and drain only through original Tree
custody. Cover wrong birth/UID/parent, foreign Child and unknown/missing group
observations. Require actual macOS Intel and ARM execution before claiming
native support; cross compilation is source validation only.

## T3 · Delivery and separation
Signed issue branch from current develop; distinct exact review, normal checks,
eligible PR merge and postmerge verification. No #2609 PTY or #2551 HTTP activation,
release, deployment or broader host qualification follows from this bounded fix.
