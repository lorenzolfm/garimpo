#!/usr/bin/env python3
"""Verify every HTML page under site/ has single-line link-preview meta tags."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from html.parser import HTMLParser
import os
from pathlib import Path
import sys
from typing import Union
from urllib.parse import urlsplit

HTML_FILES_COUNT_MAX = 1024
HTML_FILE_SIZE_BYTES_MAX = 2 * 1024 * 1024
DIRECTORY_ENTRIES_COUNT_MAX = 10_000
META_ATTRIBUTES_COUNT_MAX = 64

VALID_TWITTER_CARDS = (
    "summary",
    "summary_large_image",
    "app",
    "player",
)


class MetaKind(Enum):
    PROPERTY = "property"
    NAME = "name"


class MetaValueKind(Enum):
    TEXT = "text"
    TOKEN = "token"
    HTTPS_URL = "https_url"
    POSITIVE_INT = "positive_int"
    TWITTER_CARD = "twitter_card"


class HeadState(Enum):
    BEFORE_HEAD = "before_head"
    IN_HEAD = "in_head"
    AFTER_HEAD = "after_head"


@dataclass(frozen=True)
class MetaRule:
    kind: MetaKind
    key: str
    value_kind: MetaValueKind

    def __post_init__(self) -> None:
        assert isinstance(self.kind, MetaKind)
        assert len(self.key) > 0
        assert self.key == self.key.strip()
        assert isinstance(self.value_kind, MetaValueKind)

    def label(self) -> str:
        assert isinstance(self.kind, MetaKind)
        assert len(self.key) > 0
        return f"{self.kind.value}={self.key!r}"


@dataclass(frozen=True)
class SiteCheckOk:
    root: Path
    html_files_count: int

    def __post_init__(self) -> None:
        assert self.root.is_absolute()
        assert self.html_files_count > 0
        assert self.html_files_count <= HTML_FILES_COUNT_MAX


@dataclass(frozen=True)
class SiteCheckFailed:
    errors: tuple[str, ...]

    def __post_init__(self) -> None:
        assert len(self.errors) > 0
        assert all(len(message) > 0 for message in self.errors)


SiteCheckResult = Union[SiteCheckOk, SiteCheckFailed]


REQUIRED_META_RULES = (
    MetaRule(MetaKind.PROPERTY, "og:title", MetaValueKind.TEXT),
    MetaRule(MetaKind.PROPERTY, "og:description", MetaValueKind.TEXT),
    MetaRule(MetaKind.PROPERTY, "og:type", MetaValueKind.TOKEN),
    MetaRule(MetaKind.PROPERTY, "og:site_name", MetaValueKind.TEXT),
    MetaRule(MetaKind.PROPERTY, "og:url", MetaValueKind.HTTPS_URL),
    MetaRule(MetaKind.PROPERTY, "og:image", MetaValueKind.HTTPS_URL),
    MetaRule(MetaKind.PROPERTY, "og:image:width", MetaValueKind.POSITIVE_INT),
    MetaRule(MetaKind.PROPERTY, "og:image:height", MetaValueKind.POSITIVE_INT),
    MetaRule(MetaKind.PROPERTY, "og:image:alt", MetaValueKind.TEXT),
    MetaRule(MetaKind.NAME, "twitter:card", MetaValueKind.TWITTER_CARD),
    MetaRule(MetaKind.NAME, "twitter:title", MetaValueKind.TEXT),
    MetaRule(MetaKind.NAME, "twitter:description", MetaValueKind.TEXT),
    MetaRule(MetaKind.NAME, "twitter:image", MetaValueKind.HTTPS_URL),
    MetaRule(MetaKind.NAME, "twitter:image:alt", MetaValueKind.TEXT),
)

REQUIRED_RULES_BY_KEY = {(rule.kind, rule.key): rule for rule in REQUIRED_META_RULES}

assert HTML_FILES_COUNT_MAX > 0
assert HTML_FILE_SIZE_BYTES_MAX > 0
assert DIRECTORY_ENTRIES_COUNT_MAX > 0
assert META_ATTRIBUTES_COUNT_MAX > 0
assert len(REQUIRED_META_RULES) > 0
assert len(REQUIRED_RULES_BY_KEY) == len(REQUIRED_META_RULES)


def validate_meta_value(rule: MetaRule, value: str) -> str | None:
    assert isinstance(rule, MetaRule)
    assert isinstance(value, str)

    if not value.strip():
        return "has empty or missing content"

    if rule.value_kind is MetaValueKind.TEXT:
        return None

    if rule.value_kind is MetaValueKind.TOKEN:
        if any(char.isspace() for char in value):
            return f"must not contain whitespace (got {value!r})"
        return None

    if rule.value_kind is MetaValueKind.HTTPS_URL:
        if any(char.isspace() for char in value):
            return f"must be an https:// URL without whitespace (got {value!r})"
        parsed = urlsplit(value)
        try:
            _ = parsed.port
        except ValueError:
            return f"has an invalid URL port (got {value!r})"
        if parsed.scheme != "https" or not parsed.hostname:
            return f"must be an absolute https:// URL (got {value!r})"
        return None

    if rule.value_kind is MetaValueKind.POSITIVE_INT:
        if not (value.isascii() and value.isdigit() and value[0] != "0"):
            return f"must be a positive decimal integer (got {value!r})"
        return None

    if rule.value_kind is MetaValueKind.TWITTER_CARD:
        if value not in VALID_TWITTER_CARDS:
            allowed = ", ".join(VALID_TWITTER_CARDS)
            return f"must be one of ({allowed}) (got {value!r})"
        return None

    raise AssertionError(f"unhandled MetaValueKind: {rule.value_kind!r}")


class MetaTagParser(HTMLParser):
    def __init__(self, path: Path) -> None:
        assert isinstance(path, Path)
        super().__init__(convert_charrefs=True)
        self.path = path
        self.head_state = HeadState.BEFORE_HEAD
        self.template_depth = 0
        self.seen_rules: set[tuple[MetaKind, str]] = set()
        self.errors: list[str] = []
        assert self.head_state is HeadState.BEFORE_HEAD
        assert self.template_depth == 0

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        assert isinstance(tag, str)
        assert self.template_depth >= 0

        if tag == "template":
            self.template_depth += 1
            return

        if self.template_depth > 0:
            return

        if tag == "head":
            line, _ = self.getpos()
            if self.head_state is HeadState.BEFORE_HEAD:
                self.head_state = HeadState.IN_HEAD
            else:
                self.errors.append(f"{self.path}:{line}: duplicate <head> element")
            return

        if tag == "body":
            if self.head_state is not HeadState.AFTER_HEAD:
                self.head_state = HeadState.AFTER_HEAD
            return

        if tag == "meta":
            self._check_meta_tag(attrs)

    def handle_endtag(self, tag: str) -> None:
        assert isinstance(tag, str)
        assert self.template_depth >= 0

        if tag == "template":
            if self.template_depth > 0:
                self.template_depth -= 1
            return

        if self.template_depth > 0:
            return

        if tag == "head" and self.head_state is HeadState.IN_HEAD:
            self.head_state = HeadState.AFTER_HEAD

    def _check_meta_tag(self, attrs: list[tuple[str, str | None]]) -> None:
        assert self.template_depth == 0
        line, _ = self.getpos()
        assert line >= 1

        if len(attrs) > META_ATTRIBUTES_COUNT_MAX:
            self.errors.append(
                f"{self.path}:{line}: <meta> has {len(attrs)} attributes "
                f"(limit {META_ATTRIBUTES_COUNT_MAX})"
            )
            return

        attributes: dict[str, str | None] = {}
        for attr_name, attr_value in attrs:
            if attr_value is not None and ("\n" in attr_value or "\r" in attr_value):
                self.errors.append(
                    f"{self.path}:{line}: <meta> attribute {attr_name!r} contains a newline"
                )
            if attr_name in attributes:
                self.errors.append(
                    f"{self.path}:{line}: <meta> has duplicate attribute {attr_name!r}"
                )
            else:
                attributes[attr_name] = attr_value

        content = attributes.get("content")
        property_name = attributes.get("property")
        meta_name = attributes.get("name")

        if meta_name == "description" and self.head_state is HeadState.IN_HEAD:
            if content is None or not content.strip():
                self.errors.append(
                    f"{self.path}:{line}: meta name='description' has empty or missing content"
                )

        candidates = (
            (MetaKind.PROPERTY, property_name),
            (MetaKind.NAME, meta_name),
        )
        for kind, key in candidates:
            if key is None:
                continue
            rule = REQUIRED_RULES_BY_KEY.get((kind, key))
            if rule is None:
                continue
            self._record_required_meta(rule, content, line)

    def _record_required_meta(self, rule: MetaRule, content: str | None, line: int) -> None:
        assert isinstance(rule, MetaRule)
        assert line >= 1

        if self.head_state is not HeadState.IN_HEAD:
            self.errors.append(
                f"{self.path}:{line}: meta {rule.label()} must appear inside <head>"
            )
            return

        rule_id = (rule.kind, rule.key)
        if rule_id in self.seen_rules:
            self.errors.append(f"{self.path}:{line}: duplicate meta {rule.label()}")
            return

        self.seen_rules.add(rule_id)
        if content is None:
            self.errors.append(
                f"{self.path}:{line}: meta {rule.label()} has empty or missing content"
            )
            return

        value_error = validate_meta_value(rule, content)
        if value_error is not None:
            self.errors.append(f"{self.path}:{line}: meta {rule.label()} {value_error}")


def check_html_file(path: Path, display_path: Path) -> list[str]:
    assert path.is_absolute()
    assert isinstance(display_path, Path)

    try:
        with path.open("rb") as handle:
            raw_bytes = handle.read(HTML_FILE_SIZE_BYTES_MAX + 1)
    except OSError as exc:
        return [f"{display_path}: failed to read file: {exc.strerror or exc}"]

    if len(raw_bytes) > HTML_FILE_SIZE_BYTES_MAX:
        return [f"{display_path}: file exceeds {HTML_FILE_SIZE_BYTES_MAX} byte limit"]

    assert len(raw_bytes) <= HTML_FILE_SIZE_BYTES_MAX
    try:
        html_text = raw_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        return [f"{display_path}: file is not valid UTF-8: {exc.reason}"]

    parser = MetaTagParser(display_path)
    parser.feed(html_text)
    parser.close()

    errors = list(parser.errors)
    for rule in REQUIRED_META_RULES:
        if (rule.kind, rule.key) not in parser.seen_rules:
            errors.append(f"{display_path}: missing required meta tag {rule.label()}")
    return errors


def display_path_for(path: Path, cwd: Path) -> Path:
    assert path.is_absolute()
    assert cwd.is_absolute()
    try:
        return path.relative_to(cwd)
    except ValueError:
        return path


def discover_html_files(root: Path, cwd: Path) -> tuple[list[Path], list[str]]:
    assert root.is_absolute()
    assert root.is_dir()

    html_files: list[Path] = []
    errors: list[str] = []
    visited_entries_count = 0

    def record_walk_error(exc: OSError) -> None:
        errors.append(f"{root}: directory traversal error: {exc.strerror or exc}")

    for dirpath, dirnames, filenames in os.walk(
        root,
        topdown=True,
        onerror=record_walk_error,
        followlinks=False,
    ):
        dirnames.sort()
        filenames.sort()
        visited_entries_count += len(dirnames) + len(filenames)
        if visited_entries_count > DIRECTORY_ENTRIES_COUNT_MAX:
            errors.append(
                f"{root}: directory tree exceeds {DIRECTORY_ENTRIES_COUNT_MAX} entry limit"
            )
            break

        current_dir = Path(dirpath)
        for filename in filenames:
            if not filename.endswith(".html"):
                continue

            candidate = current_dir / filename
            display_path = display_path_for(candidate, cwd)
            if candidate.is_symlink():
                try:
                    resolved_target = candidate.resolve(strict=True)
                except OSError as exc:
                    errors.append(
                        f"{display_path}: broken or unreadable symlink: {exc.strerror or exc}"
                    )
                    continue
                try:
                    resolved_target.relative_to(root)
                except ValueError:
                    errors.append(f"{display_path}: symlink escapes site root {root}")
                    continue
                if not resolved_target.is_file():
                    errors.append(f"{display_path}: symlink does not target a regular file")
                    continue
            elif not candidate.is_file():
                errors.append(f"{display_path}: not a regular file")
                continue

            if len(html_files) >= HTML_FILES_COUNT_MAX:
                errors.append(
                    f"{root}: HTML file count exceeds {HTML_FILES_COUNT_MAX} file limit"
                )
                return html_files, errors

            html_files.append(candidate)

    assert len(html_files) <= HTML_FILES_COUNT_MAX
    return html_files, errors


def check_site(root: Path) -> SiteCheckResult:
    assert isinstance(root, Path)

    try:
        resolved_root = root.resolve(strict=True)
    except OSError as exc:
        return SiteCheckFailed((f"{root}: cannot access directory: {exc.strerror or exc}",))

    if not resolved_root.is_dir():
        return SiteCheckFailed((f"{resolved_root}: not a directory",))

    cwd = Path.cwd().resolve()
    html_files, errors = discover_html_files(resolved_root, cwd)

    if not html_files and not errors:
        return SiteCheckFailed((f"{resolved_root}: no .html files found",))

    for html_file in html_files:
        display_path = display_path_for(html_file, cwd)
        errors.extend(check_html_file(html_file, display_path))

    if errors:
        return SiteCheckFailed(tuple(errors))

    assert len(html_files) > 0
    return SiteCheckOk(root=resolved_root, html_files_count=len(html_files))


def main(arguments: list[str]) -> int:
    assert len(arguments) >= 1

    if len(arguments) > 2:
        print(f"usage: {arguments[0]} [site_dir]", file=sys.stderr)
        exit_code = 2
    else:
        root = Path(arguments[1]) if len(arguments) == 2 else Path(__file__).resolve().parent
        result = check_site(root)
        if isinstance(result, SiteCheckFailed):
            for error in result.errors:
                print(error, file=sys.stderr)
            exit_code = 1
        elif isinstance(result, SiteCheckOk):
            print(f"OK: checked {result.html_files_count} HTML file(s) under {result.root}")
            exit_code = 0
        else:
            raise AssertionError(f"unhandled SiteCheckResult: {result!r}")

    assert exit_code in (0, 1, 2)
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
