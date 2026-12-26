module std.fs;

type WalkState<R ~ Region> = {
    pending: Array<(WorkspacePath<R>, usize)>,
    descend: Option<(WorkspacePath<R>, usize)>,
    entries: usize,
    bytes_left: usize,
};

flow walk_step<R ~ Region>(state: WalkState<R>, depth: usize) -> (WalkState<R>, Option<WorkspacePath<R>>) ![Error<IOError>] {
    var rest = state;
    match state.descend {
        Some((directory, level)) => {
            if level < depth && (level == 0 || stat(directory).is_dir) {
                let children = list_limited(directory, rest.entries, rest.bytes_left);
                // Push in reverse so that buffered siblings follow the entire
                // subtree. Charge the whole page before returning its first item.
                for child in children.reverse() {
                    let length = relative_name(child).length;
                    if rest.entries == 0 || length > rest.bytes_left {
                        perform Error::raise<IOError>(IOError::LimitExceeded);
                    }
                    rest.entries = rest.entries - 1;
                    rest.bytes_left = rest.bytes_left - length;
                    rest.pending = rest.pending.push((child, level + 1));
                }
            }
        },
        None => {},
    };
    let (remaining, item) = rest.pending.pop();
    rest.pending = remaining;
    rest.descend = item;
    return match item {
        None => (rest, None),
        Some((path, level)) => (rest, Some(path)),
    };
}

public flow walk<R ~ Region>(path: WorkspacePath<R>, max_depth: usize, max_entries: usize, max_bytes: usize) -> std.stream.Source<WorkspacePath<R>, ![Error<IOError>]> ![] {
    let initial = WalkState<R> { pending= [], descend= Some((path, 0)), entries= max_entries, bytes_left= max_bytes };
    return std.stream.unfold<WalkState<R>, WorkspacePath<R>>(
        initial,
        (state: WalkState<R>) => walk_step(state, max_depth),
        (state: WalkState<R>) => (),
    );
}
