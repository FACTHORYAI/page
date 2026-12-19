#!/usr/bin/env python3
"""rebrand.py check on built files: a mark that is two strings side by side is not a mark.

  python3 facthory/test_check_scan.py
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rebrand  # noqa: E402

CARRIED = frozenset({"craft_docx", "craft_ui", "craft_pptx", "craft_ui_widgets", "craft_zip"})
FORBID = ["wordcraft", "lightcraft", "artcraft"]


def hits(text: str) -> list[str]:
    return rebrand.scan("bin", text, FORBID, [], CARRIED)


class Scan(unittest.TestCase):
    def test_strings_laid_side_by_side_by_a_binary_are_not_marks(self) -> None:
        for text in (
            "urihttp://schemas.microsoft.com/office/wordcraft_docx::read::chunkhttp://schemas.openxml",
            "condensednarrowblackheavythinlightcraft_ui.service",
            "chartcraft_pptx::read::chartcraft_pptx::write::chart",
            "x/office/wordcraft_ui_widgets::button",
            "thinlightcraft_zip",
        ):
            self.assertEqual(hits(text), [], text)

    def test_a_real_mark_still_fails(self) -> None:
        for text in (
            "wordcraft",
            "the Wordcraft editor",
            "Wordcraft is a word processor",
            "wordcraft_cli::main",  # cli is not a carried crate
            "wordcraft_",
            "wordcraft_docxy::x",  # a longer name is another crate
            "wordcraft-docx",
            "lightcraft.app",
            "artcraft_ui_other",
        ):
            self.assertTrue(hits(text), text)

    def test_only_marks_that_end_in_craft_can_join(self) -> None:
        self.assertTrue(rebrand.scan("b", "storytold_docx", ["storytold"], [], CARRIED))

    def test_carried_crates_come_from_the_archives(self) -> None:
        names = rebrand.carried_crates()
        self.assertTrue(names and all(n == n.lower() and "-" not in n for n in names))
        self.assertTrue(any(n.startswith("craft_") for n in names))


if __name__ == "__main__":
    unittest.main()
