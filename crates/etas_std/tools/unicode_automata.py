"""Compile Unicode property and boundary tables for the Etas UTF-8 scanner."""

from json import dumps


def prefix_trie(labels):
    root = {}
    for code, label in enumerate(labels):
        if 0xD800 <= code <= 0xDFFF:
            continue
        node = root
        path = chr(code).encode()
        for byte in path[:-1]:
            node = node.setdefault(byte, {})
        node[path[-1]] = label
    return root


def append_utf8_rows(root, terminal, continuation_rows, terminal_count):
    # A valid continuation is in 0x80..0xBF. Identical suffixes share a row,
    # including suffixes reached from different grapheme histories.
    def target(node):
        if isinstance(node, int):
            return terminal[node]
        row = tuple(target(node[byte]) if byte in node else 0 for byte in range(128, 192))
        return continuation_rows.setdefault(row, terminal_count + len(continuation_rows))

    return tuple(target(root[byte]) if byte in root else 0 for byte in range(256))


def table_source(name, roots, continuation_rows, terminal_roots, output_weights):
    edges = [target for row in roots for target in row]
    bases = [row * 256 for row in terminal_roots]
    for row in continuation_rows:
        # The source indexes with the original byte, including its 0x80 bias.
        bases.append(len(edges) - 128)
        edges.extend(row)
    if max(edges) // 32 + 48 > 126:
        raise ValueError("Unicode automaton exceeds printable two-digit encoding")

    def array(key, values):
        return f"let {name}_{key}: Array<usize> = [\n" + "".join(
            "    " + ", ".join(map(str, values[i:i + 16])) + ",\n"
            for i in range(0, len(values), 16)) + "];\n"

    high = "".join(chr(48 + state // 32) for state in edges)
    low = "".join(chr(48 + state % 32) for state in edges)
    text = f'let {name}_HIGH = {dumps(high)}.utf8;\nlet {name}_LOW = {dumps(low)}.utf8;\n'
    text += array("BASE", bases)
    for key, weights in output_weights.items():
        text += array(key, weights + [0] * len(continuation_rows))
    return text


def scalar_fold_table(name, labels, weight_sets):
    count = max(labels) + 1
    rows = {}
    root = append_utf8_rows(prefix_trie(labels), range(count), rows, count)
    return table_source(name, [root], rows, [0] * count, weight_sets)


def grapheme_step(state, properties):
    previous, odd_ri, pictograph, conjunct = state
    kind, indic, extended_pictographic = properties
    controls = ("Control", "CR", "LF")
    if previous is None:                                      # GB1
        boundary = True
    elif previous == "CR" and kind == "LF":                   # GB3
        boundary = False
    elif previous in controls or kind in controls:            # GB4, GB5
        boundary = True
    else:
        boundary = not (
            (previous == "L" and kind in ("L", "V", "LV", "LVT")) or  # GB6
            (previous in ("LV", "V") and kind in ("V", "T")) or       # GB7
            (previous in ("LVT", "T") and kind == "T") or            # GB8
            kind in ("Extend", "ZWJ", "SpacingMark") or              # GB9, GB9a
            previous == "Prepend" or                                # GB9b
            (conjunct == "linked" and indic == "Consonant") or        # GB9c
            (pictograph == "joined" and extended_pictographic) or     # GB11
            (odd_ri and kind == "RegionalIndicator")                 # GB12, GB13
        )
    if extended_pictographic or (pictograph == "base" and kind == "Extend"):
        next_pictograph = "base"
    elif pictograph == "base" and kind == "ZWJ":
        next_pictograph = "joined"
    else:
        next_pictograph = None
    if indic == "Consonant":
        next_conjunct = "base"
    elif conjunct and indic == "Linker":
        next_conjunct = "linked"
    elif indic == "Extend":
        next_conjunct = conjunct
    else:
        next_conjunct = None
    return (kind, kind == "RegionalIndicator" and not odd_ri, next_pictograph, next_conjunct), int(boundary)


def grapheme_table(properties, labels):
    initial = (None, False, None, None)
    states = {initial: 0}
    pending = [initial]
    transitions = []
    for state in pending:
        row = []
        for prop in properties:
            target, boundary = grapheme_step(state, prop)
            if target not in states:
                states[target] = len(states)
                pending.append(target)
            row.append((states[target], boundary))
        transitions.append(row)

    # Merge histories with identical observable transitions before composing
    # them with UTF-8. An output is emitted only on the last byte of a scalar.
    groups = [0] * len(states)
    while True:
        seen = {}
        refined = [seen.setdefault(tuple((groups[t], b) for t, b in row), len(seen))
                   for row in transitions]
        if refined == groups:
            break
        groups = refined

    rows = {group: [(groups[t], b) for t, b in row] for group, row in zip(groups, transitions)}
    terminals = {(groups[0], 0): 0}
    for row in rows.values():
        for target in row:
            terminals.setdefault(target, len(terminals))
    trie = prefix_trie(labels)
    continuation_rows = {}
    roots = [append_utf8_rows(trie, [terminals[t] for t in rows[group]], continuation_rows, len(terminals))
             for group in range(len(rows))]
    return table_source("BOUNDARY", roots, continuation_rows, [g for g, _ in terminals], {
        "BREAK": [boundary for _, boundary in terminals],
        "JOIN": [1 - boundary for _, boundary in terminals],
    })
