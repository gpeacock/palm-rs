# palm-rs

A Rust-first Palm OS development toolchain experiment targeting 68K Palm OS 3.
The crate now includes an assembly startup shim, a Rust `PilotMain` hello-world
loop, and Palm trap wrappers. The current PRC launches in CloudpilotEmu under
Palm OS 3.0 and displays `Hello, world!`.

Build the probe with nightly Rust and `rust-src`:

```sh
cargo -Z build-std=core build --target m68k-unknown-none-elf
```

The build pins code generation to the 68000 ISA used by classic Palm hardware.
The target is Tier 3 and requires building `core` from source. Palm system calls
are reached through trap wrappers written as Rust `global_asm!`; the app logic
and entry point are Rust. The M68K build uses PIC code generation so code
references are PC-relative. Rust's current M68K target does not use Palm's A5
global-data model: mutable globals are not supported by this initial setup.

The host-side `palm-prc` crate writes Palm resource databases containing
arbitrary resource payloads:

```sh
cargo test -p palm-prc
```

It does not create form resources.

Build and package the Palm app with:

```sh
cargo -Z build-std=core rustc --target m68k-unknown-none-elf --lib -- \
  --emit=obj=target/palm-rs.o
cargo run -p palm-linker -- \
  target/palm-rs.o target/palm-rs.prc "Palm Rust" PLRS
```

The linker CLI uses `start` as the entry point, emits the `appl` PRC and
standard empty-global resources, and defaults to creator code `PLRS`. Install
the resulting `target/palm-rs.prc` in CloudpilotEmu to test it.

## Linking and code-resource packaging

The PRC is the deliverable; an executable ELF is not required. The current
Rust target emits ELF-format objects and archives as compiler intermediates.
The initial `palm-linker` crate links one ELF32 big-endian M68K relocatable
object from a named entry symbol. It includes reachable code and read-only
sections, applies 16-bit PC-relative and PLT-relative relocations, and rejects
absolute relocations and writable data. It currently returns a linked code
image and can emit a `code` resource payload with a branch to its entry. Its
`m68k_object_to_prc` API packages that as `code` resource 1, with a
caller-provided `code` resource 0 and optional additional resources. For a
single-code app with no writable globals,
`m68k_object_to_prc_with_empty_globals` emits a PRC-Tools-compatible `code`
resource 0, `pref` resource 0, an empty `data` resource 0, and an empty `rloc`
resource 0. The PRC database header is marked as a resource database. The
hello-world string is retained in the linked code resource's read-only data;
it does not require A5-relative global storage. The payload layouts follow
the established PRC-Tools convention (some `code` resource 0 header fields
are historically marked uncertain in its source).

The assembly `start` entry calls `SysAppStartup`, invokes Rust `PilotMain` with
the launch parameters, and calls `SysAppExit`. Pass `"start"` as the linker
entry symbol so the code-resource entry branch reaches this shim. For a single
68K code resource, intra-code references can be PC-relative and OS calls use
trap instructions; these do not require code-address fixups. Writable globals
and A5-relative access are not implemented.

Initialized absolute pointers in global data are a separate concern and may
need startup-time relocation. PRC-Tools handles these with a separate `rloc`
resource and CRT code that walks relocation chains; that format is
toolchain-specific and is not a code-resource fixup table. See its
[`obj-res`](https://github.com/jichu4n/prc-tools-remix/blob/692d0cfea8037a3f528e3aa4965c14cdb682802c/prc-tools-2.3/tools/obj-res.cpp)
and [`dreloc.c`](https://github.com/jichu4n/prc-tools-remix/blob/692d0cfea8037a3f528e3aa4965c14cdb682802c/prc-tools-2.3/crt/dreloc.c)
implementations. Established PRC-Tools packages commonly include `code`
resource 1 for the main 68K code, `code` resource 0 and `pref` resource 0,
plus `data` and `rloc` resources as needed. `palm-prc` currently writes the
outer resource-database container, and `palm-linker` uses it when packaging
the linked code resources.

The Rust target's configured external linker (`m68k-linux-gnu-ld`) is not
installed, and bundled Rust LLD does not support M68K ELF. The in-tree linker
handles this narrow object-to-PRC path without those tools. The current
direct-drawing hello world does not need a form resource; a `tFRM` resource
becomes necessary when the app uses the Palm Form Manager.

Historical [PRC-Tools build
scripts](https://github.com/jichu4n/prc-tools-remix/blob/692d0cfea8037a3f528e3aa4965c14cdb682802c/tools/hello-world-app/build.sh),
[`obj-res`](https://github.com/jichu4n/prc-tools-remix/blob/692d0cfea8037a3f528e3aa4965c14cdb682802c/prc-tools-2.3/tools/obj-res.cpp),
and [startup
code](https://github.com/jichu4n/prc-tools-remix/blob/692d0cfea8037a3f528e3aa4965c14cdb682802c/prc-tools-2.3/crt/crt0.c)
are useful format references, not required tools for this Rust implementation.
