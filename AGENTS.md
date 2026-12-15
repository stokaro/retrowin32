# Working on this fork

retrowin32 is a general x86-32 and Win32 emulator, with native and browser
targets. [Hiewbie](https://github.com/stokaro/hiewbie) is one downstream host,
not the definition of the emulator's behavior. Read [HACKING.md](HACKING.md),
[README.md](README.md), and [NOTICE-HIEWBIE.md](NOTICE-HIEWBIE.md) before
changing the runtime. `main` is this fork's canonical branch; downstream
consumers pin tested revisions from it.

## Responsibility boundary

| retrowin32 owns                                                                                                             | The embedding host, including hiewbie, owns                                                                        |
| --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| General x86 instruction semantics, guest memory, PE32 validation and loading, DLL lifecycle, Win32 ABI and service behavior | Which guest modules may load, which services they may call, and which host resources they may access               |
| Reusable, bounded host hooks and configuration points with safe defaults for native and browser users                       | HEM registration, `HiewGate`, editor documents, edits, undo, menus, dialogs, F11, and user-facing diagnostics      |
| Accurate errors for unsupported or invalid guest operations                                                                 | The selected execution profile, grants, supervision, resource budgets, and qualification of particular HEM modules |

Make a host-specific need into a general emulator change only when the need
exposes a real x86, PE, Win32, or embedding-contract gap. Prefer a reusable host
option when hosts legitimately need different behavior. Do not select behavior
by HEM name, module hash, HIEW version, or hiewbie-specific policy in this
repository. Do not put an HEM service allowlist, editor transaction logic, or
HIEW UI emulation here. Keep changes to retrowin32 motivated by a concrete
hiewbie scenario or another demonstrated consumer need; do not expand the
emulated Windows surface speculatively.

## Evidence and implementation

- Start from the failing guest operation and record the smallest reproducible
  input, expected platform behavior, actual result, and affected layer. A
  hiewbie integration test may demonstrate the need, but add a focused,
  redistributable test of the general behavior in this repository.
- Preserve native, browser, and CLI behavior. A host-specific option must not
  silently change the defaults for other hosts. Document partial support and the
  exact guest behavior exercised; compilation alone is not compatibility.
- Treat guest bytes, addresses, pointers, counts, and imported arguments as
  untrusted. Check arithmetic and bounds before allocation or host access.
  Reject unsupported services explicitly; do not return simulated success or let
  guest input trigger a Rust panic.
- Preserve the repository's Apache-2.0 license and record provenance and
  required notices for reused code. Do not commit proprietary HIEW binaries,
  keys, manual text, or private oracle artifacts.

## Workflow and checks

- Work on a short-lived topic branch targeting `main`. Review the final diff,
  wait for checks on its final revision, and squash-merge. Preserve published
  history during upstream syncs. If a downstream Cargo pin names a topic commit,
  update the consumer's tested pin or retain that commit on a maintained branch
  before removing the topic branch. See
  [HACKING.md](HACKING.md#working-on-the-fork) for upstream submissions.
- Run focused tests for the changed layer, then the relevant checks from
  [.github/workflows/ci.yml](.github/workflows/ci.yml) and
  [.github/workflows/win32-runtime.yml](.github/workflows/win32-runtime.yml).
  For the portable x86/Win32 path, start with the focused command in
  [NOTICE-HIEWBIE.md](NOTICE-HIEWBIE.md). Verify formatting and the applicable
  native and web targets. State any target or check that was not run.
- If builtin Win32 exports change, follow [win32/README.md](win32/README.md):
  regenerate both the Rust shims and DLL image, commit them with the source, and
  run the kernel32 export and portable x86 tests.
- When hiewbie consumes a runtime change, update its exact Cargo revision and
  verify the consuming scenario there. Keep fork tests and HIEW 8.63 oracle
  comparisons distinct; the latter establish hiewbie parity and remain in
  hiewbie's private or sanitized evidence, not in this fork.
