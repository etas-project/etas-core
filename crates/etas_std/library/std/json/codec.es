module std.json;

public type JsonCodec<T> = {
    write: (T) -> Result<JsonView, JsonFailure> ![],
    read: (JsonView) -> Result<T, JsonFailure> ![],
};

public flow encode<T>(value: T, codec: JsonCodec<T>) -> Result<string, JsonFailure> ![] {
    return match (codec.write)(value) {
        Ok(fragment) => Ok(fragment.text()),
        Err(error) => Err(error),
    };
}

public flow decode<T>(text: string, limits: JsonLimits, codec: JsonCodec<T>) -> Result<T, JsonFailure> ![] {
    return match view(text, limits) {
        Ok(fragment) => (codec.read)(fragment),
        Err(error) => Err(error),
    };
}
