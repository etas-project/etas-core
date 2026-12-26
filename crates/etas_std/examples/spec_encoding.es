module app.main;

public flow main(args: Array<string>) -> i32 ![] {
    // Canonical encodings, including both possible tail lengths.
    for sample in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
        let (text, encoded) = sample;
        if std.codec.base64.encode(text.utf8) != encoded { return 1; }
        if std.codec.base64.decode(encoded) != Ok(text.utf8) { return 2; }
    }
    let octets = std.bytes.from_array([0, 251, 254, 255]);
    if std.codec.hex.encode(octets) != "00fbfeff" || std.codec.hex.decode("00FBfeFf") != Ok(octets) { return 3; }
    if std.codec.base64.encode_url(octets) != "APv-_w" || std.codec.base64.decode_url("APv-_w") != Ok(octets) { return 4; }
    if std.codec.hex.decode("") != Ok(std.bytes.empty()) || std.codec.base64.decode_url("") != Ok(std.bytes.empty()) { return 5; }
    for invalid in ["f", "0x12", " 0", "g0", "é"] {
        if std.codec.hex.decode(invalid) != Err(std.codec.hex.DecodeError::InvalidInput) { return 6; }
    }
    for invalid in ["Zg", "Zg=", "Zg===", "Zg\n=", "AA=A", "A===", "====", "Zh==", "Zm9=", "-_8=", "Zg==AAAA"] {
        if std.codec.base64.decode(invalid) != Err(std.codec.base64.DecodeError::InvalidInput) { return 7; }
    }
    for invalid in ["A", "Zg=", "Zg==", "Zh", "Zm9", "+/8", " Zg", "-_9"] {
        if std.codec.base64.decode_url(invalid) != Err(std.codec.base64.DecodeError::InvalidInput) { return 8; }
    }

    // Check against wire bytes independently of round trips.
    if std.bytes.read_i16_le(std.bytes.from_array([254, 255])) != Some(-2) { return 9; }
    if std.bytes.read_i16_be(std.bytes.from_array([128, 0])) != Some(std.math.min_value<i16>()) { return 10; }
    if std.bytes.read_u32_be(octets) != Some(16514815) { return 11; }
    if std.bytes.write_u32_le(16514815) != std.bytes.from_array([255, 254, 251, 0]) { return 12; }
    if std.bytes.read_u32_be(std.bytes.empty()).is_some() || std.bytes.read_i16_be(octets).is_some() { return 13; }
    let minimum = std.math.min_value<i128>();
    if std.bytes.read_i128_le(std.bytes.write_i128_le(minimum)) != Some(minimum) { return 14; }
    let maximum = std.math.max_value<u128>();
    if std.bytes.read_u128_be(std.bytes.write_u128_be(maximum)) != Some(maximum) { return 15; }

    if std.text.repeat("ab", usize::maximum())? != Err(std.text.TextError::LengthOverflow) { return 16; }
    if std.text.display_width("A中é") != Ok(4) { return 17; }
    if std.text.truncate_columns("A中é", 2) != Ok("A") || std.text.slice_columns("A中é", 1, 3) != Ok("中") { return 18; }
    if std.text.column_to_byte("A中é", 2, std.text.ColumnBias::Before) != Ok(1) { return 19; }
    if std.text.column_to_byte("A中é", 2, std.text.ColumnBias::After) != Ok(4) { return 20; }
    if std.text.expand_tabs("a\tb", 4, 1) != Ok("a  b") || std.text.display_width("a\tb").is_ok() { return 21; }
    return 0;
}
