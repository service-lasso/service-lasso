# Admin browser acceptance

Run the Linux controller after the reference build and the #2300 setup
controller prerequisites. The generated enrollment owns the workspace,
tokens, private Broker, API and gateway lifecycle. The browser driver owns
the loopback proxy and isolated Chromium profiles. It uses no existing
account, service, browser storage or live workspace.

    node rust/acceptance/admin.mjs "$CARGO_TARGET_DIR/debug"

The catalog manifest must match the pinned release, checksum index and
archive bytes. Full mode uses that release's proxy and UI together. It
fails if the published proxy cannot carry sessions or if any dashboard read
is absent or unsuccessful. This is expected for the currently pinned older
proxy. Never change the manifest or public release as a side effect of a test.

For prepublication evidence append `--source /absolute/path/to/built-admin`.
This selects the named build's runtime and UI, records file digests and
requires the login, wrong-token, observer denial, restart, logout and fresh reauthentication
journeys. It reports each incomplete dashboard request and always returns
qualified=false. On the first browser failure, the receipt reports only a fixed
step, error class and allowlisted route statuses; it never records credentials,
URLs, page content or exception text. Asset download alone cannot satisfy an installed test.

Each invocation also starts an independent disposable workspace and requires
a real demo launch and stop. It checks the metrics epoch and cumulative
counts before and after restart, then repeats the browser checks on both
launches. The populated result cannot conceal any fresh-workspace gaps.

The fresh pair also requires an unavailable pristine producer before the
first login. Each browser journey must leave a verified native metrics epoch
and the same demo counts across restart, zero for fresh and one for populated.
The authenticated verification reads do not replace the rendered UI checks.

At develop 9339ab71, the current gateway has no bound lifetime-metrics producer
(`rust/api/src/observability_source.rs`); it returns `source_unavailable` where
this trial requires `producer_uninitialized`. Both catalog and staged trials
stop at this prerequisite, before browser execution. #2318 owns metrics producer
work. The historical catalog Dashboard timeout remains a separate failure on
e5b692cd and does not qualify or characterize this revision.
