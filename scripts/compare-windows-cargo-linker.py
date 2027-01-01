"""Generated-only native Cargo linker observation; no installed qualification."""
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

RECIPE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(RECIPE / 'rust/acceptance'))
PHASE = 'setup'


def run(host, receipt_path, detail_path, layout_path):
    global PHASE
    import installed_windows_inputs as inputs
    import windows_cargo_linker_artifacts as artifacts
    import windows_cargo_linker_artifact_diagnostic as artifact_diagnostic
    import windows_cargo_linker_copy as copy_module
    import windows_cargo_linker_env as environment
    import windows_cargo_linker_fixture as fixture
    import windows_cargo_linker_layout as layout
    import windows_cargo_linker_layout_receipt as layout_receipt
    import windows_cargo_linker_messages as messages
    import windows_cargo_linker_phase as phase
    import windows_cargo_linker_receipt as receipt
    import windows_cargo_linker_sequence as sequence
    import windows_linker_provenance as provenance_module
    import windows_owned_build
    from windows_owned_job import OwnedJob
    from windows_process_handles import Held
    from windows_signed_cargo_identity import HeldPath, hold_directory_chain

    source = os.environ['TEST_SOURCE_SHA']
    run_id, attempt = os.environ['GITHUB_RUN_ID'], os.environ['GITHUB_RUN_ATTEMPT']
    triple = {'win32-x64': 'x86_64-pc-windows-msvc', 'win32-arm64': 'aarch64-pc-windows-msvc'}[host]
    def git(*args):
        return subprocess.check_output(['git', '--no-replace-objects', '-C', str(RECIPE), *args], text=True).strip()
    def source_clean():
        return git('rev-parse', 'HEAD') == source and not git('status', '--porcelain', '--untracked-files=all')
    if not source_clean(): raise ValueError('source unavailable')
    runpy.run_path(str(RECIPE / 'scripts/installed-windows-host.py'))['verify'](host)
    compiler = Path(subprocess.check_output(['rustup', 'which', 'rustc'], text=True, timeout=20).strip())
    cargo = Path(subprocess.check_output(['rustup', 'which', 'cargo'], text=True, timeout=20).strip())
    if not compiler.is_absolute() or not cargo.is_absolute(): raise ValueError('tools unavailable')
    root = Path(tempfile.mkdtemp(prefix='cargo-linker-', dir=os.environ['RUNNER_TEMP'])).resolve()
    env = environment.build(os.environ, root, compiler)
    details = {}
    artifact_observations = {}
    layout_observations = {}
    with ExitStack() as stack:
        _, cargo_chain = hold_directory_chain(stack, cargo.parent)
        cargo_file = stack.enter_context(HeldPath(cargo, False))
        cargo_raw = provenance_module.file_bytes(cargo, host)
        cargo_sha = hashlib.sha256(cargo_raw).hexdigest()
        tools, provenance = provenance_module.acquire(compiler, host, RECIPE, env)
        stack.callback(tools.close)
        linked = copy_module.Copy(root / 'linker', host, provenance, windows_owned_build.run, RECIPE, env)
        stack.callback(linked.close)
        fixture_root = root / 'fixture'
        # Blob identity was independently matched to the full pinned Core commit;
        # checking HEAD's object avoids line-ending conversion and unrelated refs.
        if git('rev-parse', 'HEAD:rust/launcher/Cargo.lock') != '69dcee253caa45b68343aa882d8a6add03bc5e92':
            raise ValueError('pinned Core lock unavailable')
        core_lock = subprocess.check_output(['git', '--no-replace-objects', '-C', str(RECIPE),
                                             'show', 'HEAD:rust/launcher/Cargo.lock'])
        fixture_hashes = fixture.create(fixture_root, core_lock)
        environment.verify_ancestors(fixture_root)
        fixture_handles = []
        for name in fixture_hashes:
            path = fixture_root / name
            _, chain = hold_directory_chain(stack, path.parent)
            fixture_handles.extend(chain)
            fixture_handles.append(stack.enter_context(HeldPath(path, False)))
        def verify_inputs():
            for held in (*cargo_chain, cargo_file, *provenance['handles'], *fixture_handles): held.verify()
            if provenance_module.file_bytes(cargo, host) != cargo_raw: raise ValueError('cargo drift')
            for name, expected in fixture_hashes.items():
                if hashlib.sha256((fixture_root / name).read_bytes()).hexdigest() != expected:
                    raise ValueError('fixture drift')
            linked.verify()
            environment.verify_ancestors(fixture_root)
            if not source_clean(): raise ValueError('source drift')
        def run_case(name):
            current = {'stage': 'setup', 'phaseStage': 'not-attempted', 'checkWitness': 'unavailable', 'buildWitness': 'unavailable'}
            details[name] = current
            disposition = 'unknown'
            artifact_stage = None
            try:
                target, build_root = sequence.roots(root, name)
                case_env = dict(env, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(build_root))
                if name == 'triple-linker':
                    case_env['CARGO_TARGET_' + triple.upper().replace('-', '_') + '_LINKER'] = str(linked.path)
                projections = []
                raw_phases = []
                for operation in ('check', 'build'):
                    current['stage'] = 'verify-' + operation
                    disposition = 'unknown'
                    verify_inputs()
                    diagnostic = {}
                    current['stage'] = operation
                    try:
                        out, _, witness = phase.run(
                            [str(cargo), operation, '--locked', '--release', '--target', triple,
                             '--message-format=json-render-diagnostics'], cwd=fixture_root, env=case_env,
                            timeout=1200, job_factory=OwnedJob,
                            bind=lambda pid: Held(pid, cargo, cargo_sha),
                            expected=(linked.path, linked.handle) if name == 'triple-linker' else None,
                            diagnostic=diagnostic)
                    finally:
                        disposition = diagnostic.get('disposition', 'unknown')
                        current['phaseStage'] = diagnostic.get('stage', 'unavailable')
                    current['stage'] = operation + '-projection'
                    current[operation + 'Witness'] = ('observed' if witness else 'unavailable') if name == 'triple-linker' else 'not-applicable'
                    projections.append(messages.project(out, operation))
                    raw_phases.append(out)
                    if name == 'triple-linker' and not witness: raise ValueError('linker witness unavailable')
                if not messages.paired(*projections): raise ValueError('cargo phase mismatch')
                current['stage'] = 'artifacts'
                try:
                    output_dir = layout.bound_output(raw_phases[0], raw_phases[1], fixture_root, build_root)
                    artifact = artifacts.inspect(build_root, host, output_dir)
                except artifacts.ArtifactFailure as error:
                    artifact_observations[name] = ('archive-' + error.stage, error.archive_glob)
                    if error.stage == 'archive-discovery':
                        try:
                            verify_inputs()
                            observation = layout.paired(raw_phases[0], raw_phases[1], fixture_root, build_root, target, triple)
                            verify_inputs()
                            layout_observations[name] = observation
                        except Exception:
                            pass
                    raise
                executable = target / triple / 'release/native_archive_observation.exe'
                artifact_stage = 'executable-chain'
                _, exe_chain = hold_directory_chain(stack, executable.parent)
                artifact_stage = 'executable-hold'
                with HeldPath(executable, False) as image:
                    artifact_stage = 'executable-read'
                    with executable.open('rb') as stream:
                        raw = stream.read(provenance_module.LIMIT + 1)
                    if not raw or len(raw) > provenance_module.LIMIT:
                        raise ValueError('generated image unavailable')
                    artifact_stage = 'executable-native'
                    inputs.native(raw, host)
                    exe_sha = hashlib.sha256(raw).hexdigest()
                    artifact_stage = 'executable-verify'
                    for item in (*exe_chain, image): item.verify()
                    current['stage'] = 'run'
                    disposition = 'unknown'
                    try:
                        result = windows_owned_build.run([str(executable)], cwd=fixture_root, env=case_env, timeout=30)
                        disposition = 'verified-job-empty'
                    except windows_owned_build.BuildFailure as error:
                        disposition = error.disposition if error.disposition in {'verified-job-empty', 'abort-verified'} else 'unknown'
                        raise
                    current['stage'] = 'run-projection'
                    if result.replace(b'\r\n', b'\n') != b'42\n': raise ValueError('generated result unavailable')
                    for item in (*exe_chain, image): item.verify()
                    if provenance_module.file_bytes(executable, host) != raw: raise ValueError('generated image drift')
                current.update(stage='verify-final', objectSha256=artifact['objectSha256'],
                               archiveSha256=artifact['archiveSha256'], executableSha256=exe_sha,
                               hostScripts=projections[0]['hostScripts'], hostProcMacros=projections[0]['hostProcMacros'])
                verify_inputs()
                current['stage'] = 'complete'
                return dict(case=name, status='passed', disposition='verified-job-empty')
            except BaseException:
                # Failure outside a Job operation may reflect source/artifact drift;
                # do not authorize another case from that uncertain state.
                if current['stage'] == 'artifacts' and artifact_stage is not None:
                    artifact_observations[name] = (artifact_stage, 'unavailable')
                if current['stage'] not in {'check', 'build', 'run'}: disposition = 'unknown'
                return dict(case=name, status='failed', disposition=disposition)
        PHASE = 'comparison'
        cases = sequence.run(run_case)
        verify_inputs()
        output = dict(qualified=False, host=host, testSourceRevision=source, runId=run_id, runAttempt=attempt,
                      compilerSha256=provenance['compilerSha'], cargoSha256=cargo_sha,
                      sourceLinkerSha256=provenance['linkerSha'], copiedLinkerSha256=linked.sha256,
                      coreLockSha256=hashlib.sha256(core_lock).hexdigest(),
                      coreLockSourceRevision='0dc12d258cce7fe02c514d4ec40ecda36c07176c',
                      coreLockBlob='69dcee253caa45b68343aa882d8a6add03bc5e92',
                      fixtureSha256=hashlib.sha256(json.dumps(fixture_hashes, sort_keys=True, separators=(',', ':')).encode()).hexdigest(),
                      distinctLinkerIdentity=True, cases=cases, details=details,
                      witnessScope='phase-only', abiQualified=False, installedQualified=False)
    PHASE = 'receipt'
    receipt.write(receipt_path, output)
    if artifact_observations:
        if len(artifact_observations) != 1: raise ValueError('artifact diagnostic unavailable')
        case, (stage, archive_glob) = next(iter(artifact_observations.items()))
        artifact_diagnostic.write(detail_path, output, case, stage, archive_glob)
        if case in layout_observations:
            detail = artifact_diagnostic.make(output, case, stage, archive_glob)
            layout_receipt.write(layout_path, output, detail, layout_observations[case])
    PHASE = 'gate'
    if len(cases) != 2 or any(row['status'] != 'passed' for row in cases):
        raise ValueError('generated comparison incomplete')


if __name__ == '__main__':
    try:
        if len(sys.argv) != 6: raise ValueError('arguments unavailable')
        temp = Path(os.environ['RUNNER_TEMP']).resolve(strict=True)
        paths = [Path(value) for value in sys.argv[2:]]
        if any(not path.is_absolute() or path.parent.resolve(strict=True) != temp or path.exists() for path in paths) or len(set(paths)) != len(paths):
            raise ValueError('receipt paths unavailable')
        run(sys.argv[1], paths[0], paths[2], paths[3])
    except BaseException:
        try:
            import re
            source = os.environ.get('TEST_SOURCE_SHA', '')
            run_id, attempt = os.environ.get('GITHUB_RUN_ID', ''), os.environ.get('GITHUB_RUN_ATTEMPT', '')
            diagnostic = dict(stage=PHASE, result='unavailable',
                              host=sys.argv[1] if len(sys.argv) > 1 and sys.argv[1] in {'win32-x64', 'win32-arm64'} else 'unavailable',
                              testSourceRevision=source if re.fullmatch('[0-9a-f]{40}', source) else 'unavailable',
                              runId=run_id if re.fullmatch('[1-9][0-9]*', run_id) else 'unavailable',
                              runAttempt=attempt if re.fullmatch('[1-9][0-9]*', attempt) else 'unavailable')
            if len(sys.argv) == 6 and paths[1].is_absolute() and paths[1].parent.resolve(strict=True) == temp:
                with paths[1].open('x', encoding='utf-8', newline='\n') as stream:
                    json.dump(diagnostic, stream, separators=(',', ':'), sort_keys=True)
                    stream.flush(); os.fsync(stream.fileno())
        except BaseException:
            pass
        print('Generated Cargo comparison incomplete; see closed receipt when available.', file=sys.stderr)
        raise SystemExit(1)
