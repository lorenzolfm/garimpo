import collections
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import tomllib

LOGQL = re.compile(
    r"\s*sum by \((?P<by>\w+)\) \(\s*count_over_time\(\s*"
    r"(?P<pipeline>\{.+)\s\[\w+\]\s*\)\s*\)\s*",
    re.DOTALL,
)
LOGCLI = [
    "logcli",
    "--stdin",
    "--quiet",
    "--output=jsonl",
    "query",
    "--limit=0",
    "--include-common-labels",
]


def run(command, text=None):
    return subprocess.run(command, input=text, capture_output=True, text=True, check=False)


def key(labels):
    return tuple(sorted(labels.items()))


def rule_test(case, query):
    return {
        "name": f"{case['probe']}: {case['name']}",
        "interval": "1m",
        "input_series": [
            {"series": " ".join(series["name"].split()), "values": series["values"]}
            for series in case["series"]
        ],
        "promql_expr_test": [
            {
                "expr": query,
                "eval_time": case["at"],
                "exp_samples": [
                    {
                        "labels": "{%s}"
                        % ", ".join(
                            f"{name}={json.dumps(value)}"
                            for name, value in answer["labels"].items()
                        ),
                        "value": answer["value"],
                    }
                    for answer in case.get("answers", [])
                ],
            }
        ],
    }


def check_promql(cases, queries):
    tests = [rule_test(case, queries[case["probe"]]) for case in cases]
    body = {"evaluation_interval": "1m", "fuzzy_compare": True, "tests": tests}
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory, "tests.json")
        path.write_text(json.dumps(body))
        done = run(["promtool", "test", "rules", str(path)])
    return [] if done.returncode == 0 else [done.stdout + done.stderr]


def count_lines(case, query):
    by, pipeline = LOGQL.fullmatch(query).group("by", "pipeline")
    counts = collections.Counter()
    for entry in case["lines"]:
        done = run(
            [*LOGCLI, pipeline],
            (entry["line"] + "\n") * entry["times"],
        )
        if done.returncode != 0:
            raise RuntimeError(done.stderr)
        for line in done.stdout.splitlines():
            labels = entry["labels"] | json.loads(line)["labels"]
            counts[key({by: labels.get(by, "")})] += 1
    return counts


def check_logql(cases, queries):
    failures = []
    for name in sorted({case["probe"] for case in cases}):
        done = run(["logcli", "fmt"], queries[name])
        if done.returncode != 0 or not LOGQL.fullmatch(queries[name]):
            failures.append(f"{name}: not a count of log lines in valid LogQL\n{done.stderr}")
            return failures
    for case in cases:
        expected = {key(answer["labels"]): answer["value"] for answer in case.get("answers", [])}
        counted = dict(count_lines(case, queries[case["probe"]]))
        if counted != expected:
            failures.append(
                f"{case['probe']}: {case['name']}\n  expected {expected}\n  counted  {counted}"
            )
    return failures


def main(config_path, cases_path):
    probes = tomllib.loads(pathlib.Path(config_path).read_text())["metric_probe"]
    cases = tomllib.loads(pathlib.Path(cases_path).read_text())["case"]
    promql = {probe["name"]: probe["promql"] for probe in probes if "promql" in probe}
    logql = {probe["name"]: probe["logql"] for probe in probes if "logql" in probe}
    failures = [
        f"{name}: no case"
        for name in sorted((promql.keys() | logql.keys()) - {case["probe"] for case in cases})
    ]
    failures += check_promql([case for case in cases if case["probe"] in promql], promql)
    failures += check_logql([case for case in cases if case["probe"] in logql], logql)
    if failures:
        sys.exit("\n".join(failures))
    print(f"{len(promql)} PromQL and {len(logql)} LogQL probes gave the answers of {len(cases)} cases")


main(*sys.argv[1:])
