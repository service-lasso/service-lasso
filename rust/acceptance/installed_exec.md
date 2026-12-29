# Linux installed executable observer (#2692)

`installed_exec.observe` traces only a child it creates and its descendants. It
never attaches to a PID. On each Linux ptrace exec stop it hashes the stopped
process's `/proc/<tid>/exe` and checks the supplied independent digest-to-role
map. `required` is a nonempty set of product digests. An unknown image,
interpreter, absent required image, nonzero root exit, timeout, unsupported
non-leader thread exec or incomplete tracing is a failure. The sanitized result
contains status, reason and observed digest/role/count only. Child standard
streams are discarded. It does not save command arguments or environment.

The observer applies an inherited Linux seccomp policy: it refuses `CLONE_UNTRACED`
and returns `ENOSYS` for `clone3`, allowing compatible runtimes to fall back to
`clone`. It also sets no-new-privileges. Only x86-64 and AArch64 are supported;
if seccomp or ptrace setup is unavailable the observation fails. These controls
change process behavior and results must be interpreted accordingly.

The caller must use generated private data and a private immutable installation,
independently establish archive and executable pins before calling, and ensure
that no other actor can change the executable bytes throughout observation. A
caller must not pass credentials in results. This is a synchronous, bounded
primitive, intended to be invoked from a single-threaded controller. The
controller is outside the traced process tree. Fixture executables must be
explicitly pinned as `fixture`; they do not satisfy required product images.
The process must finish within the timeout (maximum 300 seconds). An incomplete
teardown is a failure and requires investigation of the retained environment.

Run controls with `python3 -B -m unittest discover -s rust/acceptance -p
test_installed_exec.py -v`. To test unavailable tracing with actual nested
ptrace, run the observer under `strace -f`; Linux disallows a second tracer and
the observer must fail closed.

This primitive is not a complete installed journey or qualification. #2563
must provide lifecycle orchestration and independent archive/source bindings,
observe all relevant product roots and required images, classify managed
fixtures, preserve teardown and verify actual operations, recovery and rollback.
A synchronous single-command probe cannot by itself establish the five-product
journey, other hosts, published artifacts or GA.
