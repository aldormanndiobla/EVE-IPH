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
decryptors, facilities with rigs, reprocessing, prices, owned blueprints, skills,
the shopping list, the manufacturing list, mining and datacores.

The manufacturing list calculates every blueprint that passes its filters and
sorts them, by ISK per hour to begin with. Double-click a row to open it on the
Blueprints tab, or right-click it for more. **Update sales** downloads what the
items shown have sold, for the sales ratio, price trend and units sold.

The Mining tab ranks ores, ice or gas by ISK per hour for a ship and its
fitting, with crystals, drones, hauling, several miners and a booster. It uses
the skills on the Skills tab, the reprocessing facility and stored prices.

The Datacores tab ranks research agents by ISK per hour, marks the best you can
use at once and adds up the ones you tick. Enter standings as they are before
skills. Prices are the stored ones or the best buy order near each agent.

## What is not included yet

- EVE login. Skills, standings and owned blueprints are entered by hand.
- Converting mineral needs into ore, which the original does with a linear solver.
- Building a component because the market has too few for sale.
- Updating an existing database when CCP changes the game's data. Replacing the
  file by hand works but loses prices and owned blueprints.
- In the manufacturing list: current market orders, items in stock and items in
  production.
- In mining: critical hits, wear on crystals, the Perseverance, mutated modules
  and burst bonuses of ships other than the Porpoise, Orca and Rorqual. The
  original has none of these either.
- The research points your current agents have saved up, which needs EVE login.
- The industry belts, asset, job, market history and LP store screens.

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

**Manufacturing list**

- Items that fit none of the original's types, such as mutaplasmids and
  filaments, appear under "Everything else". The original never shows them.
- With several decryptors compared, the best is chosen separately for buying
  components and raw materials, as in the original, but each is always listed.
- Downloading sales is a separate step that can be stopped, and covers every item
  shown. The original stops after about 300 items without saying so.
- Average daily sales are not rounded down to a whole number.
- Jobs that make components are left out of the job costs when the components are
  bought.

**Mining**

- Ship bonuses follow the skill each one names. The original uses one level for
  frigates, barges and destroyers, and one for all advanced ships.
- Any ship or module can be chosen, and missing skills are listed. The original
  hides what you cannot use.
- Sales tax and broker fees also apply to compressed ore and ore sold as mined.
- Results are hourly averages. The original rounds down to whole refining
  batches, and to whole ice cycles, each hour.
- While a ship hauls, its drones stop as well. For ice, the original adds an
  hour of drone mining to every cycle.
- A booster's drones and heavy water count once. The original multiplies them by
  the number of miners.
- Heavy water follows the core fitted to the booster and its real cycle time.
  Ship skill lowers its use, where the original raises it, and it is charged
  however the ore is sold.
- The Prospect gets its gas yield bonus.
- Drone specialization helps only drones that need the skill.
- Drones must fit in the drone bay.
- Wormholes are not included until chosen.

**Datacores**

- Sales tax and broker fees can be taken off. The original ignores them.
- The best agents are chosen only from those who will work for you, even when
  others are listed too.
- An agent's datacores have no income when their price is not known. The original
  shows a loss, the cost of collecting them.
- Local prices are downloaded when asked for and kept until the program closes.
  The original keeps them in the database.
- Research points are not rounded.
- Skills come from the Skills tab and cannot be changed for this tab alone.

**Kept as they were**

- An input only partly covered by leftovers is bought in full.
- In build or buy, a component with no market price is always built, since
  nothing says what buying it would cost.
