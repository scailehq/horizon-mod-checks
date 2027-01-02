# Port: GeOre

- Original: GeOre 8.1.1, NeoForge, https://www.curseforge.com/minecraft/mc-mods/geore
- Licence: MIT / MIT -> publishable (this pack stays private)
- Horizon pin: fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6
- Shape: native, with thirteen mixins: recipes, the recipe book, geodes and data packs, pistons, the spyglass, and players far apart
- Scope of this version: everything the original does.

## Parts list

Every file of the original, at the commit in `MOD.md`.

| Part | In the original | Covered by |
|---|---|---|
| 203 blocks and 58 items of 29 ores, the creative tab | `GeOreBlockReg`, `GeOreRegistry` | B1, B2, B3, B21 |
| Growing | `BuddingGeoreBlock` | B4, B5, B6 |
| Pistons and carrying off | `BuddingGeoreBlock`, `DatapackHandler`, `movable_geore` | B7, B8, B9 |
| Fuel | `CoalShardItem` | B10 |
| Spyglasses | `GeoreSpyglassItem`, `PlayerMixin`, `SpyglassHandler` | B11, B12 |
| Recipes that give a tag's first item | `TagFurnaceRecipe`, `TagBlastingRecipe`, `GeOreRecipes` | B14, B15, B16 |
| Geodes and budding ancient debris | `features/*`, `worldgen/ConfigurableRarityFilter`, `modifier/AddConfigFeatureBiomeModifier`, `GeOreModifiers`, `data/geore/worldgen`, `data/geore/neoforge/biome_modifier` | B17, B18, B26 |
| Settings | `GeOreConfig` | B19, B20 |
| Recipes, their unlocking, loot, tags | `data/*` | B3, B13, B16 |
| Models, pictures, languages | `assets/geore` | B21 |
| Loader start-up, writing of the data files | `GeOre`, `Reference`, `datagen/*` | not needed |
| Spyglass colour: the layer over the screen, and looking through | `registerGuiLayer`, `isScoping` | B11, B12 |
| Events it listens to | `setup`, `AddPackFindersEvent`, `ModConfigEvent.Loading`, `ModConfigEvent.Reloading` | B8, B19, B20 |

## Behaviour

Evidence: `observed:` `data:` `docs:` `author:` `vanilla:` `assumed:`.
Status: `todo`, `coded` (written, nothing shows the game calls it), `done` (a test fires its hook, or it was played),
`adapted` (differs from the original, or may), `blocked` (Horizon lacks something), `dropped` (left out on purpose).
Proof: `rule:test_name`, `host:test_name`, `played:BUILD what was seen`. `done` needs `host:` or `played:`;
rows without `played:` are delivered as never seen in the game.

| ID | Behaviour | Evidence | Horizon home | Proof | Status |
|---|---|---|---|---|---|
| B1 | Each ore has a block, a budding block, three sizes of bud, a cluster, tinted glass, a shard and a spyglass | observed: original source | `horizon/block`, `horizon/item` | played:0342a42 twin run, the same as Java: every block | done |
| B2 | They are as hard, heavy and bright as amethyst's: light 1, 2, 4 and 5. Buds of every size sound like a cluster; the game's own have sounds by size. Tinted glass lets no light through | observed: original source (`ofFullCopy`) | `horizon/block` | rule:every_bud_sounds_like_a_cluster played:0342a42 twin run, the same as Java: how brightly each shines; tinted glass keeps light out | done |
| B3 | A cluster gives 4 shards with a pickaxe and 2 without, ancient debris always 1; silk touch gives the block. Budding blocks give nothing | data: the original's loot tables in 26.4.1's format | `data/geore/loot_table` | played:0342a42 twin run, the same as Java: what every kind drops, with six tools | done |
| B4 | On a random tick, one time in five times the ore's growth rate, one of the six sides grows a step: small, medium, large, cluster | observed: original source | part `Budding` | played:0342a42 twin run, the same as Java: grown on every side; `tools/geore/growth.py`: as many buds as in Java at five growth rates | done |
| B5 | It grows in air and in full water, also falling water, and a bud there holds water only where the water stands still. Nothing else gives way | observed: original source | part `Budding` | played:0342a42 twin run, the same as Java: under water; beside running water; what stands beside | done |
| B6 | Only its own bud, facing away from it, grows on | observed: original source | part `Budding` | played:0342a42 twin run, the same as Java: what stands beside budding coal, ancient debris and unobtainium | done |
| B7 | Pistons break a budding block. With `disablePistonPushForBuddingGeOre` they can't move it at all | observed: original source | part `Budding`, `horizon/block` | played:0342a42 twin run, the same as Java: pushed by a piston, both ways | done |
| B8 | Other mods may not carry budding blocks off (`c:relocation_not_supported`), unless `disableImmovability` is on | data: the original's tags and its `movable_geore` pack | tags, `add_pack_finders` | played:0342a42 twin run, the same as Java: who may carry them off, both ways | done |
| B9 | Create's machines may not either (`create:non_movable`) | data: the original's tag | `data_pack_files` | played:0342a42 twin run, the same as Java: who may carry budding blocks off | done |
| B10 | A coal shard burns 800 ticks | observed: original source | `cooking_fuel` | played:0342a42 twin run, the same as Java: burned in a furnace, blast furnace and smoker | done |
| B11 | A spyglass is used as the game's own, for up to 1200 ticks, with its sounds, and counts as used | observed: original source; vanilla: `SpyglassItem` | part `Spyglass` | played:0342a42 twin run, the same as Java: looking through a spyglass | done |
| B12 | The ore's colour lies over what you see through the spyglass, under its black frame, in first person only, as strong as `spyglassIntensity`. F1 hides it | observed: original source (`registerBelowAll`) | mixin `spyglass_colour` | rule:the_overlay_is_as_strong_as_the_setting played:0342a42 the real game: the frame stays black, the picture is coloured, nothing with F1 or F5 | done |
| B13 | Blocks, glass and spyglasses are crafted; blocks and shards don't turn back | data: files identical to the original's | `data/geore/recipe` | played:0342a42 twin run, the same as Java: crafted | done |
| B14 | Shards of the game's own ores melt into the ingot, gem or dust, in 200 ticks in a furnace and 100 in a blast furnace | data: the original's files, with the blast furnace's time doubled as 26.4.1 wants it | `data/geore/recipe` | played:0342a42 twin run, the same as Java: in a furnace, blast furnace and smoker | done |
| B15 | Shards of other mods' ores melt into the first item of a tag such as `c:ingots/tin`, in the order of the packs, or not at all while the tag is empty. A world's data pack can add to the tag, also while playing | observed: original source (`TagFurnaceRecipe`) | mixins `world_recipes`, `first_recipes`, `tags_folder` | rule:a_recipe_gives_the_first_item_of_its_tag played:0342a42 twin run, the same as Java: with other mods' metals, there from the start and added while playing | done |
| B16 | Getting a shard unlocks its recipes, for other mods' ores only when the tag has something | data: the original's advancements | `data/geore/advancement`, `fill_in` | rule:a_recipe_is_only_unlocked_when_its_tag_has_something played:0342a42 twin run, the same as Java: recipe book | done |
| B17 | Geodes of each ore grow in the Overworld, quartz also in the Nether, allthemodium in the deep dark, and budding ancient debris in the Nether | observed: original source, its worldgen files | `register_geodes`, `data/geore/worldgen` | played:0342a42 `tools/geore/geodes.py`: the same land made in both games, every block compared | done |
| B18 | How often, by the ore's spawn rate | observed: original source (`ConfigurableRarityFilter`) | `Rarity` | played:0342a42 `tools/geore/geodes.py`, with all geodes on and five times as many | done |
| B19 | The settings files are the original's, comments and all, and a wrong file is put right as NeoForge does, with a back-up | observed: the files Java leaves behind | `settings.rs`, `config_file.rs` | rule:the_files_are_read_while_the_game_starts played:0342a42 22 of 23 wrongly written files end word for word as in Java, the other is B25; the page changes one value and leaves the rest | done |
| B20 | A switch for an ore's geodes counts when a world opens | observed: original source | mixins `grown_ground`, `known_biomes` | played:0342a42 the real game: tin switched on and coal off at the title screen, then a new world had tin geodes and no coal ones | done |
| B21 | Looks, names, tooltips and the creative tab | data: files identical to the original's | `assets`, `horizon/creative_tab` | rule:the_page_has_words_in_every_language rule:nothing_names_what_is_missing played:0342a42 the real game: 261 things in the original's order, nine kinds of blocks looked at, not every one | done |
| B22 | `disablePistonPushForBuddingGeOre` counts at once | observed: original source | mixins `pistons_after_file`, `pistons_after_page` | played:0342a42 the real game: a piston crushed a budding block, not with the setting on, and again after it was off | done |
| B24 | The recipe book lists the furnace recipes of B15 under the blast furnace | observed: original source (`TagFurnaceRecipe`) | mixins `own_book`, `sent_book` | rule:the_recipe_book_lists_its_furnace_recipes_under_the_blast_furnace played:0342a42 the real game's recipe book | done |
| B25 | A yes or no written in quotes counts: "true" is on and "false" is off. In Java the game stops as soon as it needs that setting. Any other word becomes the default, as in Java. Allowed by the pack owner (map, D107) | observed: Java's ClassCastException with a geode's switch, `disableImmovability` and `disablePistonPushForBuddingGeOre` | `settings.rs` (`read`) | rule:unusable_values_are_corrected_in_the_file | adapted |
| B26 | A world's data pack can put another file in the place of a geode's `neoforge/biome_modifier` file, leave it out with a filter or a condition, or add files of the type `geore:add_config_features` of its own | observed: original source (`AddConfigFeatureBiomeModifier`) | `growing.rs`, mixins `opened_packs`, `chosen_packs` | played:fbf1ec3 `tools/geore/geodes.py --pack`: the same land with such a pack in both games, every block compared | done |

## Libraries

| Library | What this mod uses from it | Decision and reason |
|---|---|---|
| toml_edit 0.25 | Reads and rewrites the settings files without losing their comments | A registry crate: a native mod may use one |

## API gaps

| Rows | What is missing | Counterpart in NeoForge or Fabric | Request |
|---|---|---|---|
| B15 | A recipe type of a mod's own for furnaces, or a tag as a result | `RecipeSerializer` | not asked: the pack is private |
| B16 | `neoforge:tag_empty` in an advancement: up to `0342a42` Horizon always left the file out. In `fbf1ec3` that looks repaired (`MOD.md`). Not tried without our own way, which still works | `TagEmptyCondition` | not asked |
| B26 | Horizon reads biome modifiers only from mods, never from a world's data pack. Ours reads those that are about its own geodes; plain ones (`neoforge:add_features` and so on) in a world's pack still do nothing. `neoforge:none` isn't tried: Java 26.1.2 doesn't know it and refuses the world | `BiomeModifier` | not asked |

## Speed and threads

- The settings are numbers kept without a lock. They are written while a config is read and by the settings page, and read
  everywhere else, so every region can use them at the same time.
- Growing looks at one block and changes at most one, right beside the budding block.
- A geode is decided by the chunk's own random numbers, so it doesn't matter which thread makes the chunk.

## Debt

| What | What goes wrong if nobody returns to it |
|---|---|
| Only one Horizon build fits | The build must be kept, or the thirteen mixins checked again on the next one |
| Blast furnace times are doubled for 26.4.1 | A data pack that uses `geore:blasting` gets the same doubling. If a later Minecraft changes the fuel again, both must follow |
