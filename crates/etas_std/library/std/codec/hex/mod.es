module std.codec.hex;

public enum DecodeError { InvalidInput }

flow digit(value: u128) -> char ![] {
    let code = if value < 10 { value + 48 } else { value + 87 };
    return char { bits= code };
}

public flow encode(value: bytes) -> string ![] {
    if value.length > usize::maximum() / 2 { abort("hex length overflow"); }
    var output: Array<char> = [];
    for byte in value {
        output = output.push(digit(byte.bits / 16)).push(digit(byte.bits % 16));
    }
    return string { scalars= output };
}

public flow decode(text: string) -> Result<bytes, DecodeError> ![] {
    if text.length % 2 != 0 { return Err(DecodeError::InvalidInput); }
    var output: Array<u8> = [];
    var high: u128 = 0;
    var first = true;
    for byte in text.utf8 {
        let code = byte.bits;
        let value = if code >= 48 && code <= 57 { code - 48 }
            else if code >= 65 && code <= 70 { code - 55 }
            else if code >= 97 && code <= 102 { code - 87 }
            else { return Err(DecodeError::InvalidInput); };
        if first {
            high = value * 16;
        } else {
            output = output.push(u8 { bits= high + value });
        }
        first = !first;
    }
    return Ok(bytes { data= output });
}
