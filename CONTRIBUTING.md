# Contributing

Bug reports and pull requests are welcome.

**Reporting a bug.** Run `lineout --selftest report.txt` and attach the file, along with
your Windows version (`winver`) and `%LOCALAPPDATA%\Lineout\lineout.log` if it exists. The
report lists your audio device names; remove them if you prefer.

**Building.** Install Rust (stable) and run:

```
cargo build --release
cargo test --workspace -- --test-threads=1
```

The tests in `crates/lineout/tests` talk to your real sound card. They restore everything
they change and never raise a volume, but you will hear your default device mute for a
moment. `cargo test -p lineout-core` runs only the platform-independent tests.

**Before you open a pull request**

- `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- New behaviour in `lineout-core` comes with a test. New Windows calls come with a
  `SAFETY` comment and, where possible, a test in `crates/lineout/tests`.
- Nothing may require administrator rights, a driver or network access. See
  [ROADMAP.md](ROADMAP.md) for what is out of scope.
