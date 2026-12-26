function read(derivation, text, line, found, found_count, quoted, i) {
  while ((getline line < derivation) > 0) {
    text = text line
  }
  close(derivation)
  if (text == "") {
    print derivation " is empty or can't be read" > "/dev/stderr"
    failed = 1
    exit 1
  }
  found_count = patsplit(text, found, /\("\/nix\/store\/[^"\\]+\.drv",\[/)
  for (i = 1; i <= found_count; i++) {
    split(found[i], quoted, "\"")
    needs[derivation][quoted[2]] = 1
  }
  for (source in sources) {
    if (index(text, source)) {
      compiles[derivation] = 1
    }
  }
  seen[derivation] = 1
}

FILENAME == ARGV[1] {
  sources[$1] = 1
  next
}

FILENAME == ARGV[2] {
  shared[$1] = 1
  next
}

{
  split("", visited)
  split("", waiting)
  waiting[$2] = 1
  while (length(waiting) > 0) {
    for (build in waiting) {
      break
    }
    delete waiting[build]
    visited[build] = 1
    if (!(build in seen)) {
      read(build)
    }
    if (build in needs) {
      for (need in needs[build]) {
        if (!(need in visited)) {
          waiting[need] = 1
        }
      }
    }
    if (build in compiles) {
      jobs[build] = jobs[build] " " $1
      count[build]++
      builds++
    }
  }
}

END {
  if (failed) {
    exit 1
  }
  if (builds == 0) {
    print "no job builds anything from the sources of nix/files.nix" > "/dev/stderr"
    exit 1
  }
  for (build in count) {
    if (count[build] > 1 && !(build in shared)) {
      print build ":" jobs[build] > "/dev/stderr"
      repeated = 1
    }
  }
  for (build in shared) {
    if (count[build] < 2) {
      print build " is built by one job: remove it from the shared builds" > "/dev/stderr"
      failed = 1
    }
  }
  if (failed) {
    exit 1
  }
  if (repeated) {
    print "several jobs need each build above. Two workers don't share what a pull request" \
      " builds, so each can compile it again: put it in one job" > "/dev/stderr"
    exit 1
  }
}
