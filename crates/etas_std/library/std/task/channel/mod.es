module std.task.channel;

import std.collections.BoundedDeque;

public enum ChannelError { InvalidCapacity }
public enum SendError<T> { Closed(T) }
public enum TrySendError<T> { Full(T), Closed(T) }
public enum ReceiveError { Busy }
public enum TryReceiveError { Empty, Closed, Busy }

// A Handler can route an operation to an endpoint or supply its result.
// The requesting task executes Use after the Handler has resumed it.
public enum Decision<Request, Reply> { Use(Request), Ready(Reply) }

public type Channel = {};
public type Sender<T> = { private owner: std.task.Scheduler, private id: u64 };
public type Receiver<T> = { private owner: std.task.Scheduler, private id: u64 };
type State<T> = { queue: BoundedDeque<T>, closed: bool };
type Cell = {};

// The Handler supplies the owning scheduler. The caller executes each operation
// after resumption so waiting never blocks the task that owns the Handler.
public effect ChannelOps {
    action owner() -> std.task.Scheduler;
    action<T> send(endpoint: Sender<T>, value: T) -> Decision<(Sender<T>, T), Result<unit, SendError<T>>>;
    action<T> try_send(endpoint: Sender<T>, value: T) -> Decision<(Sender<T>, T), Result<unit, TrySendError<T>>>;
    action<T> recv(endpoint: Receiver<T>) -> Decision<Receiver<T>, Result<Option<T>, ReceiveError>>;
    action<T> try_recv(endpoint: Receiver<T>) -> Decision<Receiver<T>, Result<T, TryReceiveError>>;
    action<T> close(endpoint: Sender<T>) -> Decision<Sender<T>, unit>;
}

impl Channel {
    public flow handlers(owner: std.task.Scheduler) -> ![ChannelOps => []] ![] {
        return handler {
            ChannelOps::owner() => { resume owner; }
            ChannelOps::send(endpoint, value) => { resume Decision::Use((endpoint, value)); }
            ChannelOps::try_send(endpoint, value) => { resume Decision::Use((endpoint, value)); }
            ChannelOps::recv(endpoint) => { resume Decision::Use(endpoint); }
            ChannelOps::try_recv(endpoint) => { resume Decision::Use(endpoint); }
            ChannelOps::close(endpoint) => { resume Decision::Use(endpoint); }
        };
    }

    public flow bounded<T>(capacity: usize) -> Result<(Sender<T>, Receiver<T>), ChannelError> ![ChannelOps::owner] {
        if capacity == 0 { return Err(ChannelError::InvalidCapacity); }
        let owner = perform ChannelOps::owner();
        let queue: BoundedDeque<T> = BoundedDeque::new(capacity)?.unwrap();
        let id = Cell::create(owner, State { queue= queue, closed= false }, capacity);
        return Ok((Sender { owner= owner, id= id }, Receiver { owner= owner, id= id }));
    }
}

impl Cell {
    @std.role("std.task.channel.Cell.create")
    flow create<S>(owner: std.task.Scheduler, initial: S, capacity: usize) -> u64 ![];
    @std.role("std.task.channel.Cell.load")
    flow load<S>(owner: std.task.Scheduler, id: u64) -> (u64, S, bool) ![];
    @std.role("std.task.channel.Cell.commit")
    flow commit<S>(owner: std.task.Scheduler, id: u64, version: u64, value: S, length: usize, closed: bool, receive: bool) -> bool ![];
    @std.role("std.task.channel.Cell.wait")
    flow wait(owner: std.task.Scheduler, id: u64, version: u64, receive: bool) -> bool ![];
}

impl Sender<T> {
    public flow send(self, value: T) -> Result<unit, SendError<T>> ![ChannelOps::send] {
        let decision: Decision<(Sender<T>, T), Result<unit, SendError<T>>> = perform ChannelOps::send(self, value);
        return match decision {
            Decision::Ready(reply) => reply,
            Decision::Use(request) => { let (endpoint, outgoing) = request; endpoint.send_local(outgoing) },
        };
    }

    flow send_local(self, value: T) -> Result<unit, SendError<T>> ![] {
        while true {
            let (version, state, _) = Cell::load<State<T>>(self.owner, self.id);
            if state.closed { return Err(SendError::Closed(value)); }
            if state.queue.is_full() {
                Cell::wait(self.owner, self.id, version, false);
            } else {
                let (queue, _) = state.queue.push_back(value)?.unwrap();
                if Cell::commit(self.owner, self.id, version, state { queue= queue }, queue.len(), false, false) { return Ok(()); }
            }
        }
    }

    public flow try_send(self, value: T) -> Result<unit, TrySendError<T>> ![ChannelOps::try_send] {
        let decision: Decision<(Sender<T>, T), Result<unit, TrySendError<T>>> = perform ChannelOps::try_send(self, value);
        return match decision {
            Decision::Ready(reply) => reply,
            Decision::Use(request) => { let (endpoint, outgoing) = request; endpoint.try_send_local(outgoing) },
        };
    }

    flow try_send_local(self, value: T) -> Result<unit, TrySendError<T>> ![] {
        while true {
            let (version, state, _) = Cell::load<State<T>>(self.owner, self.id);
            if state.closed { return Err(TrySendError::Closed(value)); }
            if state.queue.is_full() { return Err(TrySendError::Full(value)); }
            let (queue, _) = state.queue.push_back(value)?.unwrap();
            if Cell::commit(self.owner, self.id, version, state { queue= queue }, queue.len(), false, false) { return Ok(()); }
        }
    }

    public flow close(self) -> unit ![ChannelOps::close] {
        let decision: Decision<Sender<T>, unit> = perform ChannelOps::close(self);
        return match decision {
            Decision::Ready(reply) => reply,
            Decision::Use(endpoint) => endpoint.close_local(),
        };
    }

    flow close_local(self) -> unit ![] {
        while true {
            let (version, state, _) = Cell::load<State<T>>(self.owner, self.id);
            if state.closed { return (); }
            if Cell::commit(self.owner, self.id, version, state { closed= true }, state.queue.len(), true, false) { return (); }
        }
    }
}

impl Receiver<T> {
    public flow recv(self) -> Result<Option<T>, ReceiveError> ![ChannelOps::recv] {
        let decision: Decision<Receiver<T>, Result<Option<T>, ReceiveError>> = perform ChannelOps::recv(self);
        return match decision {
            Decision::Ready(reply) => reply,
            Decision::Use(endpoint) => endpoint.recv_local(),
        };
    }

    flow recv_local(self) -> Result<Option<T>, ReceiveError> ![] {
        while true {
            let (version, state, busy) = Cell::load<State<T>>(self.owner, self.id);
            if busy { return Err(ReceiveError::Busy); }
            if state.queue.is_empty() {
                if state.closed { return Ok(None); }
                if !Cell::wait(self.owner, self.id, version, true) { return Err(ReceiveError::Busy); }
            } else {
                let (queue, value) = state.queue.pop_front();
                if Cell::commit(self.owner, self.id, version, state { queue= queue }, queue.len(), state.closed, true) { return Ok(value); }
            }
        }
    }

    public flow try_recv(self) -> Result<T, TryReceiveError> ![ChannelOps::try_recv] {
        let decision: Decision<Receiver<T>, Result<T, TryReceiveError>> = perform ChannelOps::try_recv(self);
        return match decision {
            Decision::Ready(reply) => reply,
            Decision::Use(endpoint) => endpoint.try_recv_local(),
        };
    }

    flow try_recv_local(self) -> Result<T, TryReceiveError> ![] {
        while true {
            let (version, state, busy) = Cell::load<State<T>>(self.owner, self.id);
            if busy { return Err(TryReceiveError::Busy); }
            if state.queue.is_empty() {
                if state.closed { return Err(TryReceiveError::Closed); }
                return Err(TryReceiveError::Empty);
            }
            let (queue, value) = state.queue.pop_front();
            if Cell::commit(self.owner, self.id, version, state { queue= queue }, queue.len(), state.closed, true) { return Ok(value.unwrap()); }
        }
    }

    public flow close(self) -> unit ![ChannelOps::close] {
        let sender: Sender<T> = Sender { owner= self.owner, id= self.id };
        return sender.close();
    }
}
