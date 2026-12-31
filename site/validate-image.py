#!/usr/bin/env python3
"""Smoke-test a built garimpo-site Docker image over real HTTP requests."""

from __future__ import annotations

import gzip
import http.client
import re
import subprocess
import sys
import time

STARTUP_ATTEMPTS_MAX = 40
STARTUP_POLL_SECONDS = 0.25
HTTP_TIMEOUT_SECONDS = 5.0
RESPONSE_BODY_BYTES_MAX = 1024 * 1024

EXPECTED_LLMS_HEADERS = {
    "content-type": "text/plain; charset=utf-8",
    "content-encoding": "gzip",
    "cache-control": "public, max-age=3600",
    "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
    "x-content-type-options": "nosniff",
    "referrer-policy": "no-referrer",
    "x-frame-options": "DENY",
    "permissions-policy": "camera=(), microphone=(), geolocation=()",
    "cross-origin-opener-policy": "same-origin",
    "cross-origin-resource-policy": "same-origin",
}

MARKDOWN_LINK_RE = re.compile(r"\]\(([^)]+)\)")
ALLOWED_LINK_PREFIXES = ("https://", "http://", "mailto:", "/", "#")


def request(
    port: int,
    method: str,
    path: str,
    headers: dict[str, str] | None = None,
) -> tuple[int, dict[str, str], bytes]:
    assert 1 <= port <= 65535
    assert method in ("GET", "HEAD", "POST")
    assert path.startswith("/")

    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=HTTP_TIMEOUT_SECONDS)
    try:
        connection.request(method, path, headers=headers or {})
        response = connection.getresponse()
        body = response.read(RESPONSE_BODY_BYTES_MAX + 1)
        assert len(body) <= RESPONSE_BODY_BYTES_MAX
        header_map = {key.lower(): value for key, value in response.getheaders()}
        return response.status, header_map, body
    finally:
        connection.close()


def wait_until_ready(port: int) -> None:
    assert 1 <= port <= 65535
    last_error: Exception | None = None
    for _ in range(STARTUP_ATTEMPTS_MAX):
        try:
            status, _, _ = request(port, "GET", "/")
            if status == 200:
                return
        except OSError as exc:
            last_error = exc
        time.sleep(STARTUP_POLL_SECONDS)
    raise RuntimeError(f"site container did not become ready on port {port}: {last_error}")


def verify_llms_txt(port: int) -> None:
    assert 1 <= port <= 65535

    status, headers, raw_body = request(
        port,
        "GET",
        "/llms.txt",
        headers={"Accept-Encoding": "gzip"},
    )
    if status != 200:
        raise AssertionError(f"GET /llms.txt returned {status}, expected 200")

    for name, expected in EXPECTED_LLMS_HEADERS.items():
        actual = headers.get(name)
        if actual != expected:
            raise AssertionError(
                f"GET /llms.txt header {name!r} was {actual!r}, expected {expected!r}"
            )

    vary = headers.get("vary", "")
    if "Accept-Encoding" not in vary:
        raise AssertionError(f"GET /llms.txt missing Vary: Accept-Encoding (got {vary!r})")

    text = gzip.decompress(raw_body).decode("utf-8")
    if not text.startswith("# garimpo"):
        raise AssertionError("GET /llms.txt body did not start with '# garimpo'")

    links = MARKDOWN_LINK_RE.findall(text)
    if not links:
        raise AssertionError("GET /llms.txt contained no markdown links")
    for target in links:
        if not target.startswith(ALLOWED_LINK_PREFIXES):
            raise AssertionError(f"GET /llms.txt contains unresolved relative link: {target!r}")

    head_status, head_headers, head_body = request(port, "HEAD", "/llms.txt")
    if head_status != 200:
        raise AssertionError(f"HEAD /llms.txt returned {head_status}, expected 200")
    if head_headers.get("content-type") != "text/plain; charset=utf-8":
        raise AssertionError(
            f"HEAD /llms.txt content-type was {head_headers.get('content-type')!r}"
        )
    if head_body:
        raise AssertionError("HEAD /llms.txt returned a non-empty body")

    post_status, _, _ = request(port, "POST", "/llms.txt")
    if post_status != 403:
        raise AssertionError(f"POST /llms.txt returned {post_status}, expected 403")


def verify_pages(port: int) -> None:
    assert 1 <= port <= 65535
    for path in ("/", "/docs/"):
        status, headers, _ = request(port, "GET", path)
        if status != 200:
            raise AssertionError(f"GET {path} returned {status}, expected 200")
        content_type = headers.get("content-type", "")
        if not content_type.startswith("text/html"):
            raise AssertionError(f"GET {path} content-type was {content_type!r}")


def main(arguments: list[str]) -> int:
    assert len(arguments) >= 1
    if len(arguments) != 2:
        print(f"usage: {arguments[0]} <image-tag>", file=sys.stderr)
        return 2

    image_tag = arguments[1]
    assert len(image_tag) > 0

    container_id = subprocess.check_output(
        ["docker", "run", "-d", "-p", "127.0.0.1::8080", image_tag],
        text=True,
        timeout=30,
    ).strip()
    assert len(container_id) >= 12

    try:
        port_output = subprocess.check_output(
            ["docker", "port", container_id, "8080/tcp"],
            text=True,
            timeout=10,
        ).strip()
        port = int(port_output.splitlines()[0].rsplit(":", 1)[1])
        wait_until_ready(port)
        verify_pages(port)
        verify_llms_txt(port)
        print(f"OK: validated HTTP responses for {image_tag}")
        return 0
    finally:
        subprocess.run(
            ["docker", "rm", "-f", container_id],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=30,
        )


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
