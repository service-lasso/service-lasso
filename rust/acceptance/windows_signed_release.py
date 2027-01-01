"""Prepare the unchanged release-target signed test under native custody."""
from contextlib import ExitStack
import hashlib
import os
import re
from pathlib import Path
import shutil

import windows_cargo_messages
import windows_owned_build
import windows_compiler_witness
import windows_build_environment
import windows_core_linker
import windows_package_diagnostics
import windows_signed_observation

# Native observation and separate profile review must precede changing this gate.
ADMITTED_RELEASE_PROFILE = False
from windows_signed_cargo_identity import HeldPath, hold_directory_chain, relationship, physical_parent_class, test_image_name_class, BindingError, writer_identity


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def prepare(output, sources, pin, host, inputs, core_handles):
    core = sources / "core"
    target = output / "core-build-current"
    triple = {"win32-x64": "x86_64-pc-windows-msvc", "win32-arm64": "aarch64-pc-windows-msvc"}[host]
    env = windows_build_environment.clean(target)
    env["SERVICE_LASSO_CANDIDATE_VERSION"] = pin["version"]
    layout = dict(inheritedTarget=relationship(os.environ.get("CARGO_TARGET_DIR"), target),
                  inheritedBuild=relationship(os.environ.get("CARGO_BUILD_BUILD_DIR"), target),
                  targetEnv=relationship(env.get("CARGO_TARGET_DIR"), target),
                  buildEnv=relationship(env.get("CARGO_BUILD_BUILD_DIR"), target), reportedParent="other",
                  physicalParent="unavailable", physicalShape=[], testName="other", cargoParent="unavailable")
    completed_builds = 0
    phase = "initial-custody"
    stack = ExitStack()
    held_paths = []
    try:
        for held in core_handles:
            held.verify()
        env = windows_core_linker.apply_existing(env, host, core_handles)
        hashes = inputs.core(pin, host)
        archive = Path(pin["path"]).read_bytes()
        if hashlib.sha256(archive).hexdigest() != pin["sha256"]:
            raise ValueError("signed archive mismatch")
        archive_files = inputs.files(archive)
        _, initial_chain = hold_directory_chain(stack, target / triple / "release")
        held_paths.extend(initial_chain)
        for name in ("lasso-api.exe", "lasso-gateway.exe", "lasso-process-custodian.exe"):
            path = target / triple / "release" / name
            image = stack.enter_context(HeldPath(path, False)); held_paths.append(image)
            image.verify()
            if path.read_bytes() != archive_files[name][0] or digest(path) != hashes[name]:
                raise ValueError("signed initial archive component mismatch")
        phase = "cargo-location"
        cargo = shutil.which("cargo")
        if not cargo:
            raise windows_owned_build.BuildFailure("no-job-created")
        cargo = str(Path(cargo).resolve())
        manifest = core / "rust/api/Cargo.toml"
        phase = "metadata"
        metadata = windows_owned_build.run([cargo, "metadata", "--locked", "--no-deps", "--format-version", "1",
                                            "--manifest-path", str(manifest)], cwd=core, env=env, timeout=1200)
        completed_builds += 1
        phase = "target-identity"
        test_source = core / "rust/api/tests/windows_update.rs"
        package_id, target_sources = windows_cargo_messages.package(metadata, manifest, test_source)
        for name in ("lasso-api", "lasso-gateway"):
            if not os.path.samefile(target_sources[name], core / "rust/api/src/bin" / (name + ".rs")):
                raise ValueError("cargo component source mismatch")
        fixture_manifest = core / "rust/api/tests/windows_update/Cargo.toml"
        common = ["--locked", "--release", "--target", triple, "--target-dir", str(target)]
        phase = "fixture-build"
        windows_owned_build.run([cargo, "build", *common, "--manifest-path", str(fixture_manifest)],
                                cwd=core, env=env, timeout=1200)
        completed_builds += 1
        phase = "test-build"
        raw, build_stderr = windows_owned_build.run([cargo, "test", "-vv", *common, "--manifest-path", str(manifest),
                                       "--test", "windows_update", "--no-run", "--message-format=json"],
                                      cwd=core, env=env, timeout=1200, capture_stderr=True)
        completed_builds += 1
        phase = "artifact-selection"
        for held in core_handles:
            held.verify()
        selected = windows_cargo_messages.select(raw, package_id, target_sources)
        source_test = selected["windows_update"]
        layout["testName"] = test_image_name_class(source_test)
    except windows_owned_build.BuildFailure as error:
        stack.close()
        try:
            for held in core_handles:
                held.verify()
        except BaseException as verification:
            raise verification from error
        if error.disposition not in {"no-job-created", "verified-job-empty", "abort-verified"}:
            raise
        prior = "prior-build-jobs-empty" if completed_builds else "no-prior-build-jobs"
        failure = BindingError("signed " + phase + " refused", layout, [prior, error.disposition])
        failure.owned_build = windows_package_diagnostics.project('build-core', error)
        failure.owned_stage = phase
        raise failure from None
    except (OSError, ValueError, KeyError, TypeError):
        stack.close()
        prior = "prior-build-jobs-empty" if completed_builds else "no-prior-build-jobs"
        raise BindingError("signed " + phase + " refused", layout, [prior, "no-job-created"]) from None
    try:
        source_parent, chain = hold_directory_chain(stack, source_test.parent)
        held_paths.extend(chain)
        target_root, target_chain = hold_directory_chain(stack, target)
        held_paths.extend(target_chain)
        layout["physicalParent"], layout["physicalShape"] = physical_parent_class(source_test.parent, chain, target_root.identity)
        if layout["physicalParent"] == "outside-target":
            raise BindingError("signed cargo parent outside target", layout, ["verified-build-jobs-empty-no-test"])
        test_handle = stack.enter_context(HeldPath(source_test, False)); held_paths.append(test_handle)
        component_parent, component_chain = hold_directory_chain(stack, target / triple / "release")
        held_paths.extend(component_chain)
        if inputs.core(pin, host) != hashes:
            raise ValueError("signed archive mismatch")
        component_paths = {}
        component_names, component_parents, component_shapes, component_ancestry, reported_hashes = {}, {}, {}, {}, {}
        equality = {}
        for name in ("lasso-api", "lasso-gateway"):
            path = selected[name]
            parent, parent_chain = hold_directory_chain(stack, path.parent)
            held_paths.extend(parent_chain)
            basename = path.name.lower()
            component_names[name] = ("exact" if basename == name + ".exe" else
                                     "hashed" if re.fullmatch(re.escape(name) + r"-[0-9a-f]{8,64}\.exe", basename) else "other")
            ancestry, component_shapes[name] = physical_parent_class(path.parent, parent_chain, target_root.identity)
            component_ancestry[name] = "outside-target" if ancestry == "outside-target" else "under-target"
            if ancestry == "outside-target":
                raise ValueError("signed component outside target")
            try:
                expected_same = os.path.samefile(path, target / triple / "release" / (name + ".exe"))
            except OSError:
                expected_same = False
            component_parents[name] = "expected" if parent.identity == component_parent.identity and expected_same else "other"
            image = stack.enter_context(HeldPath(path, False)); held_paths.append(image)
            image.verify()
            raw_image = path.read_bytes(); inputs.native(raw_image, host)
            reported_hashes[name] = hashlib.sha256(raw_image).hexdigest()
            equality[name] = (raw_image == archive_files[name + ".exe"][0]
                              and hashlib.sha256(raw_image).hexdigest() == hashes[name + ".exe"])
            component_paths[name] = path
        custodian = target / triple / "release/lasso-process-custodian.exe"
        custodian_image = stack.enter_context(HeldPath(custodian, False)); held_paths.append(custodian_image)
        custodian_image.verify()
        raw_custodian = custodian.read_bytes(); inputs.native(raw_custodian, host)
        equality["custodian"] = (raw_custodian == archive_files["lasso-process-custodian.exe"][0]
                                  and hashlib.sha256(raw_custodian).hexdigest() == hashes["lasso-process-custodian.exe"])
        siblings = {}
        for label, name in (("custodian", "lasso-process-custodian.exe"),
                            ("processFixture", "lasso-process-fixture.exe"),
                            ("recoveryFixture", "update-recovery-worker.exe")):
            path = component_paths["lasso-api"].parent / name
            try:
                held = stack.enter_context(HeldPath(path, False)); held_paths.append(held)
                held.verify(); inputs.native(path.read_bytes(), host)
                siblings[label] = True
            except (OSError, ValueError):
                siblings[label] = False
        test_bytes = source_test.read_bytes(); inputs.native(test_bytes, host)
        test_handle.verify(); source_parent.verify(); component_parent.verify()
        for held in held_paths:
            held.verify()
        witness = windows_compiler_witness.matches(build_stderr, core / "rust/api/tests/windows_update.rs", component_paths)
        observation = dict(qualified=False, scope=host + "-signed-release-observation", host=host,
            testSourceRevision=os.environ["TEST_SOURCE_SHA"], runId=os.environ["GITHUB_RUN_ID"],
            runAttempt=os.environ["GITHUB_RUN_ATTEMPT"], coreRevision=pin["revision"], coreArchive=pin["sha256"],
            launcherImage=hashes["service-lasso.exe"], apiImage=hashes["lasso-api.exe"],
            gatewayImage=hashes["lasso-gateway.exe"], custodianImage=hashes["lasso-process-custodian.exe"],
            testImage=hashlib.sha256(test_bytes).hexdigest(), package="lasso-api", profile="native-release",
            launcherName="service-lasso.exe", testTarget="windows_update",
            testName=layout["testName"], physicalShape=layout["physicalShape"],
            componentNames=dict(api=component_names["lasso-api"], gateway=component_names["lasso-gateway"]),
            componentParents=dict(api=component_parents["lasso-api"], gateway=component_parents["lasso-gateway"]),
            componentShapes=dict(api=component_shapes["lasso-api"], gateway=component_shapes["lasso-gateway"]),
            componentAncestry=dict(api=component_ancestry["lasso-api"], gateway=component_ancestry["lasso-gateway"]),
            reportedApiImage=reported_hashes["lasso-api"], reportedGatewayImage=reported_hashes["lasso-gateway"],
            archiveEquality=dict(api=equality["lasso-api"], gateway=equality["lasso-gateway"], custodian=equality["custodian"]),
            siblingsHeld=siblings, sourceAndParentsHeld=True, compilerInvocation=witness)
        windows_signed_observation.write(output / "signed-release-observation.json", observation)
        # No release Cargo profile has yet been natively observed and independently admitted.
        if not ADMITTED_RELEASE_PROFILE:
            raise BindingError("signed layout observation only", layout, ["verified-build-jobs-empty-no-test"])
        if any(value != "exact" for value in component_names.values()) or any(value != "expected" for value in component_parents.values()) or not all(equality.values()):
            raise ValueError("signed archive component mismatch")
        for name in ("lasso-process-fixture.exe", "update-recovery-worker.exe"):
            path = component_paths["lasso-api"].parent / name
            image = stack.enter_context(HeldPath(path, False)); held_paths.append(image)
            image.verify(); inputs.native(path.read_bytes(), host)
        return stack, dict(test=source_test, componentPaths=component_paths, triple=triple,
                           fixture=target / triple / "release/lasso-process-fixture.exe",
                           recovery=target / triple / "release/update-recovery-worker.exe",
                           hashes=hashes, archiveFiles=archive_files, layout=layout, handles=held_paths,
                           compilerWitness=witness)
    except BaseException as error:
        stack.close()
        if isinstance(error, BindingError):
            raise
        raise BindingError("signed preparation refused", layout, ["verified-build-jobs-empty-no-test"]) from None


def stage(output, prepared, stack, host, inputs):
    """Exclusively stage test-only images; product archive components stay untouched."""
    directory = output / "signed-fixture"
    if directory.exists():
        raise ValueError("signed fixture directory exists")
    directory.mkdir(mode=0o700)
    held_directory, directory_chain = hold_directory_chain(stack, directory)
    prepared["handles"].extend(directory_chain)
    source_test = prepared["test"]
    test_sha = digest(source_test)
    pairs = ((source_test, directory / ("windows_update-" + test_sha[:16] + ".exe")),
             (prepared["fixture"], directory / "lasso-process-fixture.exe"),
             (prepared["recovery"], directory / "update-recovery-worker.exe"))
    staged = []
    for source, destination in pairs:
        data = source.read_bytes()
        inputs.native(data, host)
        with destination.open("xb") as stream:
            stream.write(data); stream.flush(); os.fsync(stream.fileno())
            created = writer_identity(stream)
        held = stack.enter_context(HeldPath(destination, False)); prepared["handles"].append(held)
        held.verify(); held_directory.verify()
        if created != held.identity:
            raise ValueError("signed fixture identity changed")
        if destination.read_bytes() != data or source.read_bytes() != data:
            raise ValueError("signed fixture staging mismatch")
        staged.append(destination)
    return dict(test=staged[0], fixture=staged[1], recovery=staged[2], testSha256=test_sha,
                fixtureSha256=digest(staged[1]), recoverySha256=digest(staged[2]))
