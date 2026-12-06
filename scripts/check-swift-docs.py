#!/usr/bin/env python3
"""Checks that every Swift declaration has a `///` documentation comment.

Usage: check-swift-docs.py DIR...

The project rule (Implementation.md §0) is that every type, property, method, initializer,
enum case and type alias is documented — private ones included. Declarations inside function
bodies (local variables, `switch` cases) are not members and are not checked. Exits 1 and
lists the offenders when anything is missing. Standard library only; run with `python3 -I`.
"""

import pathlib
import re
import sys

MODIFIERS = (r"(?:(?:public|private|fileprivate|internal|open|package|nonisolated|static|class|final|"
             r"override|mutating|nonmutating|lazy|weak|unowned|convenience|required|indirect|"
             r"isolated|dynamic|optional|(?:private|fileprivate|internal|public|package)\(set\))\s+)*")
DECLARATION = re.compile(r"^\s*" + MODIFIERS +
                         r"(func|var|let|class|struct|enum|actor|protocol|case|init|deinit|typealias|"
                         r"subscript|associatedtype)\b")
TYPE_OPENER = re.compile(r"^\s*" + MODIFIERS + r"(?:class|struct|enum|actor|protocol|extension)\b")
KEYWORDS = re.compile(r"\b(func|var|let|class|struct|enum|actor|protocol|init|typealias|case)\b")


def attribute_only(line: str) -> bool:
    """Whether a line holds only attributes (which may contain nested parentheses)."""
    stripped = line.strip()
    return stripped.startswith("@") and not KEYWORDS.search(re.sub(r"\(.*\)", "", stripped))


def strip_literals(line: str) -> str:
    """Removes string literals and line comments so braces inside them are not counted."""
    line = re.sub(r'#?"(?:\\.|[^"\\])*"#?', '""', line)
    return line.split("//", 1)[0]


def check(path: pathlib.Path) -> list[str]:
    """Returns `file:line: declaration` for each undocumented declaration in a file."""
    problems = []
    lines = path.read_text(encoding="utf-8").splitlines()
    stack: list[str] = []          # "type" or "code" per open brace
    in_multiline = False
    for number, raw in enumerate(lines, start=1):
        if raw.count('"""') % 2 == 1:
            in_multiline = not in_multiline
            continue
        if in_multiline:
            continue
        code = strip_literals(raw)
        member_scope = not stack or stack[-1] == "type"
        stripped = code.strip()
        if member_scope and DECLARATION.match(code) and not stripped.startswith("case let") and not stripped.startswith("case ."):
            previous = number - 2
            while previous >= 0 and attribute_only(lines[previous]):
                previous -= 1
            documented = previous >= 0 and (lines[previous].strip().startswith("///") or lines[previous].strip().endswith("*/"))
            if not documented:
                problems.append(f"{path}:{number}: {raw.strip()}")
        opener = "type" if TYPE_OPENER.match(code) else "code"
        for char in code:
            if char == "{":
                stack.append(opener)
                opener = "code"
            elif char == "}" and stack:
                stack.pop()
    return problems


def main() -> int:
    """Checks every `.swift` file below the given directories."""
    problems = []
    for directory in sys.argv[1:]:
        for path in sorted(pathlib.Path(directory).rglob("*.swift")):
            if ".build" in path.parts:
                continue
            problems.extend(check(path))
    for problem in problems:
        print(problem)
    if problems:
        print(f"{len(problems)} undocumented declaration(s)", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
