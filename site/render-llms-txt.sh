#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
  echo "usage: $0 <input-llms-txt> <output-llms-txt>" >&2
  exit 2
fi

src="$1"
dst="$2"
base_url="https://raw.githubusercontent.com/lorenzolfm/garimpo/main/"
max_bytes=65536
max_lines=1000
max_links_per_line=32

if [ -L "$src" ] || [ ! -f "$src" ]; then
  echo "render-llms-txt: input must be a regular non-symlink file: $src" >&2
  exit 1
fi

if [ ! -s "$src" ]; then
  echo "render-llms-txt: input file is empty: $src" >&2
  exit 1
fi

size_bytes="$(wc -c < "$src" | tr -d '[:space:]')"
if [ "$size_bytes" -gt "$max_bytes" ]; then
  echo "render-llms-txt: input exceeds ${max_bytes} byte limit (${size_bytes} bytes)" >&2
  exit 1
fi

awk \
  -v base_url="$base_url" \
  -v max_lines="$max_lines" \
  -v max_links_per_line="$max_links_per_line" '
  BEGIN {
    link_count = 0
  }
  {
    if (NR > max_lines) {
      printf "render-llms-txt: exceeds %d line limit\n", max_lines > "/dev/stderr"
      exit 1
    }
    rest = $0
    out = ""
    steps = 0
    while ((pos = index(rest, "](")) > 0) {
      steps += 1
      if (steps > max_links_per_line) {
        printf "render-llms-txt:%d: exceeds %d links per line\n", NR, max_links_per_line > "/dev/stderr"
        exit 1
      }
      out = out substr(rest, 1, pos + 1)
      after = substr(rest, pos + 2)
      close_pos = index(after, ")")
      if (close_pos == 0) {
        printf "render-llms-txt:%d: unterminated markdown link\n", NR > "/dev/stderr"
        exit 1
      }
      target = substr(after, 1, close_pos - 1)
      rest = substr(after, close_pos)
      if (length(target) == 0 || target ~ /[[:space:]]/) {
        printf "render-llms-txt:%d: invalid markdown link target: %s\n", NR, target > "/dev/stderr"
        exit 1
      }
      link_count += 1
      if (target ~ /^(https?:\/\/|mailto:|\/|#)/) {
        out = out target
      } else {
        if (target ~ /^[A-Za-z][A-Za-z0-9+.-]*:/) {
          printf "render-llms-txt:%d: disallowed link scheme: %s\n", NR, target > "/dev/stderr"
          exit 1
        }
        strip_steps = 0
        while (substr(target, 1, 2) == "./") {
          strip_steps += 1
          if (strip_steps > 8) {
            printf "render-llms-txt:%d: excessive ./ prefix: %s\n", NR, target > "/dev/stderr"
            exit 1
          }
          target = substr(target, 3)
        }
        if (length(target) == 0 || target == "." || target == ".." || target ~ /(^|\/)\.\.(\/|$)/ || target ~ /\/\// || target ~ /\\/) {
          printf "render-llms-txt:%d: invalid relative path: %s\n", NR, target > "/dev/stderr"
          exit 1
        }
        out = out base_url target
      }
    }
    print out rest
  }
  END {
    if (NR == 0) {
      print "render-llms-txt: input has no lines" > "/dev/stderr"
      exit 1
    }
    if (link_count == 0) {
      print "render-llms-txt: expected at least one markdown link" > "/dev/stderr"
      exit 1
    }
  }
' "$src" > "$dst"

if [ ! -s "$dst" ]; then
  echo "render-llms-txt: rendered output is empty: $dst" >&2
  exit 1
fi

awk '
  {
    rest = $0
    while ((pos = index(rest, "](")) > 0) {
      after = substr(rest, pos + 2)
      close_pos = index(after, ")")
      if (close_pos == 0) {
        printf "render-llms-txt:%d: postcheck found unterminated link\n", NR > "/dev/stderr"
        exit 1
      }
      target = substr(after, 1, close_pos - 1)
      if (target !~ /^(https?:\/\/|mailto:|\/|#)/) {
        printf "render-llms-txt:%d: postcheck found unresolved link: %s\n", NR, target > "/dev/stderr"
        exit 1
      }
      rest = substr(after, close_pos + 1)
    }
  }
' "$dst"
