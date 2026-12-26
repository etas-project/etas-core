module std.codec.base64;

public enum DecodeError { InvalidInput }

public flow encode(value: bytes) -> string ![] { return encode_bytes(value, false); }
public flow encode_url(value: bytes) -> string ![] { return encode_bytes(value, true); }
public flow decode(text: string) -> Result<bytes, DecodeError> ![] { return decode_text(text, false); }
public flow decode_url(text: string) -> Result<bytes, DecodeError> ![] { return decode_text(text, true); }

flow digit(value: u128, url: bool) -> char ![] {
    if value < 26 { return char { bits= value + 65 }; }
    if value < 52 { return char { bits= value + 71 }; }
    if value < 62 { return char { bits= value - 4 }; }
    if value == 62 { return if url { '-' } else { '+' }; }
    return if url { '_' } else { '/' };
}

// The accumulator holds only the remaining low bits. Its scale is 2^bit_count.
flow encode_bytes(value: bytes, url: bool) -> string ![] {
    let tail: usize = if value.length % 3 == 0 { 0 } else if url { value.length % 3 + 1 } else { 4 };
    if value.length / 3 > (usize::maximum() - tail) / 4 { abort("base64 length overflow"); }
    var output: Array<char> = [];
    var bits: u128 = 0;
    var scale: u128 = 1;
    for byte in value {
        bits = bits * 256 + byte.bits;
        scale = scale * 256;
        while scale >= 64 {
            scale = scale / 64;
            output = output.push(digit(bits / scale, url));
            bits = bits % scale;
        }
    }
    if scale != 1 { output = output.push(digit(bits * (64 / scale), url)); }
    if !url {
        while output.length % 4 != 0 { output = output.push('='); }
    }
    return string { scalars= output };
}

flow decode_text(text: string, url: bool) -> Result<bytes, DecodeError> ![] {
    if !url && text.length % 4 != 0 { return Err(DecodeError::InvalidInput); }
    var output: Array<u8> = [];
    var bits: u128 = 0;
    var scale: u128 = 1;
    var padding: usize = 0;
    for byte in text.utf8 {
        let code = byte.bits;
        if code == 61 && !url && padding < 2 {
            padding = padding + 1;
            continue;
        }
        if padding != 0 { return Err(DecodeError::InvalidInput); }
        let value = if code >= 65 && code <= 90 { code - 65 }
            else if code >= 97 && code <= 122 { code - 71 }
            else if code >= 48 && code <= 57 { code + 4 }
            else if (url && code == 45) || (!url && code == 43) { 62 }
            else if (url && code == 95) || (!url && code == 47) { 63 }
            else { return Err(DecodeError::InvalidInput); };
        bits = bits * 64 + value;
        scale = scale * 64;
        if scale >= 256 {
            scale = scale / 256;
            output = output.push(u8 { bits= bits / scale });
            bits = bits % scale;
        }
    }
    // Six leftover bits mean a single trailing digit. Other unused bits must all be zero.
    if scale == 64 || bits != 0 { return Err(DecodeError::InvalidInput); }
    return Ok(bytes { data= output });
}
