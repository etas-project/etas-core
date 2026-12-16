module std.crypto;

// Source tree hashing and derive-key hashing for existing storage fingerprints.
// Compression, schedule, tree policy and byte encoding are all Etas code.
public type Blake3 = {};

let BLAKE3_IV: Array<u128> = [
    1779033703, 3144134277, 1013904242, 2773480762,
    1359893119, 2600822924, 528734635, 1541459225,
];

alias Blake3Words = (
    u128, u128, u128, u128, u128, u128, u128, u128,
    u128, u128, u128, u128, u128, u128, u128, u128
);

impl Blake3 {
    flow mix(a: u128, b: u128, c: u128, d: u128, x: u128, y: u128) -> (u128, u128, u128, u128) ![] {
        let a1 = (a + b + x) % 4294967296;
        let t16 = d ^ a1;
        let d1 = t16 / 65536 + (t16 % 65536) * 65536;
        let c1 = (c + d1) % 4294967296;
        let t12 = b ^ c1;
        let b1 = t12 / 4096 + (t12 % 4096) * 1048576;
        let a2 = (a1 + b1 + y) % 4294967296;
        let t8 = d1 ^ a2;
        let d2 = t8 / 256 + (t8 % 256) * 16777216;
        let c2 = (c1 + d2) % 4294967296;
        let t7 = b1 ^ c2;
        let b2 = t7 / 128 + (t7 % 128) * 33554432;
        return (a2, b2, c2, d2);
    }

    flow round(state: Blake3Words, message: Blake3Words) -> Blake3Words ![] {
        let (v0, v1, v2, v3, v4, v5, v6, v7, v8, v9, v10, v11, v12, v13, v14, v15) = state;
        let (m0, m1, m2, m3, m4, m5, m6, m7, m8, m9, m10, m11, m12, m13, m14, m15) = message;
        let (c0, c4, c8, c12) = Blake3::mix(v0, v4, v8, v12, m0, m1);
        let (c1, c5, c9, c13) = Blake3::mix(v1, v5, v9, v13, m2, m3);
        let (c2, c6, c10, c14) = Blake3::mix(v2, v6, v10, v14, m4, m5);
        let (c3, c7, c11, c15) = Blake3::mix(v3, v7, v11, v15, m6, m7);
        let (d0, d5, d10, d15) = Blake3::mix(c0, c5, c10, c15, m8, m9);
        let (d1, d6, d11, d12) = Blake3::mix(c1, c6, c11, c12, m10, m11);
        let (d2, d7, d8, d13) = Blake3::mix(c2, c7, c8, c13, m12, m13);
        let (d3, d4, d9, d14) = Blake3::mix(c3, c4, c9, c14, m14, m15);
        return (d0, d1, d2, d3, d4, d5, d6, d7, d8, d9, d10, d11, d12, d13, d14, d15);
    }

    flow permute(message: Blake3Words) -> Blake3Words ![] {
        let (m0, m1, m2, m3, m4, m5, m6, m7, m8, m9, m10, m11, m12, m13, m14, m15) = message;
        return (m2, m6, m3, m10, m7, m0, m4, m13, m1, m11, m12, m5, m9, m14, m15, m8);
    }

    flow compress(chaining: Array<u128>, block: Array<u128>, counter: u128, length: u128, flags: u128) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        var state: Blake3Words = (
            chaining[0], chaining[1], chaining[2], chaining[3],
            chaining[4], chaining[5], chaining[6], chaining[7],
            1779033703, 3144134277, 1013904242, 2773480762,
            counter % 4294967296, counter / 4294967296, length, flags
        );
        var message: Blake3Words = (
            block[0], block[1], block[2], block[3],
            block[4], block[5], block[6], block[7],
            block[8], block[9], block[10], block[11],
            block[12], block[13], block[14], block[15]
        );
        var remaining: usize = 7;
        while remaining > 1 {
            state = Blake3::round(state, message);
            message = Blake3::permute(message);
            remaining = remaining - 1;
        }
        let (v0, v1, v2, v3, v4, v5, v6, v7, v8, v9, v10, v11, v12, v13, v14, v15) = Blake3::round(state, message);
        return [v0 ^ v8, v1 ^ v9, v2 ^ v10, v3 ^ v11, v4 ^ v12, v5 ^ v13, v6 ^ v14, v7 ^ v15];
    }

    flow word(input: bytes, offset: usize) -> u128 ![Error<std.runtime.error.IndexError>] {
        return input[offset].bits
            + input[offset + 1].bits * 256
            + input[offset + 2].bits * 65536
            + input[offset + 3].bits * 16777216;
    }

    flow full_block(input: bytes, offset: usize) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        return [
            Blake3::word(input, offset), Blake3::word(input, offset + 4),
            Blake3::word(input, offset + 8), Blake3::word(input, offset + 12),
            Blake3::word(input, offset + 16), Blake3::word(input, offset + 20),
            Blake3::word(input, offset + 24), Blake3::word(input, offset + 28),
            Blake3::word(input, offset + 32), Blake3::word(input, offset + 36),
            Blake3::word(input, offset + 40), Blake3::word(input, offset + 44),
            Blake3::word(input, offset + 48), Blake3::word(input, offset + 52),
            Blake3::word(input, offset + 56), Blake3::word(input, offset + 60),
        ];
    }

    flow block(input: bytes, offset: usize, length: usize) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        var words: Array<u128> = [];
        var index = offset;
        let end = offset + length;
        while end - index >= 4 {
            words = words.push(Blake3::word(input, index));
            index = index + 4;
        }
        if index < end {
            var word = input[index].bits;
            if end - index > 1 { word = word + input[index + 1].bits * 256; }
            if end - index > 2 { word = word + input[index + 2].bits * 65536; }
            words = words.push(word);
        }
        while words.length < 16 { words = words.push(0); }
        return words;
    }

    flow full_blocks(input: bytes, offset: usize, count: usize, counter: u128, key: Array<u128>, flags: u128, end_flags: u128) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        var chaining = key;
        var i: usize = 0;
        while i < count {
            let words = Blake3::full_block(input, offset + i * 64);
            let block_flags = flags + if i == 0 { 1 } else { 0 };
            let last: u128 = if i + 1 == count { 1 } else { 0 };
            chaining = Blake3::compress(chaining, words, counter, 64, block_flags + last * end_flags);
            i = i + 1;
        }
        return chaining;
    }

    flow chunk(input: bytes, offset: usize, length: usize, counter: u128, key: Array<u128>, flags: u128, root: u128) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        let count = length / 64;
        if length > 0 && length % 64 == 0 {
            return Blake3::full_blocks(input, offset, count, counter, key, flags, 2 + root);
        }
        let chaining = Blake3::full_blocks(input, offset, count, counter, key, flags, 0);
        let consumed = count * 64;
        let last = length - consumed;
        let words = Blake3::block(input, offset + consumed, last);
        let start: u128 = if count == 0 { 1 } else { 0 };
        return Blake3::compress(chaining, words, counter, last.bits, flags + start + 2 + root);
    }

    // Split at the largest power-of-two subtree strictly smaller than the input.
    // Only the final compression receives ROOT, including a single-chunk root.
    flow subtree(input: bytes, offset: usize, length: usize, counter: u128, key: Array<u128>, flags: u128, root: u128) -> Array<u128> ![Error<std.runtime.error.IndexError>] {
        if length == 1024 {
            return Blake3::full_blocks(input, offset, 16, counter, key, flags, 2 + root);
        }
        if length < 1024 {
            return Blake3::chunk(input, offset, length, counter, key, flags, root);
        }
        var left_length: usize = 1024;
        let half = (length - 1) / 2;
        while left_length <= half { left_length = left_length + left_length; }
        let left = Blake3::subtree(input, offset, left_length, counter, key, flags, 0);
        let right_counter = counter + (left_length / 1024).bits;
        let right = Blake3::subtree(input, offset + left_length, length - left_length, right_counter, key, flags, 0);
        return Blake3::compress(key, left + right, 0, 64, flags + 4 + root);
    }

    flow encode_words(chaining: Array<u128>) -> bytes ![Error<std.runtime.error.IndexError>] {
        var bytes_out: Array<u8> = [];
        var i: usize = 0;
        while i < 8 {
            let word = chaining[i];
            bytes_out = bytes_out + [
                u8 { bits= word % 256 }, u8 { bits= (word / 256) % 256 },
                u8 { bits= (word / 65536) % 256 }, u8 { bits= word / 16777216 },
            ];
            i = i + 1;
        }
        return bytes { data= bytes_out };
    }

    flow hash_internal(input: bytes, key: Array<u128>, flags: u128) -> bytes ![Error<std.runtime.error.IndexError>] {
        let chaining = Blake3::subtree(input, 0, input.length, 0, key, flags, 8);
        return Blake3::encode_words(chaining);
    }

    public flow hash(input: bytes) -> Digest ![] {
        return Blake3::hash_internal(input, BLAKE3_IV, 0)?.unwrap();
    }

    public flow derive_key(context: string, input: bytes) -> Digest ![] {
        let context_key = Blake3::hash_internal(context.utf8, BLAKE3_IV, 32)?.unwrap();
        let words = Blake3::block(context_key, 0, 32)?.unwrap();
        var key: Array<u128> = [];
        var index: usize = 0;
        while index < 8 {
            key = key.push(words.get(index).unwrap());
            index = index + 1;
        }
        return Blake3::hash_internal(input, key, 64)?.unwrap();
    }
}
