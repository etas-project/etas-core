module std.bytes;

// Read exactly one integer. Accumulating from the most significant octet
// keeps each intermediate value representable even at width 128.
flow integer_bits(value: bytes, little: bool) -> u128 ![] {
    var bits: u128 = 0;
    var index: usize = 0;
    while index < value.length {
        let offset = if little { value.length - 1 - index } else { index };
        bits = bits * 256 + value[offset]?.unwrap().bits;
        index = index + 1;
    }
    return bits;
}

flow integer_bytes(bits: u128, width: usize, little: bool) -> bytes ![] {
    var data: Array<u8> = [];
    var remaining = bits;
    while data.length < width {
        data = data.push(u8 { bits= remaining % 256 });
        remaining = remaining / 256;
    }
    if !little { data = data.reverse(); }
    return bytes { data= data };
}

public flow read_u16_le(value: bytes) -> Option<u16> ![] {
    if value.length != 2 { return None; }
    return Some(u16 { bits= integer_bits(value, true) });
}
public flow write_u16_le(value: u16) -> bytes ![] {
    return integer_bytes(value.bits, 2, true);
}

public flow read_u16_be(value: bytes) -> Option<u16> ![] {
    if value.length != 2 { return None; }
    return Some(u16 { bits= integer_bits(value, false) });
}
public flow write_u16_be(value: u16) -> bytes ![] {
    return integer_bytes(value.bits, 2, false);
}

public flow read_i16_le(value: bytes) -> Option<i16> ![] {
    if value.length != 2 { return None; }
    return Some(i16 { bits= integer_bits(value, true) });
}
public flow write_i16_le(value: i16) -> bytes ![] {
    return integer_bytes(value.bits, 2, true);
}

public flow read_i16_be(value: bytes) -> Option<i16> ![] {
    if value.length != 2 { return None; }
    return Some(i16 { bits= integer_bits(value, false) });
}
public flow write_i16_be(value: i16) -> bytes ![] {
    return integer_bytes(value.bits, 2, false);
}

public flow read_u32_le(value: bytes) -> Option<u32> ![] {
    if value.length != 4 { return None; }
    return Some(u32 { bits= integer_bits(value, true) });
}
public flow write_u32_le(value: u32) -> bytes ![] {
    return integer_bytes(value.bits, 4, true);
}

public flow read_u32_be(value: bytes) -> Option<u32> ![] {
    if value.length != 4 { return None; }
    return Some(u32 { bits= integer_bits(value, false) });
}
public flow write_u32_be(value: u32) -> bytes ![] {
    return integer_bytes(value.bits, 4, false);
}

public flow read_i32_le(value: bytes) -> Option<i32> ![] {
    if value.length != 4 { return None; }
    return Some(i32 { bits= integer_bits(value, true) });
}
public flow write_i32_le(value: i32) -> bytes ![] {
    return integer_bytes(value.bits, 4, true);
}

public flow read_i32_be(value: bytes) -> Option<i32> ![] {
    if value.length != 4 { return None; }
    return Some(i32 { bits= integer_bits(value, false) });
}
public flow write_i32_be(value: i32) -> bytes ![] {
    return integer_bytes(value.bits, 4, false);
}

public flow read_u64_le(value: bytes) -> Option<u64> ![] {
    if value.length != 8 { return None; }
    return Some(u64 { bits= integer_bits(value, true) });
}
public flow write_u64_le(value: u64) -> bytes ![] {
    return integer_bytes(value.bits, 8, true);
}

public flow read_u64_be(value: bytes) -> Option<u64> ![] {
    if value.length != 8 { return None; }
    return Some(u64 { bits= integer_bits(value, false) });
}
public flow write_u64_be(value: u64) -> bytes ![] {
    return integer_bytes(value.bits, 8, false);
}

public flow read_i64_le(value: bytes) -> Option<i64> ![] {
    if value.length != 8 { return None; }
    return Some(i64 { bits= integer_bits(value, true) });
}
public flow write_i64_le(value: i64) -> bytes ![] {
    return integer_bytes(value.bits, 8, true);
}

public flow read_i64_be(value: bytes) -> Option<i64> ![] {
    if value.length != 8 { return None; }
    return Some(i64 { bits= integer_bits(value, false) });
}
public flow write_i64_be(value: i64) -> bytes ![] {
    return integer_bytes(value.bits, 8, false);
}

public flow read_u128_le(value: bytes) -> Option<u128> ![] {
    if value.length != 16 { return None; }
    return Some(u128 { bits= integer_bits(value, true) });
}
public flow write_u128_le(value: u128) -> bytes ![] {
    return integer_bytes(value.bits, 16, true);
}

public flow read_u128_be(value: bytes) -> Option<u128> ![] {
    if value.length != 16 { return None; }
    return Some(u128 { bits= integer_bits(value, false) });
}
public flow write_u128_be(value: u128) -> bytes ![] {
    return integer_bytes(value.bits, 16, false);
}

public flow read_i128_le(value: bytes) -> Option<i128> ![] {
    if value.length != 16 { return None; }
    return Some(i128 { bits= integer_bits(value, true) });
}
public flow write_i128_le(value: i128) -> bytes ![] {
    return integer_bytes(value.bits, 16, true);
}

public flow read_i128_be(value: bytes) -> Option<i128> ![] {
    if value.length != 16 { return None; }
    return Some(i128 { bits= integer_bits(value, false) });
}
public flow write_i128_be(value: i128) -> bytes ![] {
    return integer_bytes(value.bits, 16, false);
}
