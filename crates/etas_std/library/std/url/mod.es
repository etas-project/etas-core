module std.url;

public enum UrlError { InvalidSyntax, InvalidPort, InvalidEscape, InvalidUtf8, }

// Keep escaped components verbatim. Option distinguishes absence from an
// explicitly empty authority, query or fragment.
public type Url = {
    private scheme: string,
    private authority: Option<string>,
    private path: string,
    private query: Option<string>,
    private fragment: Option<string>,
};

flow suffix(text: string, start: usize) -> string ![] {
    return std.text.get_byte_slice(text, [start, text.length)).unwrap();
}
flow separate(text: string, delimiter: string) -> (string, Option<string>) ![] {
    return match std.text.split_once(text, delimiter) {
        Some((head, tail)) => (head, Some(tail)), None => (text, None),
    };
}

flow reference_parts(text: string) -> Result<Url, UrlError> ![] {
    let bytes_in = text.utf8;
    var i: usize = 0;
    while i < bytes_in.length {
        let b = bytes_in.get(i).unwrap();
        if b == 37 {
            if escape(bytes_in, i).is_none() { return Err(UrlError::InvalidEscape); }
            i = i + 3;
        } else {
            if !unreserved(b) && !subdelimiter(b) && b != 58 && b != 47 && b != 63 &&
                b != 35 && b != 91 && b != 93 && b != 64 {
                return Err(UrlError::InvalidSyntax);
            }
            i = i + 1;
        }
    }
    let (before_fragment, fragment) = separate(text, "#");
    let (hierarchy, query) = separate(before_fragment, "?");
    var scheme = "";
    var path = hierarchy;
    match std.text.split_once(hierarchy, ":") {
        Some((prefix, rest)) => {
            if !std.text.contains(prefix, "/") {
                if !valid_scheme(prefix) { return Err(UrlError::InvalidSyntax); }
                scheme = prefix;
                path = rest;
            }
        },
        None => {},
    };
    var authority: Option<string> = None;
    if std.text.starts_with(path, "//") {
        let (host, rest) = separate(suffix(path, 2), "/");
        match authority_error(host) {
            Some(error) => { return Err(error); }, None => {},
        };
        authority = Some(host);
        path = match rest { Some(tail) => "/" + tail, None => "" };
    }
    for part in [path, query.unwrap_or(""), fragment.unwrap_or("")] {
        if std.text.contains(part, "[") || std.text.contains(part, "]") || std.text.contains(part, "#") {
            return Err(UrlError::InvalidSyntax);
        }
    }
    return Ok(Url { scheme= scheme, authority= authority, path= path, query= query, fragment= fragment });
}

public flow parse(text: string) -> Result<Url, UrlError> ![] {
    return match reference_parts(text) {
        Err(error) => Err(error),
        Ok(value) => if value.scheme == "" { Err(UrlError::InvalidSyntax) } else { Ok(value) },
    };
}

impl Url {
    public flow to_string(self) -> string ![] {
        let authority = match self.authority { Some(value) => "//" + value, None => "" };
        let query = match self.query { Some(value) => "?" + value, None => "" };
        let fragment = match self.fragment { Some(value) => "#" + value, None => "" };
        return self.scheme + ":" + authority + self.path + query + fragment;
    }

    public flow query_pairs(self) -> Result<Array<(string, Option<string>)>, UrlError> ![] {
        var pairs: Array<(string, Option<string>)> = [];
        let query = match self.query { Some(value) => value, None => { return Ok(pairs); } };
        for field in std.text.split(query, "&") {
            let (key, raw) = separate(field, "=");
            let name = match percent_decode(key) { Ok(value) => value, Err(error) => { return Err(error); } };
            var decoded: Option<string> = None;
            if raw.is_some() {
                decoded = match percent_decode(raw.unwrap()) {
                    Ok(value) => Some(value), Err(error) => { return Err(error); },
                };
            }
            pairs = pairs.push((name, decoded));
        }
        return Ok(pairs);
    }

    public flow with_query(self, pairs: Array<(string, Option<string>)>) -> Result<Url, UrlError> ![] {
        var encoded = "";
        var separator = "";
        for (key, value) in pairs {
            encoded = encoded + separator + percent_encode(key);
            if value.is_some() { encoded = encoded + "=" + percent_encode(value.unwrap()); }
            separator = "&";
        }
        var result = self;
        result.query = if pairs.length == 0 { None } else { Some(encoded) };
        return Ok(result);
    }
}

// RFC 3986 §5.2.4 operates on raw segments. In particular %2E is not a dot.
flow remove_dots(path: string) -> string ![] {
    var input = path;
    var output = "";
    while input != "" {
        if std.text.starts_with(input, "../") { input = suffix(input, 3); }
        else if std.text.starts_with(input, "./") { input = suffix(input, 2); }
        else if std.text.starts_with(input, "/./") { input = suffix(input, 2); }
        else if input == "/." { input = "/"; }
        else if std.text.starts_with(input, "/../") || input == "/.." {
            input = if input == "/.." { "/" } else { suffix(input, 3) };
            output = match std.text.rsplit_once(output, "/") { Some((head, _)) => head, None => "" };
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let leading = std.text.starts_with(input, "/");
            let rest = if leading { suffix(input, 1) } else { input };
            let (segment, tail) = separate(rest, "/");
            if leading { output = output + "/"; }
            output = output + segment;
            input = match tail { Some(value) => "/" + value, None => "" };
        }
    }
    return output;
}

public flow resolve(base: Url, reference: string) -> Result<Url, UrlError> ![] {
    var result = match reference_parts(reference) {
        Ok(value) => value, Err(error) => { return Err(error); },
    };
    if result.scheme == "" {
        result.scheme = base.scheme;
        if result.authority.is_none() {
            result.authority = base.authority;
            if result.path == "" {
                result.path = base.path;
                if result.query.is_none() { result.query = base.query; }
                return Ok(result);
            }
            if !std.text.starts_with(result.path, "/") {
                let directory = match std.text.rsplit_once(base.path, "/") {
                    Some((prefix, _)) => prefix + "/",
                    None => if base.authority.is_some() && base.path == "" { "/" } else { "" },
                };
                result.path = directory + result.path;
            }
        }
    }
    result.path = remove_dots(result.path);
    return Ok(result);
}

public flow join(base: Url, segment: string) -> Result<Url, UrlError> ![] {
    if segment == "" || segment == "." || segment == ".." { return Err(UrlError::InvalidSyntax); }
    var result = base;
    let slash = if std.text.ends_with(base.path, "/") { "" } else { "/" };
    result.path = base.path + slash + percent_encode(segment);
    result.query = None;
    result.fragment = None;
    return Ok(result);
}
