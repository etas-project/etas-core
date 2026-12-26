module std.stream;

public flow chunks<S ~ ByteStream>(stream: S, size: usize, timeout: Option<Timeout> = None) -> Source<bytes, ![Error<StreamError>]> ![Error<SourceError>, Error<StreamError>] {
    if size == 0 { perform Error::raise<SourceError>(SourceError::InvalidChunkSize(size)); }
    let input = CursorOps::own(stream);
    return unfold<S, bytes>(input, (current: S) => {
        return match read(current, size, timeout) {
            StreamRead::Eof => (current, None),
            StreamRead::Data(chunk) => (current, Some(chunk)),
        };
    }, (current: S) => close(current));
}

flow decode_line(raw: bytes) -> string ![Error<SourceError>] {
    return match std.codec.text.utf8_decode(raw, std.codec.text.Strict) {
        Ok(text) => text,
        Err(_) => perform Error::raise<SourceError>(SourceError::InvalidUtf8),
    };
}

// Keep the possible CR of CRLF outside the content bound. Each pull shares
// one deadline and leaves the first byte of the following line untouched.
flow pull_line<S ~ ByteStream>(stream: S, maximum: usize, timeout: Option<Timeout>) -> Option<string> ![Error<StreamError>, Error<SourceError>] {
    let deadline = ReadDeadline::new(timeout);
    var data: Array<u8> = [];
    var pending_cr = false;
    while true {
        let part = read(stream, 1, deadline.remaining());
        deadline.remaining();
        match part {
            StreamRead::Eof => {
                if pending_cr {
                    if data.length == maximum { perform Error::raise<SourceError>(SourceError::LineTooLong); }
                    data = data.push(13);
                }
                if data.length == 0 { return None; }
                return Some(decode_line(std.bytes.from_array(data)));
            },
            StreamRead::Data(chunk) => {
                let byte = chunk.get(0).unwrap();
                if byte == 10 { return Some(decode_line(std.bytes.from_array(data))); }
                if pending_cr {
                    if data.length == maximum { perform Error::raise<SourceError>(SourceError::LineTooLong); }
                    data = data.push(13);
                }
                pending_cr = byte == 13;
                if !pending_cr {
                    if data.length == maximum { perform Error::raise<SourceError>(SourceError::LineTooLong); }
                    data = data.push(byte);
                }
            },
        };
    }
}

public flow lines<S ~ ByteStream>(stream: S, max_line_bytes: usize, timeout: Option<Timeout> = None) -> Source<string, ![Error<StreamError>]> ![Error<SourceError>, Error<StreamError>] {
    if max_line_bytes == 0 { perform Error::raise<SourceError>(SourceError::InvalidLineLimit(max_line_bytes)); }
    let input = CursorOps::own(stream);
    return CursorOps::read_lines(input, (current: S) => pull_line(current, max_line_bytes, timeout), (current: S) => close(current));
}
