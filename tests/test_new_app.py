import json
import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import tomlkit

from gwa.cli.new_app import find_workspace, scaffold


class NewAppTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        planner = patch("gwa.cli.new_app.plan_port", return_value=5175)
        self.plan_port = planner.start()
        self.addCleanup(planner.stop)
        self.root = Path(temp.name).resolve()
        self.workspace = self.root / "src/client/web/src"
        self.base = self.workspace / "apps/svelte"
        assets = self.base / "src/lib/assets"
        assets.mkdir(parents=True)
        (assets / "svelte.svg").write_text("<svg/>", encoding="utf-8")
        (self.base / "src/app.html").write_text(
            '<img src="/svelte.svg">', encoding="utf-8"
        )
        (self.base / "node_modules").mkdir()
        (self.base / "deno.json").write_text(
            '{"name":"@apps/svelte","version":"0.1.0","description":"starter","license":"MIT"}',
            encoding="utf-8",
        )
        (self.workspace / "deno.json").write_text("{}", encoding="utf-8")
        (self.root / "src/deploy.toml").write_text(
            'domain = "example.com"\nhost = "gwa"\n[dev]\nhttp = 5174\n',
            encoding="utf-8",
        )
        self.deploy = self.root / "src/client/deploy.toml"
        self.original_deploy = "[apps]\nsvelte = 5173 # preserve this\n"
        self.deploy.write_text(self.original_deploy, encoding="utf-8")

    @patch("gwa.cli.new_app.subprocess.run")
    def test_scaffold_adds_an_app_and_preserves_deploy_comments(self, run):
        self.assertEqual(find_workspace(self.base), self.workspace)
        self.assertEqual(find_workspace(self.root), self.workspace)
        scaffold(self.workspace, "notes-2", "Notes", None, False)
        app = self.workspace / "apps/notes-2"
        manifest = json.loads((app / "deno.json").read_text(encoding="utf-8"))
        self.assertEqual(
            manifest,
            {
                "name": "@apps/notes-2",
                "version": "0.0.1",
                "description": "Notes",
                "license": "MIT",
            },
        )
        self.assertFalse((app / "node_modules").exists())
        self.assertTrue((app / "src/lib/assets/notes-2.svg").is_file())
        self.assertIn(
            'src="/notes-2.svg"', (app / "src/app.html").read_text(encoding="utf-8")
        )
        deployment = self.deploy.read_text(encoding="utf-8")
        self.assertIn('svelte = 5173 # preserve this', deployment)
        self.assertEqual(tomlkit.parse(deployment)["apps"]["notes-2"], 5175)
        self.assertEqual(
            [call.kwargs["cwd"] for call in run.call_args_list], [self.workspace, self.workspace, app]
        )

    @patch("gwa.cli.new_app.subprocess.run")
    def test_local_and_duplicate_port_do_not_edit_deploy(self, run):
        scaffold(self.workspace, "local", None, None, True)
        self.assertTrue((self.workspace / "drafts/local/deno.json").is_file())
        self.plan_port.side_effect = ValueError("unavailable")
        with self.assertRaisesRegex(ValueError, "unavailable"):
            scaffold(self.workspace, "duplicate", None, 5173, False)
        self.assertEqual(self.deploy.read_text(encoding="utf-8"), self.original_deploy)
        self.assertFalse((self.workspace / "apps/duplicate").exists())
        self.assertEqual(run.call_count, 3)

    @patch("gwa.cli.new_app.subprocess.run")
    def test_failed_sync_rolls_back_new_app(self, run):
        run.side_effect = [None, None, subprocess.CalledProcessError(17, ["deno", "sync"])]
        with self.assertRaises(subprocess.CalledProcessError):
            scaffold(self.workspace, "failed", None, 5252, False)
        self.assertEqual(self.deploy.read_text(encoding="utf-8"), self.original_deploy)
        self.assertFalse((self.workspace / "apps/failed").exists())

    @patch("gwa.cli.new_app.subprocess.run")
    def test_translations_compile_before_sync(self, run):
        for name, local in (("draft-notes", True), ("notes", False)):
            run.reset_mock()
            scaffold(self.workspace, name, None, None, local)
            commands = [" ".join(call.args[0]) for call in run.call_args_list]
            self.assertIn("paraglide-js compile", commands[1])
            self.assertIn("svelte-kit sync", commands[2])


if __name__ == "__main__":
    unittest.main()
