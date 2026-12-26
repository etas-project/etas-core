module std.log;

public enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

public flow emit(level: Level, message: string, fields: Map<string, string> = Map::new()) -> unit ![Error<IOError>] {
    perform std.effects.Log::emit(level, message, fields);
}
