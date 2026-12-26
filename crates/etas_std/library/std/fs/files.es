module std.fs;

flow decode_text(contents: bytes) -> string ![Error<IOError>] {
    return match std.codec.text.utf8_decode(contents, std.codec.text.Strict) {
        Ok(text) => text,
        Err(_) => perform Error::raise<IOError>(IOError::InvalidUtf8),
    };
}

public flow read_text<R ~ Region>(path: WorkspacePath<R>) -> string ![Error<IOError>] {
    return decode_text(read_bytes(path));
}

public flow read_text_limited<R ~ Region>(path: WorkspacePath<R>, max_bytes: usize) -> string ![Error<IOError>] {
    return decode_text(read_bytes_limited(path, max_bytes));
}

public flow write_text<R ~ Region>(path: WorkspacePath<R>, text: string) -> unit ![Error<IOError>] {
    write_bytes(path, std.codec.text.utf8_encode(text));
}

public flow exists<R ~ Region>(path: WorkspacePath<R>) -> bool ![Error<IOError>] {
    return match stat(path)? {
        Ok(_) => true,
        Err(IOError::NotFound) => false,
        Err(error) => perform Error::raise<IOError>(error),
    };
}

public flow copy<R ~ Region>(source: WorkspacePath<R>, destination: WorkspacePath<R>, max_bytes: usize) -> unit ![Error<IOError>] {
    let contents = read_bytes_limited(source, max_bytes);
    atomic_replace(destination, contents);
}
