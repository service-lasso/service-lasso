"""#2624. Reconcile controller-owned observations only, never imported reports."""
import json
import re

DECLARED = "declared_setup_orders_checks_outputs_and_refuses_unbound_inputs"
CANCEL = "selected_setup_advances_owned_tasks_and_stops_between_effects"
GAPS = {
    "2266": "Broker materialization, generation, access policy, writeback and rotation",
    "2267": "endpoint selectors, globalenv, commandline and actual server declarations",
    "2268": "health types/timing, hooks, isolation and interactive semantics",
    "2261": "declared setup and localcert safe effects",
}
PARTICIPANTS = {"@localcert", "@java", "lasso-gateway", "lasso-api", "lasso-process-custodian"}


def baseline(value, code, required):
    # Called only after the strict parser has checked duplicate keys and types.
    return (code == 1 and set(value) == {"suite", "ok", "focused", "runtimes", "cases",
                                         "requiredRemainingIssues"}
            and value["suite"] == "providers" and value["ok"] is False and value["focused"] is False
            and sorted(value["runtimes"]) == ["@java", "@node", "@python"]
            and sorted(value["cases"]) == sorted(required)
            and value["requiredRemainingIssues"] == GAPS)


def exact(actual, expected):
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError("incomplete current provider setup proof")


def reconcile(results, *, linux_all, participants, reader):
    """No ok override. The standalone driver and other hosts remain separate."""
    if (linux_all is not True or set(participants) != PARTICIPANTS
            or any(not isinstance(v, str) or not re.fullmatch("[0-9a-f]{64}", v)
                   for v in participants.values())):
        raise ValueError("missing Linux setup participants")
    exact(results.get("providers"), dict(ok=False, exitCode=1, passedCases=7,
          blockers={"requiredRemainingIssues": 4}, inventoryVerified=True))
    exact(results.get("operations"), dict(ok=True, exitCode=0, passedCases=10, setupReplayVerified=True))

    def checked(name, evidence):
        exact(results.get(name), dict(ok=True, evidence=evidence))

    for case in (DECLARED, CANCEL):
        checked("policy-" + case, dict(suite="lifecycle", test=case))
    pinned = results.get("selected-actions-pinned")
    evidence = pinned.get("evidence") if isinstance(pinned, dict) else None
    digest = evidence.get("sha256") if isinstance(evidence, dict) else None
    if not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("missing selected client identity")
    checked("selected-actions-pinned", dict(revision=reader, sha256=digest))
    checked("localcert-generation", dict(qualified=False, generatedStores=2,
                                         filesPerStore=5, repeatEffects=0))
    pins = dict(participants, archive="08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46",
                mkcert="6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52")
    checked("localcert-sdk", dict(qualified=False, suite="localcert-sdk", pins=pins,
                                   generatedStores=1, files=5, postrestartReplay=True,
                                   stableSetupOperation=True, certificateReads=2, trustInstall=False))
    return dict(qualified=False, host="linux-x64", covered=["2261"],
                remaining=sorted(set(GAPS) - {"2261"}))
