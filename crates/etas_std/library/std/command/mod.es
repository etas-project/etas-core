module std.command;

public import std.host.command.{Command, CommandEvent, CommandHandle, CommandResult, ExitStatus, PtyError, PtyEvent, PtyHandle, PtySize, reconnect, reconnect_pty, run, start, start_pty};
public import std.host.sandbox.{SandboxProfile, DefaultCommandSandbox};

// Review one immutable list of foreground commands for the current task scope.
public flow review(commands: Array<Command>) -> bool ![std.effects.Approval] {
    return perform std.effects.Approval::review_commands(commands);
}
