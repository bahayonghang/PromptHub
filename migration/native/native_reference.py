"""One strict decoder for the baseline inventory and raw capture objects."""
import json
import re


class Invalid(ValueError):
    pass


def require(ok, reason):
    if not ok:
        raise Invalid(reason)


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "duplicate JSON field")
    return result


def reference(native):
    inventory = json.loads((native / "inventory.json").read_bytes(), object_pairs_hook=unique)
    require(type(inventory) is dict, "invalid inventory")
    build = inventory.get("commit")
    require(type(build) is str and re.fullmatch("[0-9a-f]{40}", build), "invalid reference pin")
    return build
