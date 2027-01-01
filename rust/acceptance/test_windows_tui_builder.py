"""Development producer identity and refusal controls, not native qualification."""
import hashlib
import runpy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_windows_candidate as candidate
import windows_tui_builder as builder


class ProducerIdentity(unittest.TestCase):
    def test_current_windows_pins_leave_shared_recipe_and_prior_pins_unchanged(self):
        root = Path(__file__).resolve().parents[2]
        shared = runpy.run_path(str(root / "scripts/installed-hosts.py"))
        before = dict(shared["REVISIONS"])
        previous = dict(shared["PREVIOUS"])
        windows = {"REVISIONS": dict(before)}
        candidate.apply(windows)
        self.assertEqual(shared["REVISIONS"], before)
        self.assertEqual(shared["PREVIOUS"], previous)
        self.assertEqual(windows["REVISIONS"]["core"], "0dc12d258cce7fe02c514d4ec40ecda36c07176c")
        self.assertEqual(windows["REVISIONS"]["cli"], "54049431be9f75f549f32603907973622dff1f6d")
        workflow = (root / ".github/workflows/installed-windows-preflight.yml").read_text()
        for revision in (candidate.CORE, candidate.CLI, candidate.TUI, candidate.BUILDER,
                         previous["before-core"], previous["before-cli"]):
            self.assertEqual(workflow.count("ref: " + revision), 1)

    def test_candidate_applies_same_windows_pins(self):
        recipe = {"REVISIONS": {"core": "old", "tui": "old", "cli": "preserved"}}
        candidate.apply(recipe)
        self.assertEqual(recipe["REVISIONS"], dict(core=candidate.CORE, tui=candidate.TUI, cli=candidate.CLI))
        self.assertEqual(candidate.PRODUCER["revision"], candidate.BUILDER)
        self.assertEqual(candidate.PRODUCER["tree"], candidate.BUILDER_TREE)
        self.assertEqual(candidate.PRODUCER["scriptSha256"], candidate.BUILDER_SHA256)
        self.assertEqual(candidate.PRODUCER["tuiTree"], candidate.TUI_TREE)

    def test_cli_manifest_binding_and_negative_controls(self):
        import copy
        import json
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "cli").mkdir()
            path = root / "cli/candidate.json"
            cli = {"revision": "a" * 40, "sha256": "b" * 64}
            manifest = dict(source=dict(commit=cli["revision"]), target="win32-x64",
                            assets=[dict(sha256=cli["sha256"])], productionCatalogAdmission=False,
                            inventory=[dict(path="service-lassoctl.exe", sha256="c" * 64)])
            path.write_text(json.dumps(manifest))
            bound = candidate.bind_cli_manifest(root, cli, "win32-x64")
            self.assertEqual(bound["binarySha256"], "c" * 64)
            self.assertNotIn("binarySha256", cli)
            mutations = [lambda m: m["source"].update(commit="0" * 40),
                         lambda m: m.update(target="win32-arm64"),
                         lambda m: m["assets"][0].update(sha256="0" * 64),
                         lambda m: m.update(productionCatalogAdmission=True),
                         lambda m: m["inventory"].append(m["inventory"][0])]
            for change in mutations:
                changed = copy.deepcopy(manifest)
                change(changed)
                path.write_text(json.dumps(changed))
                with self.assertRaises(ValueError):
                    candidate.bind_cli_manifest(root, cli, "win32-x64")

    def test_builder_refuses_wrong_source_tree_dirty_tree_and_script(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            script = root / "rust/packaging/native_archive.py"
            script.parent.mkdir(parents=True)
            raw = b"generated producer identity control\n"
            script.write_bytes(raw)
            sha = hashlib.sha256(raw).hexdigest()
            def probe(_root, *args):
                if args == ("rev-parse", "HEAD"):
                    return candidate.BUILDER
                if args == ("rev-parse", "HEAD^{tree}"):
                    return candidate.BUILDER_TREE
                if args == ("status", "--porcelain", "--untracked-files=all"):
                    return ""
                raise AssertionError(args)
            with patch.object(candidate, "BUILDER_SHA256", sha), patch.object(builder, "git", side_effect=probe), \
                    patch.object(builder.subprocess, "check_output", return_value=raw):
                self.assertEqual(builder.verify_builder(root), (raw, "exact"))
                script.write_bytes(raw.replace(b"\n", b"\r\n"))
                self.assertEqual(builder.verify_builder(root), (raw, "crlf-only"))
                script.write_bytes(raw + b"changed")
                with self.assertRaisesRegex(ValueError, "producer script"):
                    builder.verify_builder(root)
            for responses in (("wrong", candidate.BUILDER_TREE, ""),
                              (candidate.BUILDER, "wrong", ""),
                              (candidate.BUILDER, candidate.BUILDER_TREE, "dirty")):
                with patch.object(builder, "git", side_effect=responses):
                    with self.assertRaisesRegex(ValueError, "producer source identity"):
                        builder.verify_source(root, candidate.BUILDER, candidate.BUILDER_TREE)


if __name__ == "__main__":
    unittest.main()
