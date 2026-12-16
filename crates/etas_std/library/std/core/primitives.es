module std.core;

// bool, bytes, char, string, unit, never and the numeric scalars are language
// primitives. The standard library does not redeclare them as opaque types.

// The target scalar representation is provided by the language. Width is
// derived by the usize method from that representation.

impl usize {
    public flow width() -> usize ![] {
        var remaining = usize::maximum();
        var width: usize = 0;
        while remaining != 0 {
            width = width + 1;
            remaining = remaining / 2;
        }
        return width;
    }

    public flow maximum() -> usize ![] {
        return usize { bits= 340282366920938463463374607431768211455 };
    }
}
