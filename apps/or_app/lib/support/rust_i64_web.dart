/// A Rust `i64` argument in the browser: [BigInt], because a JavaScript number
/// cannot hold 64 bits.
BigInt rustI64(int value) => BigInt.from(value);
