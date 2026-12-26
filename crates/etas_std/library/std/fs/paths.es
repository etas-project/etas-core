module std.fs;

public flow join<R ~ Region>(base: WorkspacePath<R>, relative: string) -> Result<WorkspacePath<R>, IOError> ![] {
    let suffix = match path<R>(relative) {
        Ok(value) => value,
        Err(error) => { return Err(error); },
    };
    if suffix.relative == "." { return Ok(base); }
    if base.relative == "." { return Ok(suffix); }
    return Ok(WorkspacePath { relative= base.relative + "/" + suffix.relative });
}

public flow parent<R ~ Region>(path: WorkspacePath<R>) -> Option<WorkspacePath<R>> ![] {
    if path.relative == "." { return None; }
    return match std.text.rsplit_once(path.relative, "/") {
        None => Some(root<R>()),
        Some((prefix, _)) => Some(WorkspacePath { relative= prefix }),
    };
}

public flow file_name<R ~ Region>(path: WorkspacePath<R>) -> Option<string> ![] {
    if path.relative == "." { return None; }
    return match std.text.rsplit_once(path.relative, "/") {
        None => Some(path.relative),
        Some((_, name)) => Some(name),
    };
}

public flow extension<R ~ Region>(path: WorkspacePath<R>) -> Option<string> ![] {
    let name = match file_name(path) {
        None => { return None; },
        Some(value) => value,
    };
    return match std.text.rsplit_once(name, ".") {
        None => None,
        Some((stem, suffix)) => if stem == "" || suffix == "" { None } else { Some(suffix) },
    };
}

public flow components<R ~ Region>(path: WorkspacePath<R>) -> Array<string> ![] {
    if path.relative == "." { return []; }
    return std.text.split(path.relative, "/");
}
