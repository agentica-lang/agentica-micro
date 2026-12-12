---
title: Compatibility
weight: 3
description: How agentica-micro compares with the pinned Agentica C VM release.
---

The project targets the official C VM and bytecode release 0.43.0; the loader refuses files from another release.

The conformance manifest records 497 golden programs and their expected results.

The `core` class has 213 programs supported by the core profile.

The `outside` class has 234 programs that depend on builtins or host features outside that profile, including file and other I/O beyond stdin, stdout, and stderr, network, processes, and FFI.

The `refused` class has 50 programs whose bytecode the loader rejects, including unsupported 64-bit unsigned values, 32-bit floats, and lazy values.

A golden stores the expected output and exit result; the conformance tests compare the VM with those saved results.
