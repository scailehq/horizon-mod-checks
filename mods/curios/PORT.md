# Port: Curios

- Original: Curios API 15.0.1+26.1.2, NeoForge, https://www.curseforge.com/minecraft/mc-mods/curios
- Licence: LGPL-3.0-or-later -> publishable with credit and source (this pack stays private)
- Horizon pin: 0342a42bd8279d6d5ba4b06ef6f3271b797f5667
- Shape: native, with mixins and modules in the game, and a public crate that other mods of the pack call
- Scope of this version: everything the original does. The links of other mods to it are made in those mods.

## Parts list

Every file of the original, at the commit in `MOD.md`.

| Part | In the original | Covered by |
|---|---|---|
| Kinds of slots and who has them, from data packs | `CuriosSlotResources`, `SlotData`, `EntitiesData`, `SlotType`, `ISlotType`, `ISlotData`, `IEntitiesData`, `CuriosSlots`, `data/curios/curios/slots`, tag `player_like` | B1, B2, B3 |
| Kinds of slots from the settings | `CuriosConfig` (common) | B4 |
| Which item fits in which slot | `CuriosSlotTypes`, `SlotPredicate`, `SlotTypePredicate`, `CuriosTags`, `CuriosResources` | B5, B6 |
| What an entity wears and how it's kept | `CurioInventory`, `CurioInventoryCapability`, `CurioStacksHandler`, `DynamicStackHandler`, `CuriosRegistry` (attachment) | B7, B8, B9 |
| More and fewer slots | `CurioStacksHandler`, `SlotAttribute`, `SPacketSyncModifiers` | B10, B11 |
| Every tick: bonuses, putting on, taking off, telling players | `CuriosCommonEvents.tick`, `SPacketSyncStack`, `SPacketSyncData`, `SPacketSyncActiveState`, `SPacketSyncRender` | B12, B13, B14 |
| Advancement | `EquipCurioTrigger`, `CuriosTriggers`, `MixinCuriosTriggers`, `MixinCuriosTriggersEquip` | B15 |
| Dying | `CuriosCommonEvents.playerDrops`, `DropRule`, `DropRulesEvent`, `CurioDropsEvent`, server setting `keepCurios` | B16 |
| Mending | `CuriosCommonEvents.playerXPPickUp` | B17 |
| Putting on by using | `CuriosCommonEvents.curioRightClick` | B18 |
| Fortune and looting of worn things | `MixinApplyBonusCount`, `MixinEnchantedCountIncreaseFunction`, `CuriosCommonMixinHooks` | B19 |
| Endermen, piglins, powder snow and freezing | `CuriosCommonEvents.enderManAnger`, `MixinPiglinAi`, `MixinPowderSnowBlock`, `MixinLivingEntity` | B20 |
| Worn things count as had | `MixinInventory`, `MixinNbtPredicate` | B21 |
| Bonuses an item has when worn | `CurioAttributeModifiers`, `CuriosDataComponents`, `CurioAttributeModifierEvent`, `CuriosCodecs` | B22 |
| Tooltips | `CuriosTooltip`, `CuriosClientEvents.onTooltip` | B23 |
| Commands | `CuriosCommand`, `CurioArgumentType` | B24 |
| `@e[curios=...]` | `CuriosSelectorOptions`, `MixinEntitySelectorOptions` | B25 |
| The window's slots and clicks | `CuriosMenu`, `CurioSlot`, `CuriosMenuProvider`, `ICuriosMenu`, `NetworkHandler`, `CuriosServerPayloadHandler`, `CuriosClientPayloadHandler`, `CuriosClientPackets`, `CPacketOpenCurios`, `CPacketOpenVanilla`, `CPacketPage`, `CPacketToggleRender`, `CPacketToggleCosmetics`, `CPacketDestroy`, `SPacketGrabbedItem`, `SPacketPage`, `SPacketQuickMove` | B26, B27, B28, B29 |
| The window as it is drawn | `CuriosScreen`, `ICuriosScreen`, `RenderButton`, `CosmeticButton`, `PageButton`, `assets/curios/textures/gui` | B30, B31 |
| The button in the inventory and the key | `CuriosButton`, `CuriosScreenEvents`, `CuriosKeyMappings`, `CuriosClientEvents` | B32, B33 |
| Settings of the player | `CuriosClientConfig` | B34 |
| Settings of the server | `CuriosConfig` (server) | B35 |
| Things drawn on the body | `CuriosLayer`, `ICurioRenderer`, `CuriosRendererRegistry`, `CuriosClientExtensions`, `ICuriosClientExtensions`, `CuriosClientMod` | B36 |
| The way in for other mods | `CuriosApi`, `ICurio`, `ICurioItem`, `ItemizedCurioCapability`, `CuriosCapability`, `ICuriosItemHandler`, `ICurioStacksHandler`, `IDynamicStackHandler`, `SlotContext`, `SlotResult`, `ICurioSlotExtension`, `CuriosExtensions`, `RegisterCuriosExtensionsEvent`, `CuriosResourceHandler`, `CombinedCuriosResourceHandler`, `CurioCanEquipEvent`, `CurioCanUnequipEvent`, `CurioChangeEvent`, `SlotModifiersUpdatedEvent`, `SPacketBreak` | B37, B38, B39 |
| Everything sent when somebody joins, comes near, or data packs change | `CuriosCommonEvents`, `SPacketSyncCurios` | B40 |
| Texts in 18 languages and pictures of the slots | `assets/curios`, `assets/minecraft/atlases/gui.json` | B41 |
| Worlds from before Minecraft 1.13 | `MixinV1460` | B42 |
| A list of what other windows must leave free | `CuriosExclusionAreas`, `integration/jei`, `integration/rei` | not needed: both files are switched off in the original (every line is a comment) |
| `SetCurioAttributesFunction` | a loot function | not needed: the original never registers it, so no loot table can use it |
| `CuriosDataProvider` | makes data files for makers of mods | not needed: nothing of it runs in the game |
| Loader start-up and small helpers | `CuriosCommonMod`, `CuriosConstants`, `CuriosServices`, `ICuriosNetwork`, `ICuriosRegistry`, `ICuriosCodecs`, `ICuriosSlots`, `ICuriosExtensions`, `AccessorEntity` | not needed: Horizon's own calls do this |

## Behaviour

Evidence: `observed:` `data:` `docs:` `author:` `vanilla:` `assumed:`.
Status: `todo`, `coded` (written, nothing shows the game calls it), `done` (a test fires its hook, or it was played),
`adapted` (differs from the original, or may), `blocked` (Horizon lacks something), `dropped` (left out on purpose).
Proof: `rule:test_name`, `host:test_name`, `played:BUILD what was seen`. `done` needs `host:` or `played:`;
rows without `played:` are delivered as never seen in the game.

| ID | Behaviour | Evidence | Horizon home | Proof | Status |
|---|---|---|---|---|---|
| B1 | Eleven kinds of slots, each from a data file: number, order, icon, what fits. Data packs add, change, replace or switch them off by condition; the order in which files count is the original's | observed: original source | `data/curios/curios/slots`, `slots.rs`, `conditions.rs` | rule:this_mods_own_files_come_first_and_never_fewer_than_no_slots rule:replacing_forgets_what_came_before played:0342a42 both games: slots of the mod and of a data pack, `/curios list`. A file with a condition (`neoforge:conditions`), and the wrong ones: the twin run's world `conditions` | done |
| B2 | A data file says which entities have which slots, by name or by tag, and may make a slot in place. Without such a file nobody has a slot | observed: original source | `slots.rs`, `files.rs` | rule:a_file_of_entities_gives_and_makes_slots rule:replacing_an_entitys_slots played:0342a42 both games: a player, cows and armour stands | done |
| B3 | How two files about one slot are put together: most slots wins, then `add` and `remove`, lowest order, `false` wins for the window and the eye, `true` for cosmetics | observed: original source | `slots.rs` | rule:several_files_add_up rule:what_a_file_leaves_out played:0342a42 both games: two packs that both say something about ring and charm | done |
| B4 | `slots` in `curios-common.toml` changes and makes slots after the data packs | observed: original source | `settings.rs`, `slots.rs` | rule:the_setting_changes_a_slot_and_gives_it_to_players rule:a_wrong_line_in_the_setting played:0342a42 both games: three charm slots by the setting | done |
| B5 | An item fits where its tag `curios:<slot>` says, in `curio` with `curios:curio`, or where a mod's own rule says. Horizon lets no mod put files in Curios' folder, so our `curios:curio` also takes in the tag `c:curios/curio`, for mods such as Powah. Whatever fits somewhere also fits the general slot, unless the tag `curios:generic_exclusions` has it | observed: original source | `rules.rs` | played:0342a42 both games: clicks with things that fit and that don't, in ring, charm and curio | done |
| B6 | A mod and a listener can refuse putting on and taking off. A curse of binding holds it, but not in creative | observed: original source | `curio.rs` | played:0342a42 both games: curse of binding holds against every way to take it (click, shift, number key, throw, drag), creative can take it, coal refused by a listener | done |
| B7 | What is worn is kept with the entity in `curios:inventory`, with cosmetics, the eyes, the switched-off slots and the lasting extra slots | observed: original source | `inventory.rs`, `server.rs` | rule:what_is_saved_comes_back played:0342a42 both games: the saved player file, line by line | done |
| B8 | It stays after dying as far as the drop rules leave it, and after coming back from the End | observed: original source | `server.rs` `cloned` | played:0342a42 both games: dying with and without `keepInventory`, and another dimension. Coming back from the End was not tried | done |
| B9 | What is saved in a slot that no longer exists goes to the player's bag, or on the ground | observed: original source | `inventory.rs` `configure` | rule:what_no_longer_fits_comes_back_to_its_wearer played:0342a42 both games: after a reload with fewer slots | done |
| B10 | Extra slots by bonuses, for a while or lasting, in three ways of counting. Slots that go give back what was in them: in the bag, and what doesn't fit falls at the feet, for anyone, after two seconds | observed: original source | `inventory.rs`, `api.rs` | rule:modifiers_change_the_size_as_the_original_does rule:a_modifier_that_comes_again_with_another_amount_counts_twice played:0342a42 both games: more and fewer, by command and by a worn item | done |
| B11 | Armour and what is held can give slots with an attribute `curios:<slot>` | observed: original source | `server.rs` | played:0342a42 both games: a helmet gives three charm slots, they go with it, and what was in them comes back to the bag | done |
| B12 | Each tick what is worn ticks as an item in the bag and as a curio | observed: original source | `server.rs` | played:0342a42 both games: a worn compass without its lodestone. A mod's own tick was not tried | done |
| B13 | A change gives and takes bonuses, calls the item's own code, plays its sound and is told to everyone who sees the entity | observed: original source | `server.rs`, `attributes.rs` | rule:a_bonus_counts_in_its_slots_and_gets_their_name played:0342a42 both games: armour and luck come and go with the item. The sound was not listened to | done |
| B14 | A slot can be switched off: the item stays, but does nothing | observed: original source | `server.rs` | played:0342a42 both games: a worn rod switches a charm slot off and on, its bonus goes and comes, and the tooltip says Inactive | done |
| B15 | The advancement trigger `curios:equip_curio` with player, item, place and slot | observed: original source | `server.rs`, `mixins/own_trigger.rs`, `mixins/trigger_place.rs` | rule:an_advancement_asks_for_a_slot rule:an_advancement_asks_for_a_place played:0342a42 both games: five advancements, with and without item, place and slot | done |
| B16 | Dying drops what is worn, with the rules of the item, the slot, the setting `keepCurios`, `keepInventory` and the curse of vanishing | observed: original source | `events.rs` | rule:it_flies_where_the_face_looks played:0342a42 both games: dying with and without `keepInventory`. The setting `keepCurios` and the curse of vanishing were not tried again on this build | done |
| B17 | Experience orbs mend a worn thing with Mending before anything else | observed: original source | `events.rs` `experience`, mixin `mending` | played:0342a42 both games: orbs of 10 and 20 points, one in one, 100 and 5 broken, worn and held: the same data afterwards | done |
| B18 | Using an item that allows it puts it on in the first free slot, or swaps it with what is there | observed: original source | `events.rs` | played:0342a42 both games: leather used in the hand goes in the free slot, stays when both are full, and coal stays | done |
| B19 | Fortune and looting that a worn thing gives count for blocks and mobs | observed: original source | `events.rs` | played:0342a42 both games: what differs is in B49 and B50. The extra experience is the same | done |
| B20 | A worn thing can calm endermen and piglins, carry over powder snow and keep warm | observed: original source | mixins `calm_piglins`, `boots`, `never_freezes`; `events.rs` | played:0342a42 both games: endermen with and without a mask, piglins with a gold nugget and a gold block, powder snow with a feather and with leather boots, a leather helmet against freezing | done |
| B21 | What is worn counts for the game's question whether a player has an item, and for `nbt` in commands and predicates | observed: original source | mixins `has_already`, `data_asked`, `own_data_asked`, `tag_query`; `game/worn.rs` | played:0342a42 both games: `/data get`, `if data`, `nbt=` and `data modify` for players, cows, armour stands, villagers and item frames | done |
| B22 | An item can carry its own bonuses in `curios:attribute_modifiers`, for one slot, some or all | observed: original source | `attributes.rs` | rule:one_wrong_bonus_and_none_count rule:a_bonus_is_for_the_wearer_or_for_their_slots played:0342a42 both games | done |
| B23 | The tooltip says in which slots an item fits and what it gives when worn | observed: original source | `tooltip.rs` | rule:a_bonus_reads_as_in_neoforge rule:a_slot_without_a_text played:0342a42 both games: the same picture | done |
| B24 | `/curios` with list, replace, set, add, remove, clear, drop and reset, for operators, with the slot names offered | observed: original source | `commands.rs` | rule:the_list_has_javas_order rule:a_word_may_begin_after_a_line played:0342a42 both games: 34 commands from the console and from a player, the same answers but for B46 | done |
| B25 | `@e[curios={...}]` picks entities by slot, place, item and whether they wear it. Ours doesn't know the word. In the original every command with it ends in an error, so nobody can use it. Allowed by the pack owner (map, D106) | observed: played in Java, "Unexpected trailing data" for each way of writing it | none | played:0342a42 both games say no, each with its own sentence | blocked |
| B26 | The window: the inventory with its slots, the crafting grid, and the curio slots left of it, up to eight in a column and `maxSlotsPerPage` on a page | observed: original source | `view.rs`, `game/window.rs` | rule:one_column rule:two_columns rule:pages rule:the_least_columns_only_count_when_there_are_slots_for_them played:0342a42 both games: every slot clicked and dragged | done |
| B27 | Shift-click as the original does it, also to a slot on another page | observed: original source | `game/clicks.rs` | played:0342a42 both games, also to another page | done |
| B28 | Going to the window keeps what is held on the mouse, and closing it gives that back | observed: original source | `game/screen.rs`, `game/window.rs` | played:0342a42 both games | done |
| B29 | Shift-click on the cross in creative also empties the curio slots | observed: original source | mixin `creative_pressing` | played:0342a42 both games | done |
| B30 | The panel, the empty slots' pictures, their names, the eye on each slot and the button for cosmetics | observed: original source | `game/screen.rs` | rule:cosmetics played:0342a42 both games: the same picture at two screen scales, and after a reload with the window open | done |
| B31 | Pages with buttons, page number and mouse wheel | observed: original source | `game/screen.rs`, `view.rs` | rule:a_page_that_is_gone_is_empty played:0342a42 both games | done |
| B32 | A button in the inventory, in creative and in the window itself, with its place from the settings | observed: original source | `game/screen.rs` | played:0342a42 both games: four corners and shifted places, in survival and creative | done |
| B33 | The key G opens and closes the window | observed: original source | `client.rs` | played:0342a42 both games. Not while something is typed in the recipe book | done |
| B34 | `curios-client.toml`: the button on or off, its corner and its shift | observed: original source | `client.toml`, `settings.rs` | rule:the_first_files_are_right rule:wrong_values_become_right_ones played:0342a42 both games: the same file, and a change counts while playing | done |
| B35 | `curios-server.toml`: `keepCurios`, `minimumColumns`, `maxSlotsPerPage` | observed: original source | `server.toml`, `settings.rs` | rule:the_first_files_are_right played:0342a42 both games: more pages with fewer slots on each | done |
| B36 | Mods draw what is worn on the body and on the own arm. Cosmetics are drawn in its place, and the eye hides it. A mod that makes items look like others can pick another item's drawing for the body, as Transmog does in Java by changing `CuriosLayer` | observed: original source | `drawing.rs` | rule:a_cosmetic_hides_what_is_worn_and_shows_with_a_closed_eye rule:another_mod_can_pick_the_drawing_for_the_body played:0342a42 both games, with a small test mod: from all sides, sneaking, invisible, with wings, the left and the right arm. A villager, a zombie and a cow too. Other players were not tried. The two ready-made drawers for other mods, `ICurioRenderer.ModelRender` and `HumanoidRender`, aren't there: a mod of ours that needs one draws it itself | done |
| B37 | Other mods ask what somebody wears, find an item, change a slot, and add or take slots | observed: original source | `api.rs` | rule:what_is_saved_for_elsewhere_comes_back played:0342a42 A test mod asks and changes through it, the same as one in Java | done |
| B38 | Other mods give an item its behaviour when worn, a slot its own tooltip, and a rule for what fits | observed: original source | `curio.rs`, `rules.rs`, `looks.rs` | played:0342a42 both games, with a small test mod: Fortune, a mask, slots, luck, and a slot that shows something else. A rule for what fits was not tried | done |
| B39 | Other mods hear and can change: putting on, taking off, changes, drops, drop rules, bonuses and changed slots. A broken curio shows its break to everyone near | observed: original source | `curio.rs` | played:0342a42 both games: a test mod prints everything it hears, 17 steps, the same words in the same order. The break of a broken curio was not tried | coded |
| B40 | Everybody hears all of it on joining, on coming near, and after `/reload` | observed: original source | `net.rs`, `lib.rs` | rule:saved_data_arrives_as_it_was rule:the_kinds_of_slots_arrive_as_they_were played:0342a42 both games: joining, `/reload`, another dimension. What a second player sees was not tried | done |
| B41 | Texts in 18 languages and the pictures | observed: original source | `assets` | played:0342a42 both games: English. The other languages are the original's files | done |
| B42 | What was worn in a world from the original mod is still worn in ours, with old names of items changed to today's. Ours starts with empty slots there. Allowed by the pack owner (map, D106) | observed: original source (`MixinV1460`) | none | Not tried: no world was carried over | blocked |
| B43 | What is in the crafting squares when the window closes goes back to the bag. The original loses it. Allowed by the pack owner (map, D106) | observed: seen in the real Java game, 8 logs gone | `src/game/window.rs` `closing` | played:0342a42 the same clicks beside Java, logs back in the bag | adapted |
| B44 | A worn item that carries extra slots in its own `curios:attribute_modifiers` stays after leaving and joining. The original leaves it out of the save. Allowed by the pack owner (map, D106) | observed: seen in the real Java server, "Failed to append value" in its log | `src/inventory.rs` | played:0342a42 the same steps beside Java, the item was still worn | adapted |
| B45 | Clicking a button of the window with something held keeps it held. The original throws it on the ground. Allowed by the pack owner (map, D106) | observed: seen in the real Java game, 5 diamonds on the ground | `src/game/screen.rs` `press` | played:0342a42 the same clicks beside Java, nothing fell | adapted |
| B46 | `/curios set` answers with the number of slots. The original sends a text that can't be delivered, and the console gets an inside name. Allowed by the pack owner (map, D106) | observed: seen in the real Java game | `src/commands.rs` | played:0342a42 the same command beside Java, "set to 14 slots" | adapted |
| B47 | The eyes go away with their slots while the recipe book is open. In the original they float over the book, or over the player after it closes. Allowed by the pack owner (map, D106) | observed: seen in the real Java game | `src/game/screen.rs` `eyes` | played:0342a42 the book opened and closed beside Java, dots only beside their slots | adapted |
| B48 | Slots given or taken after `/curios reset` show at once. In the original only after the next reload. Allowed by the pack owner (map, D106) | observed: seen in the real Java game, 12 more rings and none came until `/reload` | `src/server.rs` `reset` | played:0342a42 the same commands beside Java, the slots were there at once | adapted |
| B49 | Fortune that a worn thing gives makes blocks drop more. In Java it only gives more experience, because the maker's change no longer fits this Minecraft version. Allowed by the pack owner (map, D106) | observed: played in Java: 30 ores gave 24 worn, 19 without, 121 held | `events.rs` | played:0342a42 both games: 126 worn in ours | adapted |
| B50 | Looting that a worn thing gives makes mobs drop more. In Java it does nothing. Allowed by the pack owner (map, D106) | observed: played in Java: 60 spiders gave 68 strings worn, 51 without | `events.rs` | played:0342a42 both games: 212 worn in ours | adapted |
| B51 | A mistake in a slot file or in the setting `slots` is told in the log, and the rest counts. In Java the server doesn't start with a file outside a folder, a setting without a value, an icon that can't be a name, or `replace` for somebody without slots. Allowed by the pack owner (map, D106) | observed: played on the real Java server, five mistakes | `files.rs`, `slots.rs` | played:0342a42 both games: the same five mistakes. A slot people wear something in was broken four ways, with `/reload` and a new start: what is worn goes to the bag, as in Java, nothing is lost | adapted |
| B52 | A wrongly written `curios:attribute_modifiers` on an item counts for nothing, and a right one stays written as it was. Java refuses the item, and writes it in its long form. Allowed by the pack owner (map, D106) | observed: played in Java | `attributes.rs` | played:0342a42 both games: `/give` with a wrong part | adapted |
| B53 | `/curios` works in a function of a data pack. In Java no function with a slot's name in it ever loads, because it is read before there are slots. Allowed by the pack owner (map, D106) | observed: played on the real Java server, also after `/reload` | `commands.rs` `parse` | played:0342a42 both games: a function with `/curios replace ring` | adapted |
| B54 | While a slot's name that doesn't exist is typed in a command, the chat stays coloured. In Java it turns red with "Unknown curio slot type". After Enter both say the same. Allowed by the pack owner (map, D106) | observed: played in Java | Horizon's chat box | played:0342a42 both games | adapted |
| B55 | Two pages Horizon makes itself: Controls has one more heading with the mod's name and version, and Config in the list of mods shows the key. In Java that button is off. Allowed by the pack owner (map, D106) | observed: opened in the real Java game | Horizon | played:0342a42 both games: opened both pages | adapted |
| B56 | Dying while wearing an item that carries its own extra slots is dying as always. In Java the player can't come back. Allowed by the pack owner (map, D106) | observed: played in Java | `inventory.rs` | played:0342a42 both games | adapted |
| B57 | Something worn by an armour stand is drawn in Java and not in ours. It is worn all the same. Allowed by the pack owner (map, D106) | observed: seen in both real games, a gold block above a stand | `drawing.rs` `add_layers` | played:0342a42 both games: a villager, a zombie and a cow show it, the stand doesn't | adapted |
| B58 | An item that falls out because its own slot is taken away takes all the slots it gave along. In the original those of another kind stay. Allowed by the pack owner (map, D106) | observed: played in Java: a ring with two charm slots | `server.rs` `settle` | played:0342a42 both games: the same steps, the charm slots went and what was in them came to the bag | adapted |
| B59 | What is in a cosmetic slot goes to the bag when the slot goes. In the original it is gone. Allowed by the pack owner (map, D106) | observed: played in Java | `server.rs` `settle` | played:0342a42 both games: a diamond in the second cosmetic ring slot | adapted |
| B60 | What another mod saved and gives back never doubles or loses something: where something is worn by now, the saved item goes to the wearer. The original gives the worn one a second time and loses the saved one. Allowed by the pack owner (map, D106) | observed: original source, not played | `inventory.rs` `load_items` | rule:what_is_saved_for_elsewhere_comes_back Not tried with another mod | adapted |
| B61 | What is worn in slots that another worn item or a command gives stays there after coming back, after `/reload` and after a new start of the server. In the original it goes to the bag each time. Allowed by the pack owner (map, D106) | observed: played in Java, coming back and `/reload` | `inventory.rs` `configure` | rule:what_no_longer_fits_comes_back_to_its_wearer played:0342a42 both games: three charms, two of them in given slots, all three ways | adapted |
| B62 | A bonus of the kind `add_multiplied_total` for slots adds 1 first, as everywhere in Minecraft: 0.5 is half as many again. In the original it halves them, and 1 changes nothing. Allowed by the pack owner (map, D106) | observed: played in Java | `inventory.rs` `wanted` | rule:modifiers_change_the_size_as_the_original_does played:0342a42 both games: 1 on one slot gave two, 0.5 on two gave three | adapted |
| B63 | `/curios reset` takes the bonuses of what it deletes. In the original they stay. Allowed by the pack owner (map, D106) | observed: played in Java: 3 luck stayed | `server.rs` `reset` | played:0342a42 both games: the luck was gone | adapted |
| B64 | Worn Mending uses one of the balls of a merged orb at a time, as held Mending does. In the original all are gone and one repairs. Allowed by the pack owner (map, D106) | observed: played in Java: ten balls of 10 points | `events.rs` `experience`, mixin `mending` | played:0342a42 both games: 100 and 5 broken, worn and held: worn gives the same as held | adapted |
| B65 | The heading of the key says "Curios", in the player's language. In the original it is a raw code. Allowed by the pack owner (map, D106) | observed: seen in Java | `lib.rs` | played:0342a42 both games: opened Key Binds | adapted |
| B66 | A bonus for several kinds of slots counts in each of them. In the original it never counts. Allowed by the pack owner (map, D106) | observed: played in Java | `attributes.rs` `matches` | rule:a_bonus_counts_in_its_slots_and_gets_their_name played:0342a42 both games: luck for a ring or a charm, worn as a ring | adapted |
| B67 | A mask calms every enderman that looks. In the original only the first of each tick. Allowed by the pack owner (map, D106) | observed: played in Java | `events.rs` `enderman` | played:0342a42 both games: three endermen at once, four times: in Java the last one got angry each time, in ours none did | adapted |
| B68 | With `renderCurios` off nothing that is worn is drawn, on the body and on the own arm. In the original nothing reads the setting. Allowed by the pack owner (map, D106) | observed: played in Java | `drawing.rs`, `settings.rs` | played:0342a42 both games: a diamond and a gold block, on the body and on the own arm, off and on again while playing | adapted |
| B69 | `/curios replace` with slot -1 says that the number is too low, in Minecraft's own words. In the original "An unexpected error occurred". Allowed by the pack owner (map, D106) | observed: played in Java | `commands.rs` | played:0342a42 both games: the command | adapted |
| B70 | When a change to the slot files sends what is worn to the bag, its bonuses go too. In the original they stay until its wearer leaves. Allowed by the pack owner (map, D106) | observed: played in Java: 3 luck stayed | `server.rs` `configure`, `attributes.rs` `from_slot` | played:0342a42 both games: a ring slot less, and a kind of slot that went. Only in ours: a tag without the item, and players without rings | adapted |
| B71 | A mob that wears something to walk on powder snow sinks into it. In the original it stays on top, as a player does in both. Mobs only have slots when a data pack or another mod gives them some. Allowed by the pack owner (map, D106) | observed: played in Java with zombies | none: Horizon asks no mod about a mob (`src/mixins/`) | played:0342a42 both games, a zombie with the thing and one without | adapted |
| B72 | A slot without an `icon`, of a data pack or of the setting `slots`, is simply empty. In the original it shows the purple and black square of a missing picture: its general icon isn't where the game looks for it. Allowed by the pack owner (map, D106) | observed: seen in the real Java window | `slots.rs` `GENERIC_ICON` | played:fbf1ec3 both windows side by side, by the fresh eyes | adapted |
| B73 | A mob that wears something warm, such as leather boots, freezes in powder snow. In the original it stays warm, as a player does in both. Allowed by the pack owner (map, D106) | observed: played in Java with a cow in leather boots, by the fresh eyes | none: Horizon asks no mod about a mob | played:fbf1ec3 both games, by the fresh eyes: 0 in Java, 140 in ours | adapted |

## Libraries

| Library | What this mod uses from it | Decision and reason |
|---|---|---|
| JEI, REI (optional) | Would keep their lists off the panel | Nothing to do: the original has both switched off |

## API gaps

| Rows | What is missing | Counterpart in NeoForge or Fabric | Request |
|---|---|---|---|
| B25 | A new word between the brackets of `@e` | `EntitySelectorOptions` | not asked: the pack is private |
| B52 | A say in whether a mod's part of an item is right | `DataComponentType.codec` | not asked |
| B54 | A word in a command that the chat box checks by itself | `ArgumentType.parse` on the player's side | not asked |
| B26 to B31 | A window with slots of its own beside the inventory | `AbstractContainerMenu` | not asked |
| B21 | What a command reads of a player | `NbtPredicate` | not asked |
| B71, B73 | A say in whether a mob walks on powder snow, and freezes | `PowderSnowBlock.canEntityWalkOnPowderSnow`, `IItemExtension.canWalkOnPowderedSnow` | not asked |
| B22 | `registry_entry` for an attribute that a mod adds: it says there is none | `BuiltInRegistries.ATTRIBUTE` | not asked: ours reads what mods declare (`attributes.rs` `added`) |
| B1 | Whether a data file with a condition counts: `context.list()` names all of them | `ConditionalOps` | not asked: ours reads the conditions itself |
| B57 | A layer on an armour stand | `EntityRenderersEvent.AddLayers` | not asked |
| B55 | The headings in Controls and the page behind Config | `KeyMapping.Category` | not asked |

## Speed and threads

- Only who has slots is looked at in each tick. What somebody wears is compared with what it was, and nothing is sent when
  it is the same.
- What everybody wears is in one list for the whole server, behind a lock that is held for a moment. With regions on this is
  where regions meet.
- A command for a player that another region holds is kept for that player's own next tick (`soon` in `src/server.rs`), because only
  their region can change what they wear. The answer in the chat comes right away, so it says what was asked, not yet what happened.
- Which world a player is in is looked at in their own tick. Horizon's event for it gets lost when regions are on.
- The window makes its slots anew only when something in them changes.
- A mob with slots is only looked up when something about it changed or something it wears does a thing each tick.
- The speed check compares both games with many mobs, with slots and without. What a player's own slots cost isn't in it.

## Debt

| What | What goes wrong if nobody returns to it |
|---|---|
| The mixins and modules fit one Horizon build only | The build must be kept, or they are checked again on the next one |
