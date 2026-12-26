module std.env;

public type Platform = { os: string, arch: string };

public flow get(name: string) -> Option<string> ![Error<IOError>] {
    if name.length == 0 { perform Error::raise<IOError>(IOError::InvalidInput); }
    for byte in name.utf8 {
        if byte == 0 || byte == 61 { perform Error::raise<IOError>(IOError::InvalidInput); }
    }
    return perform std.effects.Env::get(name);
}

public flow platform() -> Platform ![Error<IOError>] {
    return perform std.effects.Env::platform();
}
