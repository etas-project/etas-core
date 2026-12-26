module std.agent.message;

// Agent message support declaration.
public type AgentId = string;

// Agent message support declaration.
public type Message<T> = {
    id: MessageId,
    from: Participant,
    to: Participant,
    role: Role,
    content: T,
    session: Option<std.agent.session.SessionId>,
    provenance: Provenance,
    created_at: std.runtime.time.Time,
};

// Agent message support declaration.
public type MessageId = string;

// Agent message support declaration.
public type Participant = string;

// Agent message support declaration.
public type Provenance = { trace_id: Option<TraceId>, source: Option<string> };

// Agent message support declaration.
public enum Role {
    System,
    User,
    Assistant,
    Tool,
}

// Agent message support declaration.
public type TraceId = string;

impl Message<Source> {
    public flow cast<Target>(self) -> Option<Message<Target>> ![] {
        return match PayloadRepresentation::convert<Source, Target>(self.content) {
            None => None,
            Some(value) => Some(Message {
                content= value,
                id= self.id,
                from= self.from,
                to= self.to,
                role= self.role,
                session= self.session,
                created_at= self.created_at,
                provenance= self.provenance,
            }),
        };
    }
}

impl Message<T> {
    public flow new(content: T) -> Message<T> ![] {
        let context = MessageContext::capture();
        let message = Message {
            content= content,
            id= MessageId("msg-" + std.text.from_u64(context.sequence)),
            from= Participant(""),
            to= Participant(""),
            role= Role::User,
            session= context.session,
            created_at= context.created_at,
            provenance= Provenance { trace_id= context.trace, source= Some("Message.new") },
        };
        context.record(message);
        return message;
    }

    public flow with_session(self, id: std.agent.session.SessionId) -> Message<T> ![] {
        var attached = self;
        attached.session = Some(id);
        return attached;
    }
}
