# EVE Isk per Hour in Rust

A port of the core of [EVE Isk per Hour](https://github.com/EVEIPH/EVE-IPH), a
VB.NET program that is no longer maintained. It uses the original's database
unchanged.

- `crates/iph-core`: the calculations, as a library with no interface.
- `crates/iph-app`: the desktop program, built with egui.

## Running it

    cargo run --release -p iph-app

The first run offers to download the database (about 80 MB). Then update prices
on the Prices tab: the database comes without any. Settings are saved in
`profile.json` next to the database, in the user data folder
(`~/.local/share/eve-iph` on Linux). Set `EVE_IPH_DB` to use another database.

From the command line:

    cargo run --release -p iph-core --example update_prices -- <database>
    cargo run --release -p iph-core --example quote -- <database> "Rifter Blueprint" 10

## Tests

Most tests need a copy of the database and are skipped without one. They work
on temporary copies and never change the file itself.

    EVE_IPH_TEST_DB=/path/to/copy.sqlite cargo test --release

Add `-- --ignored` to also test the downloads, which use the network.

Set `EVE_IPH_SCREENSHOTS` to a folder to save pictures of each tab. This needs a
Vulkan driver but no display.

The expected results are worked out from the game's formulas. They have not been
compared with the output of the original program, which needs Windows.

## What is included

Blueprint costs, components and reactions, build or buy, T2 and T3 invention,
decryptors, facilities with rigs, reprocessing, prices, owned blueprints, skills
and the shopping list.

## What is not included yet

- EVE login. Skills, standings and owned blueprints are entered by hand.
- Converting mineral needs into ore, which the original does with a linear solver.
- Building a component because the market has too few for sale.
- Updating an existing database when CCP changes the game's data. Replacing the
  file by hand works but loses prices and owned blueprints.
- The manufacturing list, mining, datacores, industry belts, asset, job, market
  history and LP store screens.

## Differences from the original

These are deliberate, and mean results will not always match.

**Costs**

- Invention and copying fees cover every run requested. The original adds the
  share for one run.
- Fees for jobs below the first level of components are counted.
- Reaction and fuel block fees are kept for products that are not reactions.
- The estimated item value is for the job itself and is not summed over batches.
- Taxes and broker fees apply to the final product only, not to components.
- With build or buy, built components are priced at what they cost to build, so
  both cost columns agree.
- With several blueprints and build or buy, a component that is bought does not
  also add its raw materials.
- A blueprint without stored levels uses the default ME and TE from the
  settings. The original can overwrite them while calculating components.
- Building one component cannot change the facility bonuses used for the next.

**Times**

- The Fulcrum station's time bonus is applied. The original works it out and
  then does not use it.
- Component jobs are spread over production lines longest first. The original's
  routine is marked as not working.

**Kept as they were**

- An input only partly covered by leftovers is bought in full.
- In build or buy, a component with no market price is always built, since
  nothing says what buying it would cost.
