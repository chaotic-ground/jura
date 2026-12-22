# Jura

Jura is a dependency manager for [Amber](https://github.com/amber-lang/amber).
It is being rewritten in Rust; the earlier Amber implementation is in the history and the tags.

Planned for the first release:

- Dependencies declared in `Jura.toml` by branch, tag or commit, and pinned in `Jura.lock`.
- Transitive dependencies, read from each dependency's own `Jura.toml`.
- Imports written as `github.com/owner/repo/path/file.ab` resolve the same way
  in a library's own checkout and where it is installed as a dependency.

## Installation

Download the archive for your platform from the [releases](https://github.com/chaotic-ground/jura/releases)
(Linux and macOS, x86_64 and arm64) and put `jura` on your `PATH`, or build it with
`cargo install --git https://github.com/chaotic-ground/jura`.
On Android, build it in [Termux](https://termux.dev); it reads the CA certificates of Termux's
`ca-certificates` package, or those `SSL_CERT_FILE` names.

## Usage

Declare dependencies in `Jura.toml`:

```toml
[dependencies]
"github.com/lens0021/amber-snippets" = "main"     # a branch or a tag
"github.com/owner/repo" = { tag = "v1.0.0" }     # or { branch = "…" }, { rev = "…" }
```

Import their files by the package name and the path inside it:

```ab
import { file_globstar } from "github.com/lens0021/amber-snippets/main.ab"
```

Then run:

```sh
jura init      # once: add the vendor directory and links to .gitignore
jura install   # fetch, write Jura.lock, and link
amber run main.ab
```

`jura install` fetches each package with git, reads the package's own `Jura.toml`, and pins every
commit in `Jura.lock`, which you commit. Later runs keep the locked commits.
Packages are kept in `.jurassic_park/` by host, owner, repository and commit.
Next to each file that imports a package, Jura links `github.com/owner/repo` to it,
including inside packages, so Amber finds it by the import path alone.
When two packages need different commits of a third, both are kept and Jura warns.

- `--locked` fails if `Jura.lock` is missing or would change, for CI.
- `--strict` fails if a package is needed at more than one commit.
- `--copy` copies packages instead of linking them. Links are directory junctions on Windows.

### Package version

A package can keep its version in `Jura.toml`, as a [semantic version](https://semver.org):

```toml
[package]
version = "1.2.3"
```

`jura install` writes it to `.jurassic_park/package.ab`, a module the package's code imports by a
path relative to the importing file (`../.jurassic_park/package.ab` from `src/`):

```ab
import { version } from ".jurassic_park/package.ab"

echo("my-tool {version()}")
```

`amber build` then puts the version in the script, so nothing reads `Jura.toml` when it runs.
Run `jura install` again after changing the version. A dependency's code gets its own version.
Jura 0.1 rejects a manifest with `[package]`, also in a dependency.

### Packages written for an older Amber

Amber changes between releases, so a package written for 0.4 may not compile, or may behave
differently, in a program written for 0.6.
Jura can convert such packages, from Amber 0.3 on, with
[abway](https://github.com/chaotic-ground/abway).
It is off by default; turn it on in the `Jura.toml` of the project:

```toml
[package]
amber = "0.6"      # the Amber this project is written for

[abway]
enabled = true

[abway.from]       # for packages that do not say it themselves
"github.com/owner/old-library" = "0.4"
```

`jura install` then converts every package written for an older Amber than the project's,
dependencies of dependencies included. It takes a package's version from the first of:

1. the project's `[abway.from]`;
2. `amber` in the `[package]` table of the package's `Jura.toml`;
3. the `amber` line of the package's `.tool-versions`.

A package with none of these is used as it is, with a warning.
The project's own version may also come from its `.tool-versions`.
Packages stay as fetched, and `Jura.lock` with them: the converted copies are kept beside them in
`.jurassic_park/`, and imports are linked to the copies.
The install fails if the project imports a file that abway cannot convert.

### Other commands

- `jura add github.com/owner/repo@ref` adds a dependency and installs.
  `--tag`, `--branch` or `--rev` says what the ref is; `--dev` adds it to `[dev-dependencies]`.
- `jura remove github.com/owner/repo` removes it and installs.
- `jura update [packages…]` moves packages, or all of them, to the newest commit of their refs.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.

Release binaries also contain [abway](https://github.com/chaotic-ground/abway), under the
[LGPL-3.0](https://github.com/chaotic-ground/abway/blob/main/LICENSE.md);
`Cargo.toml` names the commit of its source, and the archives include its license texts.
