# This is script quickly put together to analyze the results of the test runs
# It is by no means structured in a good way and was developed ad-hoc as new information for the
# analysis was needed.
# This should have ideally been split up into several files

import json
import re
import statistics as st
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

FILE_RE = re.compile(r"^(?P<name>.+)_(?P<rep>\d{2})\.json$")


@dataclass
class TraceEntry:
    unix_us: int
    event: str
    reason: None | str


@dataclass
class Violation:
    file_name: str
    rule: str
    elevator: int | None
    floor: int | None
    unix_us: int

    def __repr__(self) -> str:
        return f"{self.file_name}: {self.rule} (elevator-{self.elevator} floor-{self.floor} unix-{self.unix_us})"


def extract_event(event) -> tuple[str, str | None]:
    if isinstance(event, str):
        return event, None

    event_type, value = next(iter(event.items()))
    reason = value if isinstance(value, str) else None
    return event_type, reason


def extract_captures(raw_trace: list[dict]) -> dict[str, int]:
    captures = {}
    for entry in raw_trace:
        event = next(iter(entry.values()))["event"]
        if isinstance(event, dict) and "Captured" in event:
            cap = event["Captured"]
            captures[cap["name"]] = cap["elevator"]
    return captures


def extract_max_attempt(raw_trace: list[dict]) -> int:
    max_attempt = 0
    for entry in raw_trace:
        event = next(iter(entry.values()))["event"]
        if isinstance(event, dict) and "OrderInjected" in event:
            attempt = event["OrderInjected"]["attempt"]
            max_attempt = max(max_attempt, attempt)
    return max_attempt


def extract_orch_events_sequence(raw_trace: list[dict]) -> tuple:
    events = []
    for entry in raw_trace:
        if "Orchestrator" in entry:
            event, _ = extract_event(entry["Orchestrator"]["event"])
            events.append(event)
    return tuple(events)


def extract_violations(raw_violations: list[dict], file_name: str) -> list[Violation]:
    violations = []
    for entry in raw_violations:
        rule, data = next(iter(entry.items()))
        violations.append(
            Violation(
                file_name=file_name,
                rule=rule,
                elevator=data.get("elevator_id"),
                floor=data.get("floor"),
                unix_us=data["unix_us"],
            )
        )
    return violations


def extract_injected_orders(raw_trace: list[dict]) -> list[tuple]:
    orders = []
    for entry in raw_trace:
        event = next(iter(entry.values()))["event"]
        if isinstance(event, dict) and "OrderInjected" in event:
            order = event["OrderInjected"]
            orders.append((order["elevator_id"], order["order"], order["floor"]))
    return orders


@dataclass
class TestResult:
    name: str
    outcome: str
    trace: list[TraceEntry]
    captures: dict[str, int]
    max_attempt: int
    event_sequence: tuple
    violations: list[Violation]
    injected_orders: list[tuple]
    seed: int

    @classmethod
    def from_json(cls, raw: dict, file_name) -> "TestResult":
        raw_outcome = raw["outcome"]
        outcome = "Passed" if raw_outcome == "Passed" else raw_outcome["Failed"]

        trace = []
        for entry in raw["trace"]:
            inner = next(iter(entry.values()))
            event, reason = extract_event(inner["event"])
            trace.append(
                TraceEntry(unix_us=inner["unix_us"], event=event, reason=reason)
            )

        return cls(
            name=raw["name"],
            outcome=outcome,
            trace=trace,
            captures=extract_captures(raw["trace"]),
            max_attempt=extract_max_attempt(raw["trace"]),
            event_sequence=extract_orch_events_sequence(raw["trace"]),
            violations=extract_violations(raw["violations"], file_name),
            injected_orders=extract_injected_orders(raw["trace"]),
            seed=raw["seed"],
        )


@dataclass
class AggregateResult:
    min: int
    median: int
    max: int

    def __repr__(self) -> str:
        return f"min: {format_duration(self.min)} max: {format_duration(self.max)} median: {format_duration(self.median)}"

    def __format__(self, format_spec: str, /) -> str:
        return format(repr(self), format_spec)


@dataclass
class Analysis:
    test_name: str
    outcome: str
    duration: AggregateResult
    abort_reasons: list[str]
    captures: dict[str, list[int]]
    teardowns: int
    respawns: int
    orders_injected: int
    max_attempt: int
    orders_unconfirmed: int
    num_distinct_event_sequences: int
    violations: list[Violation]
    violation_counts: dict

    def get_column_header(self):
        return "name,outcome,duration,abort reasons,captures,teardowns,respawns,orders_injected,max_attempt,orders_unconfirmed,distinct sequences,violations,violation counts"

    def __repr__(self) -> str:
        caps = format_captures(self.captures)
        violations = format_violations(self.violations)
        return f"{self.test_name},{self.outcome},{self.duration},{self.abort_reasons},{caps},{self.teardowns},{self.respawns},{self.orders_injected},{self.max_attempt},{self.orders_unconfirmed},{self.num_distinct_event_sequences},{violations},{format_violation_counts(self.violation_counts)}"


def format_duration(duration: int) -> str:
    return f"{duration / 1000 / 1000:.3}s"


def format_captures(captures: dict[str, list[int]]) -> str:
    if len(captures.keys()) == 0:
        return "-"
    return " ".join(f"{name}: {dict(Counter(vals))}" for name, vals in captures.items())


def format_violations(violations: list[Violation]) -> str:
    if not violations:
        return "-"
    return " ".join(str(v) for v in violations)


def format_violation_counts(counts: dict):
    res = ""
    for rule, (runs, reports) in counts.items():
        res += f"{rule}: ({runs} runs - {reports} reports)     "
    return res


def load_files(folder: str) -> list[TestResult]:
    test_res = []
    for path in Path(folder).iterdir():
        if bool(re.fullmatch(FILE_RE, path.name)):
            test_res.append(
                TestResult.from_json(json.loads(path.read_text()), path.name)
            )
    return test_res


# ----- HELPERS -------------


def aggregate_durations(durations: list[int]) -> AggregateResult:
    return AggregateResult(
        max=max(durations),
        median=st.median(durations),
        min=min(durations),
    )


def duration(rep: TestResult):
    start = rep.trace[0].unix_us
    end = rep.trace[-1].unix_us
    return end - start


def abort_reason(rep: TestResult) -> str | None:
    if rep.outcome == "Passed":
        return None

    return next((t.reason for t in rep.trace if t.event == "TearDown"), None)


def aggregate_captures(test_reps: list[TestResult]):
    res = {}

    for rep in test_reps:
        for name, elev in rep.captures.items():
            id_list = res.get(name, None)
            if id_list is None:
                res[name] = [elev]
            else:
                res[name].append(elev)
    return res


# --------------------------------


def analyze(test_reps: list[TestResult]) -> Analysis:
    outcomes = [res.outcome for res in test_reps]
    passed = outcomes.count("Passed")
    failed = len(test_reps) - passed
    outcome = f"{passed}/{passed + failed}"

    duration_res = aggregate_durations([duration(res) for res in test_reps])

    abort_reasons = [abort_reason(rep) for rep in test_reps]
    abort_reasons = Counter([val for val in abort_reasons if val is not None])

    captures = aggregate_captures(test_reps)

    tot_respawns = 0
    tot_teardowns = 0
    orders_injected = 0
    orders_unconfirmed = 0

    for rep in test_reps:
        tot_teardowns += len(
            [val.event for val in rep.trace if val.event == "TearDown"]
        )
        tot_respawns += len([val.event for val in rep.trace if val.event == "Respawn"])
        orders_injected += len(
            [val.event for val in rep.trace if val.event == "OrderInjected"]
        )
        orders_unconfirmed += len(
            [val.event for val in rep.trace if val.event == "OrderUnconfirmed"]
        )

    max_attempt = max(rep.max_attempt for rep in test_reps)

    # get number of distinct orchestrator event sequences
    num_sequences = len({rep.event_sequence for rep in test_reps})

    violations: list[Violation] = []
    for rep in test_reps:
        violations.extend(rep.violations)

    violations.sort(key=lambda v: v.file_name)

    violation_counts = {}

    for rule in {v.rule for v in violations}:
        # Num runs that reported that rule
        runs = len({v.file_name for v in violations if v.rule == rule})
        num_reports = len([v for v in violations if v.rule == rule])

        violation_counts[rule] = (runs, num_reports)

    return Analysis(
        test_name=test_reps[0].name,
        outcome=outcome,
        duration=duration_res,
        abort_reasons=abort_reasons,
        captures=captures,
        respawns=tot_respawns,
        teardowns=tot_teardowns,
        orders_injected=orders_injected,
        max_attempt=max_attempt,
        orders_unconfirmed=orders_unconfirmed,
        num_distinct_event_sequences=num_sequences,
        violations=violations,
        violation_counts=violation_counts,
    )


def compare_orders(path1, path2):

    path1 = Path(path1)
    path2 = Path(path2)

    res1 = TestResult.from_json(json.loads(path1.read_text()), path1.name)
    res2 = TestResult.from_json(json.loads(path2.read_text()), path2.name)

    orders1 = res1.injected_orders
    orders2 = res2.injected_orders

    outcome1 = "Passed" if res1.outcome == "Passed" else "Failed"
    outcome2 = "Passed" if res2.outcome == "Passed" else "Failed"

    n = min(len(orders1), len(orders2))
    print(
        f"seed ({res1.seed}/{res2.seed}) {'equal' if orders1[:n] == orders2[:n] else 'different'} over the first {n} orders    outcome (1:{outcome1} , 2:{outcome2}"
    )


if __name__ == "__main__":
    folder = sys.argv[1] if len(sys.argv) > 1 else sys.exit("No folder supplied")
    res = load_files(folder)

    test_reps = {}

    for test in res:
        if test.name in test_reps:
            test_reps[test.name].append(test)
        else:
            test_reps[test.name] = [test]

    analyses = [analyze(reps) for reps in test_reps.values()]

    for analysis in analyses:
        print(analysis)

    with open(Path(folder) / "result.csv", "w") as f:
        f.write(analyses[0].get_column_header() + "\n")
        for analysis in analyses:
            f.writelines(str(analysis) + "\n")

    if (Path(folder) / "manual").is_dir():
        for rep in range(10):
            compare_orders(
                f"{folder}/CHAOS-ORDERS_{rep:02}.json",
                f"{folder}/manual/CHAOS-ORDERS_{rep:02}.json",
            )
