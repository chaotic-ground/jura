# Jura

Jura is a dependency manager for [Amber](https://github.com/amber-lang/amber).
It is being rewritten in Rust; the earlier Amber implementation is in the history and the tags.

Planned for the first release:

- Dependencies declared in `Jura.toml` by branch, tag or commit, and pinned in `Jura.lock`.
- Transitive dependencies, read from each dependency's own `Jura.toml`.
- Imports written as `github.com/owner/repo/path/file.ab` resolve the same way
  in a library's own checkout and where it is installed as a dependency.

## Usage

```sh
jura init
```

`jura init` adds the vendor directory and the links Jura creates to `.gitignore`.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
