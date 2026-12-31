#!/usr/bin/env python3
"""Unit tests for site/render-llms-txt.sh."""

from __future__ import annotations

from pathlib import Path
import subprocess
import tempfile
import unittest

SITE_DIR = Path(__file__).resolve().parent
REPO_ROOT = SITE_DIR.parent
SCRIPT_PATH = SITE_DIR / "render-llms-txt.sh"
BASE_URL = "https://raw.githubusercontent.com/lorenzolfm/garimpo/main/"


class RenderLlmsTxtTests(unittest.TestCase):
    def run_render(self, src: Path, dst: Path) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["/bin/sh", str(SCRIPT_PATH), str(src), str(dst)],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        )

    def test_repo_llms_txt_rewrites_all_relative_links(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_dir:
            output = Path(tmp_dir) / "llms.txt"
            result = self.run_render(REPO_ROOT / "llms.txt", output)
            self.assertEqual(result.returncode, 0, result.stderr)
            rendered = output.read_text(encoding="utf-8")
            self.assertIn(f"]({BASE_URL}docs/quickstart.md)", rendered)
            self.assertIn(f"]({BASE_URL}AGENTS.md)", rendered)
            self.assertNotIn("](docs/", rendered)
            self.assertNotIn("](AGENTS.md)", rendered)

    def test_preserves_absolute_and_site_links_and_strips_dot_slash(self) -> None:
        content = (
            "# garimpo\n"
            "- [Quick](./docs/quickstart.md) and [Guide](/docs/)\n"
            "- [Site](https://garimpo.lorenzo.sh/) and [Anchor](#top)\n"
        )
        with tempfile.TemporaryDirectory() as tmp_dir:
            src = Path(tmp_dir) / "in.txt"
            dst = Path(tmp_dir) / "out.txt"
            src.write_text(content, encoding="utf-8")
            result = self.run_render(src, dst)
            self.assertEqual(result.returncode, 0, result.stderr)
            rendered = dst.read_text(encoding="utf-8")
            self.assertIn(f"[Quick]({BASE_URL}docs/quickstart.md)", rendered)
            self.assertIn("[Guide](/docs/)", rendered)
            self.assertIn("[Site](https://garimpo.lorenzo.sh/)", rendered)
            self.assertIn("[Anchor](#top)", rendered)

    def test_rejects_illegal_inputs_and_unsafe_links(self) -> None:
        bad_cases = (
            ("", "empty"),
            ("# no links here\n", "at least one markdown link"),
            ("- [Escape](../secret.txt)\n", "invalid relative path"),
            ("- [Script](javascript:alert(1))\n", "disallowed link scheme"),
            ("- [Space](docs/has space.md)\n", "invalid markdown link target"),
            ("- [Open](docs/quickstart.md\n", "unterminated markdown link"),
        )
        with tempfile.TemporaryDirectory() as tmp_dir:
            root = Path(tmp_dir)
            for index, (content, expected) in enumerate(bad_cases):
                src = root / f"bad-{index}.txt"
                dst = root / f"out-{index}.txt"
                src.write_text(content, encoding="utf-8")
                result = self.run_render(src, dst)
                self.assertNotEqual(result.returncode, 0, f"expected failure for {content!r}")
                self.assertIn(expected, result.stderr)

            target = root / "target.txt"
            target.write_text("- [Quick](docs/quickstart.md)\n", encoding="utf-8")
            link = root / "symlink.txt"
            link.symlink_to(target)
            symlink_result = self.run_render(link, root / "symlink-out.txt")
            self.assertNotEqual(symlink_result.returncode, 0)
            self.assertIn("regular non-symlink file", symlink_result.stderr)


if __name__ == "__main__":
    unittest.main()
