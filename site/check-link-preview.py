#!/usr/bin/env python3
"""Verify every HTML page under site/ has single-line link-preview meta tags."""

from html.parser import HTMLParser
from pathlib import Path
import sys

REQUIRED_OG_TAGS = (
    "og:title",
    "og:description",
    "og:type",
    "og:site_name",
    "og:url",
    "og:image",
    "og:image:width",
    "og:image:height",
    "og:image:alt",
)

REQUIRED_TWITTER_TAGS = (
    "twitter:card",
    "twitter:title",
    "twitter:description",
    "twitter:image",
    "twitter:image:alt",
)


class MetaTagParser(HTMLParser):
    def __init__(self, path: Path) -> None:
        super().__init__(convert_charrefs=True)
        self.path = path
        self.og_tags: dict[str, str] = {}
        self.twitter_tags: dict[str, str] = {}
        self.errors: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag != "meta":
            return

        line, _ = self.getpos()
        attr_map: dict[str, str | None] = {}
        for attr_name, attr_value in attrs:
            attr_map[attr_name] = attr_value
            if attr_value is not None and ("\n" in attr_value or "\r" in attr_value):
                self.errors.append(
                    f"{self.path}:{line}: <meta> attribute {attr_name!r} contains a newline"
                )

        prop = attr_map.get("property")
        name = attr_map.get("name")
        content = attr_map.get("content")

        if prop in REQUIRED_OG_TAGS:
            if content is None or not content.strip():
                self.errors.append(
                    f"{self.path}:{line}: meta property={prop!r} has empty or missing content"
                )
            else:
                self.og_tags[prop] = content

        if name in REQUIRED_TWITTER_TAGS:
            if content is None or not content.strip():
                self.errors.append(
                    f"{self.path}:{line}: meta name={name!r} has empty or missing content"
                )
            else:
                self.twitter_tags[name] = content


def check_html_file(path: Path, display_path: Path) -> list[str]:
    parser = MetaTagParser(display_path)
    parser.feed(path.read_text(encoding="utf-8"))
    parser.close()

    errors = list(parser.errors)
    for key in REQUIRED_OG_TAGS:
        if key not in parser.og_tags:
            errors.append(f"{display_path}: missing required meta tag property={key!r}")
    for key in REQUIRED_TWITTER_TAGS:
        if key not in parser.twitter_tags:
            errors.append(f"{display_path}: missing required meta tag name={key!r}")
    return errors


def check_site(root: Path) -> list[str]:
    html_files = sorted(root.rglob("*.html"))
    if not html_files:
        return [f"{root}: no .html files found"]

    errors: list[str] = []
    for html_file in html_files:
        try:
            display_path = html_file.relative_to(Path.cwd())
        except ValueError:
            display_path = html_file
        errors.extend(check_html_file(html_file, display_path))
    return errors


def main(argv: list[str]) -> int:
    if len(argv) > 2:
        print(f"usage: {argv[0]} [site_dir]", file=sys.stderr)
        return 2

    root = Path(argv[1]).resolve() if len(argv) == 2 else Path(__file__).resolve().parent
    errors = check_site(root)
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1

    count = len(list(root.rglob("*.html")))
    print(f"OK: checked {count} HTML file(s) under {root}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
