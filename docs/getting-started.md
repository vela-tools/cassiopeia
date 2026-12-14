# Getting started

This guide gets Cassiopeia installed and verifies that it runs. Choose a prebuilt binary, build it from source, or run it in Docker.

## Prerequisites

Cassiopeia is written in Rust and builds with Cargo. You need a recent stable toolchain. The workspace uses the 2024 edition and declares Rust 1.100.0 as its minimum, so install Rust 1.100.0 or newer. If Rust is not installed, install it with [rustup](https://rustup.rs/):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Then either restart your shell or source the Cargo environment for the current session:

```bash
source "$HOME/.cargo/env"
```

GRIB and GeoPackage are the only source formats that link C code. NetCDF, classic and NetCDF-4 alike, is read in pure Rust by every build, the release binaries included. Whether your build compiles that code depends on the features you choose, so read the next two sections before building.

## GRIB1 and ecCodes

GRIB comes in two editions. GRIB1 is decoded through [ecCodes](https://confluence.ecmwf.int/display/ECC), the ECMWF C library, using the `eccodes` crate. GRIB1 support is controlled by the `grib1` Cargo feature, which is **on by default**. The `grib2-full` feature, also on by default, routes GRIB2 through ecCodes as well, so it can read projected grids. A default build therefore links ecCodes. A build with neither feature does not, and decodes GRIB2 with a pure-Rust reader that handles only regular latitude/longitude grids. The [source-format guide](source-formats.md#backends-and-features) describes the two backends.

You do not install ecCodes yourself. A default build downloads the ecCodes, eckit, and libaec sources from their release tags and compiles them as part of the build. The definition tables ecCodes reads are compiled into the library, so the binary does not look for them on disk at run time. You can build with GRIB1 and install the build tools below, or leave GRIB1 out. Add one Cargo flag to whichever install command you use, as shown in [Installing](#installing).

### Build tools for GRIB1

A GRIB1 build needs CMake, a C and C++ compiler, `git` to fetch the sources, `libclang` for the bindings that `eccodes-sys` generates at build time, and the OpenJPEG library, which ecCodes uses to decode JPEG 2000 packed GRIB2 fields. OpenJPEG is linked from the system, so it must also be present wherever the binary runs. The build needs network access, and compiling ecCodes the first time takes several minutes.

macOS, with Homebrew:

```bash
brew install cmake openjpeg
```

Clang, the C and C++ compilers, and `git` are already present on macOS through the Xcode command line tools, so no separate package is needed for them.

Debian or Ubuntu:

```bash
sudo apt install cmake g++ git libclang-dev libopenjp2-7-dev
```

ecCodes, eckit, and libaec are built as shared libraries. `cargo install` copies them to `lib/cassiopeia` beside its `bin` directory, which is usually `~/.cargo/lib/cassiopeia`, and the binary finds them there. Keep that directory next to the binary. If you install to a custom root, set `CARGO_INSTALL_ROOT` rather than passing `--root`, because the build script cannot see `--root`. A binary built in place with `cargo build` loads the libraries from the target directory instead.

If you do not need GRIB1, skip these tools and add `--no-default-features --features geopackage-bundled` to the install command you choose below. That build does not compile ecCodes, and GRIB2 on a regular latitude/longitude grid still works. It reports GRIB1 input as unsupported instead of decoding it. Leave out `--features geopackage-bundled` too for a build that compiles no C code at all; it also reports GeoPackage input as unsupported.

## GeoPackage and SQLite

A GeoPackage is a SQLite database, so Cassiopeia reads it through SQLite. GeoPackage support is controlled by the `geopackage` Cargo feature, which is **on by default**. A build without the feature still recognizes a GeoPackage, but reports it as unsupported instead of reading it.

Where that SQLite comes from is controlled by the `geopackage-bundled` feature, which is also on by default and turns on `geopackage` with it. It compiles a bundled copy of SQLite from its C source as part of the build and links it statically, so the binary needs no SQLite library at run time and you do not install SQLite yourself. The build needs only a C compiler, which the Xcode command line tools on macOS and the GRIB1 build tools below already include. The `geopackage-bundled` feature is a temporary solution and will be removed in a future version: it exists so that a build can link a system SQLite while the bundled one predates the fix described under [Write-ahead logs](source-formats.md#write-ahead-logs).

To link your system's SQLite instead, so that SQLite updates reach Cassiopeia through your package manager, turn the default features off and enable `geopackage` without `geopackage-bundled`, adding back the GRIB features you need, for example `cargo install --path . --no-default-features --features geopackage,grib1,grib2-full`. The build then needs SQLite 3.34.1 or newer, which it finds through `pkg-config` (on Debian or Ubuntu, `sudo apt install libsqlite3-dev pkg-config`) or, failing that, in the system library paths. To link one particular SQLite, set `SQLITE3_LIB_DIR` to the directory holding its library and `SQLITE3_INCLUDE_DIR` to the directory holding its `sqlite3.h`; add `SQLITE3_STATIC=1` to link it statically, so the binary needs no SQLite at run time. Use SQLite 3.54.0 or newer where you can: older versions carry the flaw described under [Write-ahead logs](source-formats.md#write-ahead-logs).

Run `cassiopeia --version` to see which build you have: its `features` line shows `+geopackage-bundled` for the bundled SQLite, and `+geopackage` with `-geopackage-bundled` for a system one.

## Installing

There are four ways to get a `cassiopeia` binary. The first is the quickest.

### 1. Download a prebuilt release binary (fastest)

Every tagged release includes a binary for each platform on the [releases page](https://github.com/vela-tools/cassiopeia/releases/latest). Linux and macOS builds ship as `cassiopeia-<platform>.tar.xz`; the Windows build ships as `cassiopeia-windows-x86_64.zip`.

On Linux, take the `-musl` archive. `linux-x86_64-musl` and `linux-aarch64-musl` are linked statically against musl, so they need no system libraries and run on any distribution of that architecture, Alpine and long-lived LTS releases included. The `linux-x86_64-gnu` and `linux-aarch64-gnu` archives link glibc dynamically and need a glibc no older than the one they were built against. macOS is `macos-aarch64`.

Download the archive for your platform, unpack it, and move the binary to a directory on your PATH:

```bash
wget https://github.com/vela-tools/cassiopeia/releases/latest/download/cassiopeia-linux-x86_64-musl.tar.xz
tar -xf cassiopeia-linux-x86_64-musl.tar.xz
install -m 0755 cassiopeia ~/.local/bin/   # or any directory on your PATH
```

Each archive also holds Cassiopeia's `LICENSE.md` and `NOTICE.md`, and `third-party-licenses.md`, which lists every crate that platform's binary is built from with the licence it is used under, followed by the text of each licence and the `NOTICE` file of each crate that ships one.

A static build resolves hostnames through musl's own DNS resolver rather than the system NSS plugins, which only matters where hosts resolve through something other than DNS.

Every release also publishes a `.sha256` checksum beside each archive. The checksum covers the archive itself, so download both and verify before unpacking: `sha256sum -c cassiopeia-<platform>.tar.xz.sha256` on Linux, or `shasum -a 256 -c cassiopeia-<platform>.tar.xz.sha256` on macOS.

Each archive also carries a SLSA build provenance attestation, signed with the release workflow's own identity and stored by GitHub. It records the commit, workflow, and run that produced the archive, which a checksum published on the same page cannot. Verify it with the GitHub CLI:

```bash
gh attestation verify cassiopeia-linux-x86_64-musl.tar.xz --repo vela-tools/cassiopeia
```

Add `--signer-workflow vela-tools/cassiopeia/.github/workflows/release.yaml` to pin the check to the release workflow rather than accepting any workflow in the repository.

Each binary is built with [`cargo auditable`](https://github.com/rust-secure-code/cargo-auditable), which embeds the list of Rust crates compiled into it, so `cargo audit bin cassiopeia` and scanners such as Trivy and Grype can check those crates against the RustSec advisory database. The release workflow runs `cargo audit bin` on every binary before publishing it and fails when it finds a vulnerability.

The release binaries are built with `--no-default-features`, so they do **not** link ecCodes or SQLite. They can decode GRIB2 with the pure-Rust reader, but report GRIB1 and GeoPackage input as unsupported. If you need GRIB1 or GeoPackage, build from source with the default features using one of the options below.

### 2. Clone and install onto your PATH

Clone the repository if you want a local checkout of the source. The worked examples live in the separate [examples repository](https://github.com/vela-tools/cassiopeia-examples), and any install method on this page runs them. From the project root, install the binary into your Cargo bin directory, which is usually `~/.cargo/bin` and already on your PATH:

```bash
git clone https://github.com/vela-tools/cassiopeia.git
cd cassiopeia
cargo install --path .
```

The `cassiopeia` command is then available from any directory. When you pull a newer version, run `cargo install` again to rebuild it in place.

### 3. Install directly from git

If you do not need a local checkout, Cargo can build and install the binary directly from the repository:

```bash
cargo install --git https://github.com/vela-tools/cassiopeia.git
```

This puts the binary on your PATH, just like the previous option.

### 4. Build a standalone binary

If you would rather not install anything on your PATH, build the binary in place:

```bash
cargo build --release
```

The binary is left at `target/release/cassiopeia`, and you run it by that path.

To build any of these without GRIB1, add `--no-default-features --features geopackage-bundled` to the command.

## Confirm it runs

If you installed onto your PATH, check the command from any directory:

```bash
cassiopeia --version
```

If you built a standalone binary instead, run it by its path:

```bash
./target/release/cassiopeia --version
```

You should see the release number, the edition, the licence, and the build environment. The `features` line marks each optional capability `+` when it is compiled in and `-` when it is not. This confirms that the toolchain and features are set up correctly and, for a default build, that ecCodes and SQLite are linked.

## Run with Docker

If you would rather not install Cassiopeia on the host, run its container image, `ghcr.io/vela-tools/cassiopeia`. The image supports `linux/amd64` and `linux/arm64`. Its entrypoint is the binary, so arguments after the image name go straight to `cassiopeia`. Unlike the release binaries, the image uses the default build and decodes GRIB1 as well as GRIB2.

```bash
docker pull ghcr.io/vela-tools/cassiopeia:latest
docker run --rm ghcr.io/vela-tools/cassiopeia:latest --version
```

To run a mapping, mount the source data and mapping into the container, then refer to them by their container paths:

```bash
docker run --rm -v "$PWD:/data:ro" -v "$PWD/out:/out" \
    ghcr.io/vela-tools/cassiopeia:latest \
    map -i /data/data.csv -m /data/mapping.json5 -o /out
```

That is the basic run. For a real job, you may also need volumes for the Smart Data Models catalog, named mappings, and configuration, plus network access to a broker. The [Docker guide](docker.md) covers those details, along with Compose and scheduling.

## Download the Smart Data Models catalog

Many of the examples validate their output against published [Smart Data Models](https://smartdatamodels.org/) schemas. Cassiopeia keeps a copy of those schemas on disk, so download the catalog once:

```bash
cassiopeia sdm download
```

The command stores the catalog in a local data directory under your platform's application-data folder. Later validation runs can use it offline. Run `cassiopeia sdm list` to inspect the catalog, or use `cassiopeia sdm search <query>` to find a model.

The catalog is optional. Cassiopeia can produce valid NGSI-LD without it, and a model you define yourself does not need a catalog entry. Download it before using the examples or the terminal interfaces, because `cassiopeia explorer` and `cassiopeia wizard` expect the catalog to be present. The [validation guide](validation.md#where-schemas-come-from) explains how stored schemas are named and resolved. The [data-model guide](data-models.md) explains when to use a published model and when to define your own.

## Next steps

- [Concepts](concepts.md): learn what Cassiopeia produces and how a record moves through the pipeline before reading the how-to guides.
- [Running Cassiopeia](running.md): use `cassiopeia map` from the command line once you know the main pieces.
- [Documentation home](index.md): find the full reading path and the reference pages.
