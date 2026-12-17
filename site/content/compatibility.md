---
title: Compatibility
weight: 4
description: How agentica-micro compares with the pinned Agentica C VM release.
---

The loader accepts bytecode from Agentica 0.46.0 or newer, with format 6; older releases are refused.

A program can declare a `host module`. If it calls a function the VM does
not know, loading fails with exit 2 and the function name and arity, such as
`invalid bytecode: unknown builtin: Serial.open/2`. A known C builtin outside
the core profile fails only when called.

The core profile is the one of the pinned release's bytecode spec (§18.5.1) plus `Bytes`, `UInt64` (`UInt64.*`, `Int.to_uint64`, `Int.to_uint64!`, `Int.wrap_uint64`, `Float.to_bits64`, `Float.from_bits64`), `String#bytes` (also of an interpolation), `Bytes.from_list`, `+`, `Bytes.concat`, `length`, `empty?`, `[i]`, `slice`, `take`, `drop`, `index`, `to_i`, `to_a`, `==`, `String.from_bytes`, `Bytes.decode` and `String.encode` (the last two under the `http` feature). `Bytes.build`, `scrub` and `incomplete_utf8_length` are outside it.

The profile also has `TCP`: `connect`, `listen`, `accept`, `read_line`, `recv_bytes`, `send`, `send_bytes`, `close`, `close_listener`, `local_port`, `remote_address`, `remote_port`, `write`, `write_bytes`, `flush` and `write_limit`, client `TLS`: `client_context`, `connect` and `alpn`, and the `std/http` client (`HttpWire.encode_request`, `read_response`, `chunked`, `chunk`, `chunk_read`, `clean_eof?`, `close_write`, `connect_context` and `idle?`). `TCP` and plain `http://` requests work on the native command line and Android, and client `TLS` and `https://` requests work on Android. `HTTP.get_response`, `post_response`, `start`, `send_request`, `read_body`, `upload` and `text` work; `HTTP.serve`, `serve_tls`, WebSocket, `connect_to`, TLS proxy tunneling (`HttpWire.upgrade_context`), `Zlib`, `TLS.listen`, `TLS.server_context` and `TLS.upgrade`, and all `TCP`, `TLS` and `HttpWire` calls on targets without them, fail with `RUNTIME-UNSUPPORTED-BUILTIN`.

`HTTP.open` can return an already-spent response. Streaming a body through
`HTTP.open` requires `Task.spawn_owning`, which is outside the profile.

Android uses Java sockets and system TLS trust. `HttpWire.close_write`
half-closes plain TCP. On TLS the C VM sends `close_notify` while keeping the
read side open. Android's `SSLSocket` sends `close_notify` on full close.
`ca_file`, `cert_file` and `key_file` in `TLS.ClientOptions` must be empty
on Android, as its programs have no files. A non-empty path fails
`TLS.client_context` with `net.tls`. ALPN needs Android 10 (API 29) or
higher. Earlier versions negotiate none and `TLS.alpn` returns `""`.
Error text comes from Java, and the system error number is present when
Java exposes an errno. A listener uses the first address it can bind. The
VM's write buffer counts against its heap limit, and the adapter's I/O
copies use the Java heap.

On the native command line the results and error texts are those of the
C VM, with these differences:

- The text of a system error is always in English. The C VM follows the locale of the system.
- The input that the adapter reads ahead and the output on its way, up to
  320 KiB per connection, are outside `--max-heap`. An idle connection holds
  none. A read thread's stack, at least 64 KiB in use, is outside the budget.
- The VM write buffer counts for `--max-heap` until the VM passes its unsent
  bytes to the socket at close.
- A `TCP.write` to a peer that is gone gives its error at the next write, send or flush, as the C VM does with `--schedulers 1`. With more schedulers the C VM may give it at once.
- A closed socket sends its write buffer for at most 30 seconds. There is no `--flush-timeout` to change that.
- When a task is in `TCP.flush`, or waits for the write buffer in a write or a send, as the socket closes, the 30 seconds start only when that call ends. Until then its own time limit applies, and an error or a timeout goes to the call and not to the warning of dropped bytes. In the C VM the 30 seconds start at the close.
- Input that the adapter has read ahead counts as read by the program. A close with such input left ends the connection normally, where the C VM may reset it.

The Linux CLI and Android support [Link](getting-started.md#using-several-cores).
On Android, only the first VM has `Canvas`, `Ui`, `TCP` and `TLS`; a `Canvas`
call in a child VM fails with `RUNTIME-HOST`, and `TCP` and `TLS` calls in a
child fail with `RUNTIME-UNSUPPORTED-BUILTIN`.
WASI refuses programs that call Link because it has no VM threads.

The conformance manifest records 510 golden programs and their expected results.

The `core` class has 249 programs supported by the core profile. Seventeen of them are covered by other goldens and are not run.

The `outside` class has 250 programs that depend on builtins or host features outside that profile, including file and other I/O beyond stdin, stdout, and stderr, TLS and UDP, processes, and FFI.

The `refused` class has 11 programs whose bytecode the loader rejects, including unsupported 32-bit floats and lazy values.

A golden stores the expected output and exit result; the conformance tests compare the VM with those saved results.
