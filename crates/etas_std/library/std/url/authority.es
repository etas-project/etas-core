module std.url;

flow valid_scheme(text: string) -> bool ![] {
    if text.length == 0 || !alpha(text.utf8.get(0).unwrap()) { return false; }
    for b in text.utf8 {
        if !alpha(b) && !digit(b) && b != 43 && b != 45 && b != 46 { return false; }
    }
    return true;
}

flow valid_ipv4(text: string) -> bool ![] {
    let parts = std.text.split(text, ".");
    if parts.length != 4 { return false; }
    for part in parts {
        if part.length == 0 || part.length > 3 || (part.length > 1 && part.utf8.get(0) == Some(48)) { return false; }
        for b in part.utf8 { if !digit(b) { return false; } }
        if std.text.parse_u8(part).is_err() { return false; }
    }
    return true;
}

flow ipv6_width(text: string, allow_tail: bool) -> usize ![] {
    if text == "" { return 0; }
    let groups = std.text.split(text, ":");
    var width: usize = 0;
    for group in groups {
        width = width + 1;
        if allow_tail && width == groups.length && std.text.contains(group, ".") {
            return if valid_ipv4(group) { width + 1 } else { 9 };
        }
        if group.length == 0 || group.length > 4 { return 9; }
        for b in group.utf8 { if hex(b).is_none() { return 9; } }
    }
    return width;
}

flow valid_literal(text: string) -> bool ![] {
    if std.text.starts_with(text, "v") || std.text.starts_with(text, "V") {
        let (version, address) = match std.text.split_once(suffix(text, 1), ".") {
            Some(parts) => parts, None => { return false; },
        };
        if version.length == 0 || address.length == 0 { return false; }
        for b in version.utf8 { if hex(b).is_none() { return false; } }
        for b in address.utf8 { if !unreserved(b) && !subdelimiter(b) && b != 58 { return false; } }
        return true;
    }
    return match std.text.split_once(text, "::") {
        Some((left, right)) => ipv6_width(left, false) + ipv6_width(right, true) < 8,
        None => ipv6_width(text, true) == 8,
    };
}

flow authority_error(text: string) -> Option<UrlError> ![] {
    let host_port = match std.text.split_once(text, "@") {
        Some((info, tail)) => {
            for b in info.utf8 {
                if !unreserved(b) && !subdelimiter(b) && b != 37 && b != 58 { return Some(UrlError::InvalidSyntax); }
            }
            tail
        },
        None => text,
    };
    var port: Option<string> = None;
    if std.text.starts_with(host_port, "[") {
        let (address, rest) = match std.text.split_once(suffix(host_port, 1), "]") {
            Some(parts) => parts, None => { return Some(UrlError::InvalidSyntax); },
        };
        if !valid_literal(address) { return Some(UrlError::InvalidSyntax); }
        if rest != "" {
            if !std.text.starts_with(rest, ":") { return Some(UrlError::InvalidSyntax); }
            port = Some(suffix(rest, 1));
        }
    } else {
        let (host, tail) = separate(host_port, ":");
        for b in host.utf8 {
            if !unreserved(b) && !subdelimiter(b) && b != 37 { return Some(UrlError::InvalidSyntax); }
        }
        if host == "" && host_port != text { return Some(UrlError::InvalidSyntax); }
        port = tail;
    }
    match port {
        Some(value) => {
            if value == "" { return Some(UrlError::InvalidPort); }
            for b in value.utf8 { if !digit(b) { return Some(UrlError::InvalidPort); } }
            if std.text.parse_u16(value).is_err() { return Some(UrlError::InvalidPort); }
        },
        None => {},
    };
    return None;
}
