# Changelog

## [0.3.0](https://github.com/chaotic-ground/jura/compare/v0.2.0...v0.3.0) (2026-12-22)


### Features

* convert dependencies written for an older Amber ([#25](https://github.com/chaotic-ground/jura/issues/25)) ([1d9cc9c](https://github.com/chaotic-ground/jura/commit/1d9cc9c1ab1a4c0d79e76634cca20f28170318a0))


### Bugfixes

* fetch over HTTPS on Android (Termux) ([#23](https://github.com/chaotic-ground/jura/issues/23)) ([3ac53ba](https://github.com/chaotic-ground/jura/commit/3ac53ba4b8a1ed8adcdb41542aca429097641fe6))

## [0.2.0](https://github.com/chaotic-ground/jura/compare/v0.1.1...v0.2.0) (2026-12-22)


### Features

* let a package's code read its version from Jura.toml ([#21](https://github.com/chaotic-ground/jura/issues/21)) ([36e86b0](https://github.com/chaotic-ground/jura/commit/36e86b058349a8051bcf874a17cce7d83782b44b))

## [0.1.1](https://github.com/chaotic-ground/jura/compare/v0.1.0...v0.1.1) (2026-12-21)


### Bugfixes

* link relative imports from their real directory ([#16](https://github.com/chaotic-ground/jura/issues/16)) ([9864eec](https://github.com/chaotic-ground/jura/commit/9864eecbffd8f710fffc35fdd55f1cc19030d70a))

## 0.1.0 (2026-12-20)


### ⚠ BREAKING CHANGES

* start the Rust rewrite with `jura init` ([#1](https://github.com/chaotic-ground/jura/issues/1))

### Features

* add `jura add`, `jura remove` and `jura update` ([#9](https://github.com/chaotic-ground/jura/issues/9)) ([520d34d](https://github.com/chaotic-ground/jura/commit/520d34db216c9753a6780269b77e069fe23aed12))
* add `jura install`, linking packages where they are imported ([#8](https://github.com/chaotic-ground/jura/issues/8)) ([2b1945a](https://github.com/chaotic-ground/jura/commit/2b1945a8fb187cdaea18ffc83abda872647dd2b7))
* fetch packages with gix and resolve the dependency graph ([#7](https://github.com/chaotic-ground/jura/issues/7)) ([43ed908](https://github.com/chaotic-ground/jura/commit/43ed908c75b756bad77fb9d036cfcde121b1665d))
* find package imports with tree-sitter-amber ([#3](https://github.com/chaotic-ground/jura/issues/3)) ([720b8c8](https://github.com/chaotic-ground/jura/commit/720b8c8a4efc387e215b6cd1363b41f8e6c1c3fa))
* read `Jura.toml` and read and write `Jura.lock` ([#2](https://github.com/chaotic-ground/jura/issues/2)) ([98e6e18](https://github.com/chaotic-ground/jura/commit/98e6e1820d55877f59692bf9e2b55abb27dd1ed4))
* start the Rust rewrite with `jura init` ([#1](https://github.com/chaotic-ground/jura/issues/1)) ([0beec0b](https://github.com/chaotic-ground/jura/commit/0beec0b4b9700bacb183e17f1d8dd6a4c431dd0a))


### Bugfixes

* symlink target should not have version ([#9](https://github.com/chaotic-ground/jura/issues/9)) ([704b21e](https://github.com/chaotic-ground/jura/commit/704b21ef24f2bb1a456ac10d583c8bd45d2ce4fd))
