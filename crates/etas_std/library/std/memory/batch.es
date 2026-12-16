module std.memory;

// The first intent anchors the batch receipt. Members may have different codecs and Stores.
public type MemoryWriteBatch = {
    private key: string,
    private identity: string,
    private intents: Array<string>,
};

impl MemoryWriteBatch {
    public flow new() -> MemoryWriteBatch ![Error<StorageError>] {
        return MemoryWriteBatch {
            key= StorageContext::current().operation_key(),
            identity= "etas.memory.batch.v1",
            intents= [],
        };
    }

    public flow add<K, V>(self, intent: MemoryWriteIntent<K, V>) -> MemoryWriteBatch ![] {
        return MemoryWriteBatch {
            key= self.key,
            identity= self.identity + intent.operation.key + intent.operation.fingerprint,
            intents= self.intents.push(intent.wire),
        };
    }

    public flow operation_ref(self) -> StorageOperationRef ![] {
        var fingerprint = "";
        for byte in std.crypto.Blake3::hash(self.identity.utf8) {
            fingerprint = fingerprint + byte.bits.hex_fixed(2);
        }
        return StorageOperationRef { key= self.key, fingerprint= fingerprint };
    }

    public flow commit(self) -> WriteOutcome<MemoryWriteReceipt<bytes>, MemoryWriteRejection> ![Error<StorageError>] {
        return perform std.effects.Memory::commit_batch(self.operation_ref(), self.intents);
    }
}
