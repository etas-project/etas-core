module std.url;

flow digit(b: u8) -> bool ![] { return b >= 48 && b <= 57; }
flow alpha(b: u8) -> bool ![] { return (b >= 65 && b <= 90) || (b >= 97 && b <= 122); }
flow unreserved(b: u8) -> bool ![] {
    return alpha(b) || digit(b) || b == 45 || b == 46 || b == 95 || b == 126;
}
flow subdelimiter(b: u8) -> bool ![] {
    return b == 33 || b == 36 || (b >= 38 && b <= 44) || b == 59 || b == 61;
}
flow hex(b: u8) -> Option<u8> ![] {
    if digit(b) { return Some(b - 48); }
    if b >= 65 && b <= 70 { return Some(b - 55); }
    if b >= 97 && b <= 102 { return Some(b - 87); }
    return None;
}
flow escape(input: bytes, i: usize) -> Option<u8> ![] {
    if i + 2 >= input.length { return None; }
    let high = hex(input.get(i + 1).unwrap());
    let low = hex(input.get(i + 2).unwrap());
    if high.is_none() || low.is_none() { return None; }
    return Some(high.unwrap() * 16 + low.unwrap());
}

public flow percent_encode(text: string) -> string ![] {
    let digits = "0123456789ABCDEF";
    var encoded = "";
    for byte in text.utf8 {
        if unreserved(byte) {
            encoded = encoded + std.text.from_char(char { bits= byte.bits });
        } else {
            let high = std.text.char_get(digits, byte.bits / 16).unwrap();
            let low = std.text.char_get(digits, byte.bits % 16).unwrap();
            encoded = encoded + "%" + std.text.from_char(high) + std.text.from_char(low);
        }
    }
    return encoded;
}

public flow percent_decode(text: string) -> Result<string, UrlError> ![] {
    var decoded: Array<u8> = [];
    let input = text.utf8;
    var i: usize = 0;
    while i < input.length {
        let b = input.get(i).unwrap();
        if b == 37 {
            let value = escape(input, i);
            if value.is_none() { return Err(UrlError::InvalidEscape); }
            decoded = decoded.push(value.unwrap());
            i = i + 3;
        } else {
            decoded = decoded.push(b);
            i = i + 1;
        }
    }
    return match std.codec.text.utf8_decode(std.bytes.from_array(decoded), std.codec.text.Strict) {
        Ok(value) => Ok(value),
        Err(_) => Err(UrlError::InvalidUtf8),
    };
}
