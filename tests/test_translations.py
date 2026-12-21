"""The translation files match strings.json and the entity texts of the library."""

from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

ROOT = Path(__file__).parent.parent
COMPONENT = ROOT / "custom_components" / "bshb"


def load(path: Path) -> Any:
    """A JSON file."""
    return json.loads(path.read_text(encoding="utf-8"))


def keys(value: Any, prefix: str = "") -> set[str]:
    """Every key path of a JSON document."""
    if not isinstance(value, dict):
        return {prefix}
    found: set[str] = set()
    for key, child in value.items():
        found |= keys(child, f"{prefix}.{key}" if prefix else key)
    return found


def test_english_is_strings_plus_library_texts() -> None:
    english = load(COMPONENT / "translations" / "en.json")
    library = load(ROOT / "crates" / "bshb-ha" / "translations" / "en.json")
    strings = load(COMPONENT / "strings.json")
    issues = {**strings["issues"], **library["issues"]}
    assert english == {**strings, "entity": library["entity"], "issues": issues}


def test_german_has_every_key() -> None:
    english = load(COMPONENT / "translations" / "en.json")
    german = load(COMPONENT / "translations" / "de.json")
    assert keys(german) == keys(english)
    library = load(ROOT / "crates" / "bshb-ha" / "translations" / "de.json")
    assert german["entity"] == library["entity"]
    assert library["issues"].items() <= german["issues"].items()


def test_placeholders_match() -> None:
    english = load(COMPONENT / "translations" / "en.json")
    german = load(COMPONENT / "translations" / "de.json")

    def leaves(value: Any, prefix: str = "") -> dict[str, str]:
        if isinstance(value, str):
            return {prefix: value}
        return {
            k: v
            for key, child in value.items()
            for k, v in leaves(child, f"{prefix}.{key}").items()
        }

    placeholder = re.compile(r"\{(\w+)\}")
    german_leaves = leaves(german)
    for path, text in leaves(english).items():
        assert set(placeholder.findall(text)) == set(placeholder.findall(german_leaves[path])), path


def test_translation_keys_of_the_code_exist() -> None:
    strings = load(COMPONENT / "strings.json")
    source = "\n".join(p.read_text(encoding="utf-8") for p in COMPONENT.glob("*.py"))
    for key in set(re.findall(r'translation_key="(\w+)"', source)):
        assert key in strings["exceptions"] or key in strings["issues"], key
    for key in set(re.findall(r'errors\["base"\] = "(\w+)"|_pairing_error = "(\w+)"', source)):
        for name in filter(None, key):
            assert name in strings["config"]["error"], name
