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
        self.root = Path(temp.name).resolve()
        self.workspace = self.root / "src"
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
        self.deploy = self.workspace / "deploy.toml"
        self.original_deploy = (
            'domain = "example.com"\n'
            '[api]\nhost = "gwa-api"\ndev = "http://localhost:8080"\n'
            '[apps]\nsvelte = "gwa" # preserve this\n'
        )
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
        self.assertIn('svelte = "gwa" # preserve this', deployment)
        self.assertEqual(tomlkit.parse(deployment)["apps"]["notes-2"], "gwa-notes-2")
        self.assertEqual(
            [call.kwargs["cwd"] for call in run.call_args_list], [self.workspace, app]
        )

    @patch("gwa.cli.new_app.subprocess.run")
    def test_local_and_duplicate_host_do_not_edit_deploy(self, run):
        scaffold(self.workspace, "local", None, None, True)
        with self.assertRaisesRegex(ValueError, "already taken"):
            scaffold(self.workspace, "duplicate", None, "gwa", False)
        self.assertEqual(self.deploy.read_text(encoding="utf-8"), self.original_deploy)
        self.assertFalse((self.workspace / "apps/duplicate").exists())
        self.assertEqual(run.call_count, 2)

    @patch("gwa.cli.new_app.subprocess.run")
    def test_failed_sync_rolls_back_new_app(self, run):
        run.side_effect = [None, subprocess.CalledProcessError(17, ["deno", "sync"])]
        with self.assertRaises(subprocess.CalledProcessError):
            scaffold(self.workspace, "failed", None, "custom", False)
        self.assertEqual(self.deploy.read_text(encoding="utf-8"), self.original_deploy)
        self.assertFalse((self.workspace / "apps/failed").exists())
