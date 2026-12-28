"""Takes the app's icons from a Framework7 Icons package.

    python3 import.py <framework7-icons package folder>

Every icon of the set is drawn on a 56-unit square, larger or smaller on it so that they look
alike side by side. Makepad scales an icon to the bounds of its paths, so each path starts with a
point in both corners of the square: the icons then keep their places on it, and one size fits
all of them.
"""

import itertools
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ICONS = {
    # Actions
    "add": "plus", "attach": "paperclip", "check": "checkmark_alt", "close": "xmark", "copy": "doc_on_doc",
    "edit": "pencil", "download": "square_arrow_down", "filter": "line_horizontal_3_decrease_circle",
    "mic": "mic_fill", "more": "ellipsis", "paste": "doc_on_clipboard", "pin": "pin", "pinned": "pin_fill",
    "play": "play_fill", "prompts": "text_bubble", "refresh": "arrow_clockwise", "remove": "trash", "scan": "qrcode_viewfinder",
    "search": "search", "select": "checkmark_circle", "select_text": "selection_pin_in_out",
    "send_back": "arrow_uturn_left", "share": "square_arrow_up", "stop": "stop_fill",
    "stop_round": "stop_circle_fill", "undo": "arrow_uturn_left", "unpin": "pin_slash", "write": "square_pencil",
    # Directions
    "back": "chevron_left", "chevron_up": "chevron_up", "down": "chevron_down", "next": "chevron_right", "up": "arrow_up",
    # Things
    "agent": "sparkles", "archive": "archivebox", "bell": "bell_fill", "branch": "arrow_branch",
    "changes": "plus_slash_minus", "chat": "chat_bubble", "clock": "clock", "code": "chevron_left_slash_chevron_right",
    "computer": "desktopcomputer", "file": "doc_text", "files": "doc_on_doc", "folder": "folder",
    "folder_fill": "folder_fill", "globe": "globe", "hide": "eye_slash", "image": "photo", "keyboard": "keyboard", "link": "link",
    "lock": "lock_fill", "phone": "device_phone_portrait", "queue": "text_append",
    "relay": "antenna_radiowaves_left_right", "settings": "gear_alt", "shield": "shield_lefthalf_fill",
    "signal": "wifi", "slash": "command", "spark": "sparkles", "terminal": "chevron_left_slash_chevron_right",
    "text_size": "textformat_size", "tool": "hammer", "tray": "tray_arrow_down", "touch": "cursor_rays", "usage": "gauge", "workflow": "flowchart",
    # States
    "alert": "exclamationmark_triangle_fill", "bolt": "bolt_fill", "done": "checkmark_circle_fill",
    "failed": "xmark_circle_fill", "hand": "hand_raised_fill", "info": "info_circle", "moon": "moon_fill",
    "pending": "circle", "running": "smallcircle_fill_circle", "sun": "sun_max_fill", "waiting": "exclamationmark_circle_fill",
    # The tab bar: outlined, and filled for the tab on screen
    "tab-chats": "chat_bubble_2", "tab-chats-on": "chat_bubble_2_fill", "tab-projects": "folder",
    "tab-projects-on": "folder_fill", "tab-usage": "chart_bar", "tab-usage-on": "chart_bar_fill",
    "tab-workflows": "square_stack_3d_up", "tab-workflows-on": "square_stack_3d_up_fill",
}


def moved(path, x, y):
    """The path of an icon that is drawn at the origin and then moved into its place."""
    assert not re.search(r"[^MLCZ\d\s.,-]", path), path
    number = re.compile(r"-?\d+(?:\.\d+)?")
    count = itertools.count()
    return number.sub(lambda value: str(float(value[0]) + (y if next(count) % 2 else x)), path)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    svg = Path(sys.argv[1]) / "svg"
    for name, source in ICONS.items():
        text = (svg / f"{source}.svg").read_text(encoding="utf8")
        assert 'viewBox="0 0 56 56"' in text, source
        paths = re.findall(r' d="([^"]+)"', text)
        assert paths, source
        move = re.search(r'transform="translate\((\S+) (\S+)\)"', text)
        assert move or "transform" not in text, source
        if move:
            paths = [moved(path, float(move[1]), float(move[2])) for path in paths]
        numbers = lambda path: re.sub(r"\d+\.\d+", lambda number: f"{float(number[0]):.2f}".rstrip("0").rstrip("."), path)
        body = " ".join(numbers(path).strip() for path in paths)
        (HERE / f"{name}.svg").write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 56 56"><path d="M 0 0 M 56 56 {body}"/></svg>\n',
            encoding="utf8", newline="\n")
    # The logos of the agents come from `logos.py`.
    stale = sorted(path.name for path in HERE.glob("*.svg")
                   if path.stem not in ICONS and not path.stem.startswith("logo-"))
    print(f"{len(ICONS)} icons" + (f"; not from the set: {' '.join(stale)}" if stale else ""))


if __name__ == "__main__":
    main()
