# EVE Isk per Hour, in Rust

This fork ports the core of [EVE Isk per Hour](https://github.com/EVEIPH/EVE-IPH)
to Rust. It works out what it costs to build things in EVE Online, and whether
that makes a profit: blueprints, build or buy, invention, reactions,
facilities, reprocessing, prices, a shopping list, and a manufacturing list
that finds what is worth building.

With [Rust](https://rustup.rs) 1.95 or later:

    cd rust
    cargo run --release -p iph-app

The first run offers to download the database (about 80 MB). Then press
**Update prices**, because the database comes without any.

Not everything has been ported, and some results differ from the original on
purpose. The port has not been compared with the original's output. See
[rust/PORTING.md](rust/PORTING.md) for the details.

## The original program

The VB.NET source is still here, outside the `rust` folder, and the `master`
branch is the original unchanged. Its README says:

> This program is no longer maintained. Please feel free to fork an use as you like. Thanks!
