# win32 implementation

This directory contains retrowin32's implementation of Windows and win32 API.

## Windows API

The Windows API lives in crates found in `dll/`. These crates attempt to be
independent from one another and from the outer win32's definition of the
emulator machinery; see the `System` trait described below.

Each given Windows function like `CreateWindowA()` is written in Rust. A custom
`dllexport` attribute is then picked up by a code generator to generate the
plumbing for those functions into the machinery so that they can be called from
the x86 executable.

### Code generator

The code generator traverses the `dllexport` attributes and generates a Rust
glue module as well as the code for special `.dll` files that end up inlined
into the final binaries.

To rerun the code generator after an API change, run `cargo minibuild` from the
project root.

The build also compiles these `.dll` files, which requires `clang-cl` from LLVM
in your `$PATH`. I just unpack a pre-built
[binary release of theirs](https://releases.llvm.org/download.html).

`WriteConsoleOutputA/W` use a bounded 80 by 25 virtual console buffer, matching
the size currently reported by `GetConsoleScreenBufferInfo`. A caller may read
the resulting UTF-16 character and attribute cells through
`builtin_kernel32::console_screen_cells`; the A entry point decodes characters
using the host's OEM code page. Invalid handles, pointers, and source regions
fail without changing the buffer. This models console state for embedders; the
embedding host decides how to present the screen.

[`IsBadCodePtr`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-isbadcodeptr)
checks whether one byte is readable at the supplied guest address.
[`IsBadReadPtr`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-isbadreadptr)
checks every region spanned by the buffer and accepts empty ranges. Both use the
image-section protections and private mappings reported by `VirtualQuery`.
Nonempty reads fail in the low reservation, unmapped space, inaccessible
sections or outside the backing store. Neither probe can certify a callable
function or track later changes to the mapping.

`CreateFileMappingA`, `MapViewOfFile` and `UnmapViewOfFile` support unnamed,
fixed-length views of an open file whose host implements `host::File::mapping`.
The host decides which files may be mapped and with which access. A view copies
the bytes into a fresh guest region aligned to 64 KiB, and a writable view
writes back only its own range when it is unmapped. A view stays valid after
both the file and the section handles are closed. Named and pagefile-backed
sections, misaligned offsets and a second concurrent view of one section fail
with a Win32 error, because the copy model cannot keep two views coherent. A
failed read or write leaves the guest address space and the file unchanged.

`MachineLimits::file_mappings` bounds this emulation with a `FileMappingLimits`
value. `view_bytes` caps the size of one view before page rounding (default 32
MiB), `sections` caps the open section handles (default 256) and `views` caps
the views mapped at the same time (default 256). Set a field to `None` to
disable that bound. A call that exceeds a bound returns
`ERROR_NOT_ENOUGH_MEMORY`. The other limits always apply: a view needs enough
free guest address space, and both the copy into the view and the clearing of
its pages are charged to `bulk_memory_bytes` through
`System::charge_bulk_memory`. Other `System` implementations get the defaults
unless they override `System::file_mapping_limits`.

`wsprintfA` formats into a private buffer of at most 1024 bytes, including the
terminator, and copies only a complete result to the guest. It supports the
`%s`, `%c`, `%d`, `%i`, `%u`, `%x` and `%X` conversions with the `-`, `#` and
`0` flags, width, precision and the `l` size prefix on integers. Strings and the
format may contain any byte value. Every variadic slot is checked against guest
memory. Other conversions, unreadable arguments and results that do not fit
return 0 with `ERROR_INVALID_PARAMETER` and leave the destination unchanged.

`RaiseException` dispatches through the guest's `fs:[0]` handler chain. It
builds an `EXCEPTION_RECORD` with at most 15 parameters and the caller's
`CONTEXT` on the guest stack, then calls each handler as
`handler(record, frame, context, dispatcher)`. A handler may remove its own
arguments or leave that to the caller. `ExceptionContinueSearch` moves to the
next registration; `ExceptionContinueExecution` returns from `RaiseException`
with the caller's registers restored. A handler may also leave without
returning, as the MSVC C++ runtime does when it resumes in a catch block; the
emulator then drops the host call that was waiting for it. `RtlUnwind` calls
the handlers above its target frame with `EXCEPTION_UNWINDING` set, removes
them from the chain and returns `ReturnValue` to its caller. An unhandled
exception ends the process with the exception code; top-level filters and
debuggers are not consulted. A noncontinuable exception that a handler
continues, a changed `CONTEXT` on continuation, a collided unwind, an invalid
registration record and more than 4096 handlers in one pass stop the guest
with an error instead of raising a nested exception. Both services need a CPU
backend that exposes registers through `System::x86_registers`; others stop
with an error.

`WriteConsoleInputA` validates the standard input handle and a bounded x86
`INPUT_RECORD` array before passing its 20-byte records to
`Host::write_console_input`. The host decides whether and where to queue the
events. Hosts without an input provider return `ERROR_NOT_SUPPORTED`; the
emulator does not invent an input queue for them. This currently covers the A
entry point only.

`ReadConsoleInputA` validates the standard input handle, output pointer, and
1–1024 record guest buffer before calling `Host::read_console_input_a`. The host
supplies up to the requested number of 20-byte records, waiting for at least one
or returning an error. On a valid failed read, the output count is zero. The
default host rejects the operation. As with the write call, the wide-character
entry point and input queue policy are left to the host.

An embedding host may allocate and populate a guest memory mapping, then call
`Machine::set_program_image_base` after `prepare_process` and before loading
DLLs. `GetModuleHandleA(NULL)` and the guest PEB then expose that mapping as the
process executable. The API checks that the base is mapped but does not parse
the bytes or provide a program image. This lets a host model an executable's
header and imports without making the emulator depend on a particular
executable.

After taking a foreground task result, an embedding host may call
`Machine::run_background(max_steps)` to give guest-created threads a bounded
chance to finish. It parks the completed call's CPU while those threads run,
then restores it for the next call. The result distinguishes idle, waiting, and
exhausted step budgets. Host event queues and `Host::block` still control what
to do with delayed output; this method does not invent a console queue or wait
indefinitely.

`InitOnceExecuteOnce` runs the guest callback synchronously and records a
successful context in the guest `INIT_ONCE` block. Concurrent callers wait for
the first callback; a failed callback leaves the block available for retry. The
host state only retains entries while callbacks are running, so resetting a
guest block to zero permits a new initialization. The other `INIT_ONCE` entry
points remain partial and are not coordinated with this call.

`GetKeyNameTextA` and `MapVirtualKeyA` use the U.S. English keyboard layout
(`04090409`) observed through those Windows APIs on Windows 10. Names and
scan-code mappings are stored as data in `keyboard_layout_en_us.rs`; no Windows
implementation code was copied. The name call truncates to the caller's bounded
output buffer and rejects invalid guest ranges. Other keyboard layouts, the
wide-character name call, and keyboard state are not yet modeled.

`bcrypt.dll` currently provides unkeyed MD5, SHA-1, and SHA-256 through
`BCryptOpenAlgorithmProvider`, `BCryptCreateHash`, `BCryptHashData`,
`BCryptFinishHash`, `BCryptDestroyHash`, and `BCryptCloseAlgorithmProvider`. It
accepts CNG-owned hash objects and non-reusable hashes. It rejects HMAC,
caller-owned hash objects, reusable hashes, and other algorithms with an
explicit unsupported status. The hash handles stay valid for destruction after
`BCryptFinishHash`; stale handles cannot refer to newly created objects.
`ntdll.dll` also provides `RtlComputeCrc32` with a continuation seed and a
bounded guest-memory read.

## The `Host` trait

This crate provides a [`Host` trait](src/host.rs) that captures the API required
of the hosting process, which means it (mostly) does not contain logic around
whether it's running natively or on the web.

The intent is this crate captures all the details around e.g. the flags to any
given Windows function, while the implementation of `Host` provided one layer
out hooks that up to the specific requirements to whatever the OS provides --
realistically, either native (found in `../cli`) or web (found in
`../web/glue`).

## The `System` trait

Each DLL (e.g. user32) needs to make calls to the underlying system (e.g. to
call a window procedure). These kinds of calls are abstracted through the
`System` trait defined in the `win32-system` crate in `system/`.

This trait is then implemented by the larger `win32` crate, which brings all the
DLLs together along with the actual implementation of `System`

## Code layout

- `winapi/` -- core types needed by any Windows DLL implementation
- `system/` -- the underlying `System` interface used by DLLs
- `src` -- roughly the Windows OS, or the bits of Windows that lie outside of
  the win32 API, implements the `System` interface, ties in the x86 emulator
- [`derive/`](derive/) -- macro implementations, primarily `dllexport`
  annotations on functions, see README
- `dll/` -- implementation of the win32 API, split by underlying DLL; also,
  generated, mostly empty `.dll` files that map to the above
- [`lib/`](lib/) -- support machinery to generate a DLL used in test, see README
- [`extract/`](extract/) -- tool to generate win32 API definitions, see README
