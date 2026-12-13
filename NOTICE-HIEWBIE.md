# hiewbie maintenance profile

This fork starts at upstream revision
`7c9243072755da54054bcaa9e1351371af638ded`, where the original project was
declared abandoned. Its purpose is the optional portable runtime for
[hiewbie](https://github.com/stokaro/hiewbie) legacy HEM modules.

The supported profile is intentionally narrower than general Windows
emulation:

- pure-Rust x86-32 execution and PE32 loading;
- a small, module-specific Win32 service set;
- no guest network, arbitrary host filesystem, process, device, console, GUI,
  audio, or timer authority;
- supervised native execution and a dedicated browser worker;
- explicit memory, instruction, host-call, copy, output, callback, and time
  budgets;
- stable diagnostics for every denied or unsupported operation.

The fork retains the upstream Apache-2.0 license and history. hiewbie keeps it
outside the ordinary editor dependency graph and ships it only in explicit
legacy-enabled artifacts. Original HEM modules remain user-supplied and are
not part of this repository.

The initial adapter surface makes guest memory fallibly allocated and
zero-filled, adds machine-level memory, instruction, and host-call limits, and
provides a safe cdecl callback plus a bounded DLL lifecycle. hiewbie can pass a
guest `HiewGate` function pointer without exposing raw emulator pointers or
writing unsafe Rust in the editor workspace. Checked packet reads reject
overflow and out-of-range guest addresses before the host adapter sees them.

Verify that slice with:

```sh
RUSTFLAGS='-D warnings' cargo test --locked \
  -p memory -p x86 -p win32 --no-default-features --features win32/x86-emu
```

Broader Clippy cleanup in untouched upstream code is not a compatibility claim
or a prerequisite for each focused runtime change. Changed production paths
must remain free of compiler warnings and have focused behavior tests.
