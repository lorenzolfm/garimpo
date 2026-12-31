import argparse
import pathlib
import re
import shlex
import subprocess
import sys
import tempfile

PROGRAMS = ("garimpo", "garimpo-worker")
USAGE_ERROR = 2
OPTIONS_OF = {
    "--accept": ["admin", "pairing-token", "create", "--machine", "m"],
    "--accept-project": ["admin", "pairing-token", "create", "--machine", "m"],
}


def blocks(guide):
    fence = re.compile(r"^( *)```(\w+)([^\n]*)\n(.*?)^\1```$", re.M | re.S)
    for indent, language, info, body in fence.findall(guide):
        title = re.search(r'title="([^"]+)"', info)
        text = re.sub(f"^{indent}", "", body, flags=re.M)
        yield language, title and title[1], text


def commands(shell):
    lexer = shlex.shlex(shell.replace("\\\n", " "), posix=True, punctuation_chars="|&;<>()")
    lexer.whitespace_split = True
    lexer.whitespace = " \t"
    lexer.commenters = ""
    words = []
    for word in [*lexer, "\n"]:
        if word.strip("|&;()\n") == "":
            yield words
            words = []
        else:
            words.append(word)


def without_redirects(words):
    kept = []
    skip = False
    for word in words:
        if skip:
            skip = False
        elif set(word) <= {"<", ">"}:
            skip = True
        else:
            kept.append(word)
    return kept


def program_calls(shell):
    for words in commands(shell.replace("\n", " ; ").replace("\\ ; ", " ")):
        words = without_redirects(words)
        if words[:1] == ["sudo"]:
            words = words[1:]
        if words[:2] == ["nix", "run"] and "--" in words:
            flake, rest = words[2], words[words.index("--") + 1 :]
            words = [flake.split("#")[1], *rest]
        elif words[:2] == ["nix", "shell"] and "-c" in words:
            words = words[words.index("-c") + 1 :]
        if words[:1] and words[0] in PROGRAMS:
            yield words


def documented_calls(guide):
    for language, title, text in blocks(guide):
        if language == "sh" and title is None:
            yield from program_calls(text)
    prose = re.sub(r"^( *)```.*?^\1```$", "", guide, flags=re.M | re.S)
    for code in re.findall(r"`([^`\n]+)`", prose):
        words = code.split()
        if words[0] in OPTIONS_OF:
            yield ["garimpo", *OPTIONS_OF[words[0]], *words]
        elif len(words) > 1 and words[1] != "/" and "…" not in words:
            yield from program_calls(code)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("guide", type=pathlib.Path)
    parser.add_argument("--garimpo", type=pathlib.Path, required=True)
    parser.add_argument("--garimpo-worker", type=pathlib.Path, required=True)
    parser.add_argument("--web", type=pathlib.Path, required=True)
    options = parser.parse_args()
    programs = {"garimpo": options.garimpo, "garimpo-worker": options.garimpo_worker}
    guide = options.guide.read_text()
    problems = []

    calls = sorted({tuple(call) for call in documented_calls(guide)})
    for name, *arguments in calls:
        with tempfile.TemporaryDirectory() as empty:
            done = subprocess.run(
                [programs[name], *arguments],
                cwd=empty,
                env={"HOME": empty},
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )
            print(f"exit {done.returncode}: {shlex.join([name, *arguments])}")
            if done.returncode == USAGE_ERROR:
                first = done.stderr.splitlines()[0]
                problems.append(f"{shlex.join([name, *arguments])}: {first}")

    files = {title: (language, text) for language, title, text in blocks(guide) if title}
    server = options.garimpo.read_bytes()
    settings = {
        setting
        for title in ("settings.env", "settings.env, new entries")
        for setting in re.findall(r"^([A-Z_]+)=", files[title][1], re.M)
    }
    for setting in sorted(settings):
        if setting.encode() not in server:
            problems.append(f"settings.env: garimpo doesn't read {setting}")
    web = "".join(path.read_text() for path in (options.web / "build").rglob("*.js"))
    module = files["garimpo-server.nix"][1] + files["garimpo-server.nix, new entry"][1]
    web_settings = set(re.findall(r"^ *(GARIMPO_(?!COMMIT)[A-Z_]+) =", module, re.M))
    for setting in sorted(web_settings):
        if setting not in web:
            problems.append(f"garimpo-server.nix: the web app doesn't read {setting}")

    used = {name for name, *_ in calls}
    if used != set(PROGRAMS) or len(settings) < 10 or len(web_settings) < 3:
        problems.append("found too few commands or settings: the guide's format changed")
    if problems:
        sys.exit("docs/quickstart.md is out of date:\n" + "\n".join(problems))


main()
