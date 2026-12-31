"""Closed process-member observation categories; no paths or process IDs."""
CLASSES = {"cargo", "rustup", "rustc", "link", "cl", "mspdbsrv", "vctip", "git", "python", "python3",
           "cmd", "powershell", "conhost", "other", "unknown"}
STATES = {"not-attempted", "complete", "partial", "unavailable"}
COUNTS = {"unavailable", "zero", "one", "two-to-four", "five-plus"}
POST = {"not-attempted", "observed-exited", "none-observed", "unknown"}


def validate(observation, post):
    if type(observation) is not dict or set(observation) != {"state", "count", "basenameClasses"}:
        raise ValueError("member observation")
    state, count, classes = observation["state"], observation["count"], observation["basenameClasses"]
    if (type(state) is not str or state not in STATES or type(count) is not str or count not in COUNTS
            or type(classes) is not list or any(type(value) is not str or value not in CLASSES for value in classes)
            or classes != sorted(set(classes)) or type(post) is not str or post not in POST):
        raise ValueError("member observation")
    if state == "not-attempted" and (count != "unavailable" or classes or post != "not-attempted"):
        raise ValueError("member observation")
    if state in {"complete", "partial"} and count == "unavailable":
        raise ValueError("member observation")
    if count == "zero" and classes or count == "one" and len(classes) > 1:
        raise ValueError("member observation")
    if state == "complete" and count != "zero" and not classes:
        raise ValueError("member observation")
    return observation
