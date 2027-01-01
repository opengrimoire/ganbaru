"""Print the accessibility tree of every application on the session bus."""

import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

INTERFACES = ("text", "editable_text", "action", "value", "selection")
STATES = ("FOCUSED", "SELECTED", "CHECKED", "EXPANDED", "EDITABLE")
SHOWN_CHARACTERS = 80


def describe(node):
    """Describe one node on one line.

    Parameters
    ----------
    node : Atspi.Accessible
        The node to describe.

    Returns
    -------
    str
        The role, name, interfaces, states, and text of the node.
    """
    offered = [name for name in INTERFACES if getattr(node, f"get_{name}_iface")()]
    states = node.get_state_set()
    held = [name.lower() for name in STATES if states.contains(getattr(Atspi.StateType, name))]
    parts = [node.get_role_name(), repr(node.get_name()[:SHOWN_CHARACTERS])]
    if offered:
        parts.append(f"[{', '.join(offered)}]")
    if held:
        parts.append(f"({', '.join(held)})")
    text = node.get_text_iface()
    if text:
        count = Atspi.Text.get_character_count(text)
        shown = Atspi.Text.get_text(text, 0, min(count, SHOWN_CHARACTERS))
        parts.append(f"{shown!r} caret={Atspi.Text.get_caret_offset(text)}")
    return " ".join(parts)


def print_tree(node, depth):
    """Print a node and everything below it.

    Parameters
    ----------
    node : Atspi.Accessible
        The top of the tree.
    depth : int
        The indentation of the node.

    Returns
    -------
    int
        The number of printed nodes.
    """
    print("  " * depth + describe(node))
    children = (node.get_child_at_index(index) for index in range(node.get_child_count()))
    return 1 + sum(print_tree(child, depth + 1) for child in children if child)


def main():
    """Print the trees, and fail when no application has one."""
    Atspi.init()
    desktop = Atspi.get_desktop(0)
    applications = [desktop.get_child_at_index(index) for index in range(desktop.get_child_count())]
    shown = sum(print_tree(application, 0) for application in applications if application)
    if shown <= len(applications):
        sys.exit("no application offers an accessibility tree")


main()
