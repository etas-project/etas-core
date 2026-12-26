module std.test;

import std.collections.Eq;

public type TestFailure = { message: string };

public flow fail(message: string) -> never ![Error<TestFailure>] {
    return perform Error<TestFailure>::raise(TestFailure { message= message });
}

public flow assert_true(condition: bool) -> unit ![Error<TestFailure>] {
    if !condition { fail("assert_true failed"); }
}

public flow assert_eq<T ~ Eq>(actual: T, expected: T) -> unit ![Error<TestFailure>] {
    if actual != expected { fail("assert_eq failed"); }
}
