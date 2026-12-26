# Local changes to cyper 0.9.0

The library sources, build script, normalized manifest, README and reqwest license come from the crates.io package for [compio-rs/cyper](https://github.com/compio-rs/cyper/tree/d92be2a26ed2df956f05c24423b2131c02aa9e9c/cyper). The MIT license comes from the root of that commit. The example and integration test targets and their manifest entries are omitted.

The workspace selects this copy through Cargo's `[patch.crates-io]`. The upstream resolver only returns IP addresses. With a Windows TUN interface, two connections to the same address can take different routes depending on the local source address. A TCP connection can also complete before the TLS handshake stalls.

- `src/resolve.rs` adds an optional `Resolve::connect_tls` method and forwards it through the existing type-erased resolver. The default returns `None`.
- `src/stream.rs` accepts a successful TLS stream from the resolver, otherwise using the original connector. The resolver receives the configured TLS connector and no HTTP body or headers.

The TUI implements its connection policy in `crates/pku-tui/src/service/network.rs`. Only the campus client opts in. When upgrading, recheck whether upstream supports custom connection establishment and remove this patch if possible.
