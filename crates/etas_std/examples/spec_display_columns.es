module app;
import std.text.{ColumnWidth, ColumnBias, WidthPolicy, display_width, truncate_columns, slice_columns, column_to_byte, expand_tabs};
flow main(args: Array<string>) -> i32 {
    let text = "A中é👩‍💻";
    if display_width(text) != Ok(6) { return 1; }
    if truncate_columns(text, 2) != Ok("A") { return 2; }
    if slice_columns(text, 2, 4) != Ok("é") { return 3; }
    if column_to_byte(text, 2, ColumnBias::After) != Ok(4) { return 4; }
    if column_to_byte(text, 2, ColumnBias::Before) != Ok(1) { return 5; }
    if expand_tabs("中\tx", 4, 1) != Ok("中 x") { return 6; }
    let narrow = WidthPolicy { ambiguous= ColumnWidth::Two, emoji= ColumnWidth::One };
    if display_width("Ω🇭🇰1️⃣", narrow) != Ok(4) { return 7; }
    if column_to_byte("́x", 0, ColumnBias::After) != Ok(2) { return 8; }
    if column_to_byte("́x", 0, ColumnBias::Before) != Ok(0) { return 9; }
    // The ZWJ straddles the 4096-byte measurement block. The cluster starts
    // in the previous block and takes two columns under the default policy.
    var prefix = "a";
    var n = 0;
    while n < 12 { prefix = prefix + prefix; n = n + 1; }
    let paragraph = std.text.byte_slice(prefix, [0, 4091))?.unwrap() + "👩‍💻x";
    if std.text.unicode.grapheme_count(paragraph) != 4093 { return 10; }
    if display_width(paragraph) != Ok(4094) { return 11; }
    let joined = prefix + "́x";
    if column_to_byte(joined, 4096, ColumnBias::After) != Ok(4098) { return 12; }
    return 0;
}
