#!/usr/bin/env python3
"""Unit tests for site/check-link-preview.py."""

from __future__ import annotations

import contextlib
import importlib.util
import io
from pathlib import Path
import sys
import tempfile
import unittest

SITE_DIR = Path(__file__).resolve().parent
SCRIPT_PATH = SITE_DIR / "check-link-preview.py"


def load_checker_module():
    spec = importlib.util.spec_from_file_location("check_link_preview", SCRIPT_PATH)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


checker = load_checker_module()

VALID_META_LINES = (
    '<meta name="description" content="Docs description." />',
    '<meta property="og:title" content="Docs" />',
    '<meta property="og:description" content="Docs description." />',
    '<meta property="og:type" content="website" />',
    '<meta property="og:site_name" content="garimpo" />',
    '<meta property="og:url" content="https://garimpo.lorenzo.sh/docs/" />',
    '<meta property="og:image" content="https://garimpo.lorenzo.sh/share.jpg" />',
    '<meta property="og:image:width" content="1200" />',
    '<meta property="og:image:height" content="630" />',
    '<meta property="og:image:alt" content="Card alt text" />',
    '<meta name="twitter:card" content="summary_large_image" />',
    '<meta name="twitter:title" content="Docs" />',
    '<meta name="twitter:description" content="Docs description." />',
    '<meta name="twitter:image" content="https://garimpo.lorenzo.sh/share.jpg" />',
    '<meta name="twitter:image:alt" content="Card alt text" />',
)


def build_html(meta_lines: tuple[str, ...] = VALID_META_LINES, body: str = "") -> str:
    head = "\n    ".join(meta_lines)
    return (
        "<!doctype html>\n"
        '<html lang="en">\n'
        "  <head>\n"
        '    <meta charset="utf-8" />\n'
        f"    {head}\n"
        "  </head>\n"
        f"  <body>{body}</body>\n"
        "</html>\n"
    )


class LinkPreviewCheckerTests(unittest.TestCase):
    def check_html(self, html_text: str) -> list[str]:
        with tempfile.TemporaryDirectory() as tmp_dir:
            html_path = Path(tmp_dir) / "index.html"
            html_path.write_text(html_text, encoding="utf-8")
            return checker.check_html_file(html_path.resolve(), Path("index.html"))

    def test_real_site_passes(self) -> None:
        result = checker.check_site(SITE_DIR)
        self.assertIsInstance(result, checker.SiteCheckOk)
        self.assertEqual(result.html_files_count, 2)

    def test_valid_html_self_closing_and_void_tags_pass(self) -> None:
        self.assertEqual(self.check_html(build_html()), [])
        void_lines = tuple(line.replace(" />", ">") for line in VALID_META_LINES)
        self.assertEqual(self.check_html(build_html(void_lines)), [])

    def test_missing_each_required_tag_fails(self) -> None:
        for rule in checker.REQUIRED_META_RULES:
            filtered = tuple(
                line for line in VALID_META_LINES if f'"{rule.key}"' not in line
            )
            errors = self.check_html(build_html(filtered))
            self.assertTrue(
                any(f"missing required meta tag {rule.label()}" in err for err in errors),
                f"expected missing error for {rule.label()}, got {errors}",
            )

    def test_duplicate_required_meta_tag_fails(self) -> None:
        duplicated = VALID_META_LINES + ('<meta property="og:title" content="Second" />',)
        errors = self.check_html(build_html(duplicated))
        self.assertTrue(
            any("duplicate meta property='og:title'" in err for err in errors),
            errors,
        )

    def test_duplicate_attribute_uses_first_value_and_fails(self) -> None:
        replaced = tuple(
            '<meta property="og:title" content="" content="Fallback" />'
            if 'property="og:title"' in line
            else line
            for line in VALID_META_LINES
        )
        errors = self.check_html(build_html(replaced))
        self.assertTrue(any("duplicate attribute 'content'" in err for err in errors), errors)
        self.assertTrue(
            any("og:title" in err and "empty or missing content" in err for err in errors),
            errors,
        )

    def test_multiline_attribute_and_charref_newline_fail(self) -> None:
        replaced = tuple(
            '<meta name="description" content="Line one\nLine two" />'
            if 'name="description"' in line
            else line
            for line in VALID_META_LINES
        )
        errors = self.check_html(build_html(replaced))
        self.assertTrue(any("contains a newline" in err for err in errors), errors)

        charref_replaced = tuple(
            '<meta property="og:description" content="Line one&#10;Line two" />'
            if 'property="og:description"' in line
            else line
            for line in VALID_META_LINES
        )
        charref_errors = self.check_html(build_html(charref_replaced))
        self.assertTrue(any("contains a newline" in err for err in charref_errors), charref_errors)

    def test_meta_outside_head_and_inside_template_rejected(self) -> None:
        without_title = tuple(
            line for line in VALID_META_LINES if 'property="og:title"' not in line
        )
        in_body_html = build_html(
            without_title,
            body='<meta property="og:title" content="Body title" />',
        )
        errors = self.check_html(in_body_html)
        self.assertTrue(any("must appear inside <head>" in err for err in errors), errors)
        self.assertTrue(
            any("missing required meta tag property='og:title'" in err for err in errors),
            errors,
        )

        in_template = without_title + (
            '<template><meta property="og:title" content="Template" /></template>',
        )
        template_errors = self.check_html(build_html(in_template))
        self.assertTrue(
            any("missing required meta tag property='og:title'" in err for err in template_errors),
            template_errors,
        )

    def test_url_and_dimension_and_card_format_validation(self) -> None:
        bad_cases = (
            ('property="og:url"', 'content="/docs/"', "absolute https:// URL"),
            ('property="og:image"', 'content="http://garimpo.lorenzo.sh/share.jpg"', "https://"),
            ('name="twitter:image"', 'content="https://garimpo.lorenzo.sh:bad/x.jpg"', "port"),
            ('property="og:image:width"', 'content="1200px"', "positive decimal integer"),
            ('property="og:image:height"', 'content="0"', "positive decimal integer"),
            ('property="og:image:height"', 'content="0630"', "positive decimal integer"),
            ('property="og:image:width"', 'content="\u00b2"', "positive decimal integer"),
            ('name="twitter:card"', 'content="large"', "must be one of"),
            ('property="og:type"', 'content="web site"', "whitespace"),
            ('name="description"', 'content="   "', "empty or missing content"),
        )
        for selector, replacement, expected in bad_cases:
            modified = tuple(
                f"<meta {selector} {replacement} />" if selector in line else line
                for line in VALID_META_LINES
            )
            errors = self.check_html(build_html(modified))
            self.assertTrue(
                any(expected in err for err in errors),
                f"expected {expected!r} for {selector} {replacement}, got {errors}",
            )

    def test_filesystem_errors_and_bounds(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_dir:
            root = Path(tmp_dir)

            missing = checker.check_site(root / "does-not-exist")
            self.assertIsInstance(missing, checker.SiteCheckFailed)
            self.assertIn("cannot access directory", missing.errors[0])

            empty = checker.check_site(root)
            self.assertIsInstance(empty, checker.SiteCheckFailed)
            self.assertIn("no .html files found", empty.errors[0])

            regular_file = root / "not-a-dir.txt"
            regular_file.write_text("hi", encoding="utf-8")
            not_dir = checker.check_site(regular_file)
            self.assertIsInstance(not_dir, checker.SiteCheckFailed)
            self.assertIn("not a directory", not_dir.errors[0])

            (root / "subdir.html").mkdir()
            (root / "index.html").write_text(build_html(), encoding="utf-8")
            with_html_dir = checker.check_site(root)
            self.assertIsInstance(with_html_dir, checker.SiteCheckOk)
            self.assertEqual(with_html_dir.html_files_count, 1)

            bad_utf8 = root / "bad.html"
            bad_utf8.write_bytes(b"\xff\xfe")
            utf8_result = checker.check_site(root)
            self.assertIsInstance(utf8_result, checker.SiteCheckFailed)
            self.assertTrue(any("not valid UTF-8" in err for err in utf8_result.errors))
            bad_utf8.unlink()

            outside = Path(tmp_dir).parent / f"outside-{Path(tmp_dir).name}.html"
            outside.write_text(build_html(), encoding="utf-8")
            try:
                escaping_link = root / "escape.html"
                escaping_link.symlink_to(outside)
                escape_result = checker.check_site(root)
                self.assertIsInstance(escape_result, checker.SiteCheckFailed)
                self.assertTrue(any("escapes site root" in err for err in escape_result.errors))
                escaping_link.unlink()
            finally:
                outside.unlink(missing_ok=True)

            broken_link = root / "broken.html"
            broken_link.symlink_to(root / "missing-target.html")
            broken_result = checker.check_site(root)
            self.assertIsInstance(broken_result, checker.SiteCheckFailed)
            self.assertTrue(
                any("broken or unreadable symlink" in err for err in broken_result.errors)
            )
            broken_link.unlink()

    def test_duplicate_head_and_attribute_limit_rejected(self) -> None:
        duplicate_head = build_html().replace("</head>", "</head><head></head>")
        dup_errors = self.check_html(duplicate_head)
        self.assertTrue(any("duplicate <head>" in err for err in dup_errors), dup_errors)

        extra_attrs = " ".join(
            f'data-a{index}="v"' for index in range(checker.META_ATTRIBUTES_COUNT_MAX + 1)
        )
        too_many_attrs = VALID_META_LINES + (f"<meta {extra_attrs} />",)
        attr_errors = self.check_html(build_html(too_many_attrs))
        self.assertTrue(any("attributes (limit" in err for err in attr_errors), attr_errors)

    def test_oversized_file_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_dir:
            huge_path = Path(tmp_dir) / "huge.html"
            huge_path.write_bytes(b"a" * (checker.HTML_FILE_SIZE_BYTES_MAX + 1))
            errors = checker.check_html_file(huge_path.resolve(), Path("huge.html"))
            self.assertTrue(any("byte limit" in err for err in errors), errors)

    def test_main_exit_codes(self) -> None:
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            self.assertEqual(checker.main(["check-link-preview.py", "a", "b"]), 2)
        self.assertIn("usage:", stderr.getvalue())

        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            self.assertEqual(checker.main(["check-link-preview.py", str(SITE_DIR)]), 0)
        self.assertIn("OK: checked 2 HTML file(s)", stdout.getvalue())

        with tempfile.TemporaryDirectory() as tmp_dir:
            empty_stderr = io.StringIO()
            with contextlib.redirect_stderr(empty_stderr):
                self.assertEqual(checker.main(["check-link-preview.py", tmp_dir]), 1)
            self.assertIn("no .html files found", empty_stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
