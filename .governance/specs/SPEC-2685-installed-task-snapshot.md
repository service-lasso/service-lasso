# Installed Linux process observation (#2685)

Active under #2384 and #2676. Hosted ARM64 job 161343417148 lost a task
between directory enumeration and reading its children during cancellation.

## S1 · Complete observations
Read every task of the named process, including the leader, and compare
membership before and after. On a vanished task or changed membership discard
the whole sample and restart with fresh observations. Bound this to five
attempts. Missing owners, persistent churn, permission failures and invalid
PID records must not produce an empty or partial successful result. Keep
existing ancestry checks, executable binding, pidfds and exit checks intact.
This is a point-in-time observation, without atomicity or adoption authority.

## S2 · Proof
Exercise transient disappearance after a partial read, changed membership,
persistent loss, access refusal, invalid input and a real Linux child.
Keep the existing live-descendant negative control. Requalify the pinned
controller on native ARM64 separately from local Linux x64 evidence.
