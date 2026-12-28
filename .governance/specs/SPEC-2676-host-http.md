# #2676 · Installed Linux HTTP gate

## M1 · Host identity
Integrate the reviewed #2675 extraction into #2660 for #2379. Pin the
identical Core revision in checkout and controller. Keep previous and
current operator pins unchanged. Preserve six routing jobs. Run extended
installed HTTP checks only on actual Linux x64 and ARM64.

## M2 · Acceptance
Require exact SDK and transport refusal counts, same-pair nested reports
and independent rejection of missing, retained, incomplete or repeated
HTTP evidence. Build and execute the full Linux x64 recipe from fresh
sources. No cross-host inference, publication, default or live cutover.
