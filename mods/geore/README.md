# GeOre-H

Geodes that grow ores, as amethyst geodes grow amethyst. A port of
[Mrbysco and ShyNieke's mod](https://www.curseforge.com/minecraft/mc-mods/geore) to Horizon, for Minecraft 26.4.1.

- 29 ores, each with a budding block that grows buds and clusters on its sides, a block, tinted glass, a shard and a
  spyglass that colours what you see.
- Mine a cluster with a pickaxe for four shards. Smelt a shard into the ingot, gem or dust.
- Shards of other mods' metals become what those mods call that metal. Without such a mod there's nothing to smelt them
  into, and their geodes are off by default.
- `config/geore-common.toml` sets which geodes there are, how many, and how fast each ore grows. The same settings are in
  Options > Mods.

The H stands for Horizon. The original is "GeOre" by Mrbysco and ShyNieke.

It is a native mod made for one Horizon build, `nightly-2026-12-29-fbf1ec3`. It won't build on another one. The server and
every player need it.

## Differences from the original

The codes match the rows in `PORT.md`.

- (B14, B15) A blast furnace takes as long as in Java. Minecraft 26.4.1 writes blast furnace recipes with double the time, so
  tools that show recipes say 200 ticks where the original said 100.
- (B17) A 26.1.2 world and a 26.4.1 world of the same seed have their geodes in different places. Minecraft did that: it now makes
  large icicles before the mods' geodes. There are as many of them as in Java.
- (B25) A setting written as `"true"` or `"false"`, in quotes, counts as if the quotes weren't there. The original stops the
  game.
- A data pack made for the original can still use its recipe types `geore:furnace` and `geore:blasting`.
- This is GeOre 8.1.1, as in All the Mods 11. The author's own 26.4.1 version is newer and differs in places, such as what a
  piston does to a budding block.
- Every item and its name was looked at beside Java, in English. Of the other languages only a few names in Japanese.

`PORT.md` lists every behaviour and how it was checked. `MOD.md` says which versions it was made from.
