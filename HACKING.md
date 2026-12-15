# Hacking on retrowin32

## Working on the fork

- `main` is the default branch and the target for all contributions to this
  fork. Downstream consumers pin exact tested revisions from `main`. Preserve
  its published history during upstream syncs.
- For a submission to the original project, start a separate topic from
  `upstream/main` at `evmar/retrowin32` and carry the independently useful
  change and its tests.
- Use short-lived topic branches and pull requests. Review the current diff,
  wait for checks on the final revision, and squash-merge. If a consumer already
  pins a topic commit, preserve that commit on a maintained branch or update the
  consumer's pin before removing the topic branch. Keep active upstream PR
  branches until their consumers have moved.
- Keep general CPU, PE, and Win32 fixes in their existing layers. Put Hiewbie's
  service allowlist and host permissions in its portable profile. Describe
  partial implementations and the guest behavior each change actually tests.
- `SetFileTime` delegates requested creation, access, and modified times to
  `host::File::set_times`. The default host response is `ERROR_NOT_SUPPORTED`;
  embedders must implement the operation on their own file handles. The CLI
  supports access and modified times through the native file, but cannot set
  creation time through Rust's portable file API.
- `VirtualQuery` reports the emulator's 32-bit image and private mappings
  through the 28-byte Win32 structure. It derives protection from PE section
  flags; private allocations currently report read/write because the mapping
  model does not retain per-page protection changes. The first 64 KiB is
  reserved, and gaps within the emulator's backing memory report `MEM_FREE`.
- Embedding hosts can call guest cdecl or stdcall functions and install checked
  host callbacks for either convention. A stdcall callback's argument count
  determines the guest stack cleanup; both conventions use the same bounded
  guest memory access and machine resource limits.
- When builtin Win32 exports change, regenerate the Rust shims and DLL image
  from the merged implementation. Commit both generated files together and run
  the kernel32 export and portable x86 tests.

## Upstream development guide

retrowin32 has two primary targets: the native app and the web-hosted version.

The native app is for running executables locally. For development it's useful
for faster iteration and better profiling tools.

The web app runs in a browser. For development it's useful for the integrated
x86 debugger.

## Setup

See [build setup docs](doc/build_setup.md) for initial build requirements.

## Native

Build the app:

```
$ cargo build -p retrowin32 --profile=lto
```

Run it by passing the path of the executable. Arguments after the exe are passed
as arguments to the exe.

```
$ ./target/lto/retrowin32 [flags] path/to/some.exe arg1 arg2
```

See `retrowin32 --help` for a list of flags.

### Module naming and code pages

The loader preserves explicit file extensions and appends `.dll` to a name
without an extension. A host can provide `Host::module_extensions` to select the
additional extensions it wants to preserve alongside `.dll` and `.exe`. The CLI
accepts the same list through repeatable `--module-extension` options. For
example, `--module-extension ocx --module-extension cpl` also recognizes `.ocx`
and `.cpl` in that mode. This controls name resolution. The host still owns file
access and any module allowlist.

`Host::code_pages` selects the guest's ANSI and OEM defaults. The CLI exposes
the same settings as `--ansi-code-page` and `--oem-code-page`. The choices are
Windows-1252 and IBM437, with ANSI defaulting to Windows-1252 and OEM defaulting
to IBM437. Explicit UTF-8 conversion remains available through the Win32 APIs.

### Tracing

The `--win32-trace` flag controls tracing of win32 API calls. It accepts a
comma-separated list of:

- `*` (which must be quoted from the shell) makes retrowin32 trace all win32
  calls.
- module prefixes like `kernel32/init`, which enables tracing for matching
  modules
- modules can be hidden by prefixing with minus, e.g. `-kernel32/init`
- tracing can log on entry by prefixing the whole string with `^`

Some common variations I use are:

```
--win32-trace '*'
--win32-trace '*,-kernel32/memory'
```

On `todo()` panics it's useful to see which function we were in before the
crash:

```
--win32-trace '^*,-kernel32/memory'
```

### Rosetta

On Apple Silicon (ARM) Macs there is tentative support for running via the
Rosetta x86 emulator. See [doc/x86-64.md](doc/x86-64.md) for instructions.

## Web

Build/run the web app:

```
$ cd web
$ make
$ npm run serve  # will print a port
```

Optionally, `make profile=lto` for a longer compile but faster binary.

## Compile-time features

The above commands cover the main things you'd build. The full configuration is
specified via Rust "features" in the `-F` flag when building.

To choose the x86 emulation strategy, you must disable the default features (by
passing `--no-default-features`) and then pick one of:

- `x86-emu`: retrowin32's own x86 emulator
- `x86-64`: generate x86-64 code, requires x86 CPU or Rosetta
- `x86-unicorn`: use [Unicorn](https://www.unicorn-engine.org/) (effectively
  QEMU) for x86 emulation (note: this has bitrotted and is broken now)

To choose the rendering strategy, there is one further toggle:

- `sdl`: use sdl2 for graphics
- otherwise
  - non-web: headless mode, crash on any graphics calls
  - web: render to DOM

Web builds require `x86-emu` and no `sdl`.

### rust-analyzer

Rust's IDE support doesn't know about which features you're using. In VSCode I
configure it via the workspace config in `.vscode/settings.json`. You can add a
similar block to your user settings to override which emulator backend you're
working on.

## Building while developing

There are three build profiles:

- `lto`: slowest build, highest performance
- `debug`: fastest build, lowest performance
- `release`: compromise between the above two

To iterate while developing I often use a command like this, which builds and
runs in one invocation.

```
$ cargo run -p retrowin32 -- --win32-trace '*' path/to/my/exe
```

And sometimes I add:

- `--release` when the debug build runs too slowly, and
- `--no-default-features -F x86-emu` to build without SDL support

If you make a change to functions exported in the `win32/src/winapi/` layer, you
must re-run the code generator as documented in [`win32/`](win32/).

## Code layout

The entries in this list that are links are links to READMEs with more
information.

- `x86/` -- the x86 emulator
- [`win32/`](win32/) -- the win32 emulator
- `pe/` -- PE (.exe/.dll) parser
- `cli/` -- a command-line emulator runner
- [`web/`](web/) -- a webapp that runs the emulator in a browser
- `exe/` -- some sample Windows executables
- `memory/` -- a memory abstraction shared by `x86` and `win32`
- [`appdb/`](appdb/) -- metadata about particular binaries
- `misc/` -- minor helper tools

## The website

The retrowin32 website is documented as part of the [web README](web/README.md).
