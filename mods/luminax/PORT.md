# Port: Luminax

- Original: Luminax 2.0.1+26.1.2, NeoForge, https://www.curseforge.com/minecraft/mc-mods/luminax, with SathLib 1.0.2 inside its file
- Licence: LGPL-3.0 / LGPL-3.0 -> publishable with credit, under the same licence, with its source (this pack stays private)
- Horizon pin: fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6. Each "played:" names the build it was seen on
- Shape: native, with eight changes to the game itself: placing (two), an item's saved data, a block that comes with its data (two), `/data`, players far apart, and the narrator
- Scope of this version: everything the original does. Its link with Framed Blocks (B29) only does something when that mod is there.

## Parts list

Every file of the original, at the commit in `MOD.md`, and the parts of SathLib it uses.

| Part | In the original | Covered by |
|---|---|---|
| Six blocks, the wand, the creative tab | `LXRegistry`, `LuminaxBlock`, `LuminaxStair`, `LuminaxSlab`, `LuminaxWall`, `LuminaxPressurePlate`, `LuminaxButton` | B1, B2, B3, B4 |
| Light | the six blocks' `lightLevel` | B5 |
| `getLightBlock` of the blocks | `LuminaxHolder` | not needed: the game never calls it with these arguments, so it does nothing in Java |
| What a block keeps and shows | `LuminaxBlockEntity`, `LuminaxClient` (the tint) | B6, B7, B8, B9, B10 |
| Placing with a wand | `LuminaxHolder` | B11, B12, B13, B14, B15 |
| The wand | `LuminaxWandItem`, `LXProperties` | B16, B17, B18, B19 |
| The two keys and their messages | `LuminaxClient`, `ToggleGlowing`, `SetColorPayload`, `LXLanguage`; SathLib: `SLKeybindManager`, `SLNetworkManager` | B20, B21, B22, B27 |
| The colour picker | `LXColorScreen`; SathLib: `ColorPickerScreen` | B23, B24, B25, B26 |
| Recipes, their unlocking, drops, tags | `data/provider/*` | B4 |
| Models, pictures, English names | `src/generated`, `assets/luminax` | B3, B10 |
| Framed Blocks | `compat/framedblocks/*` | B29 |
| The empty page behind Config in the list of mods | `LuminaxClient`; it has no settings | B28 |
| Lines for blocks under the pointer | SathLib: `BlockItemMixin` | not needed: Luminax's blocks have no lines. Looked at in both games |
| Loader start-up, writing of the data files | `Luminax`, `LXDataGenerator`; SathLib: `SLConfigLoader` | not needed: Horizon's own calls do this |

## Behaviour

Evidence: `observed:` `data:` `docs:` `author:` `vanilla:` `assumed:`.
Status: `todo`, `coded` (written, nothing shows the game calls it), `done` (a test fires its hook, or it was played),
`adapted` (differs from the original, or may), `blocked` (Horizon lacks something), `dropped` (left out on purpose).
Proof: `rule:test_name`, `host:test_name`, `played:BUILD what was seen`. `done` needs `host:` or `played:`;
rows without `played:` are delivered as never seen in the game.

"Both games" means: the same clicks or commands on a Java server with the original and on Horizon with ours, and the answers
compared. That was a try while building. The twin run's script (`tools/luminax/twin.py`) asks the same again and more. It was tried once
here, on one computer. The big test plays it in full.

| ID | Behaviour | Evidence | Horizon home | Proof | Status |
|---|---|---|---|---|---|
| B1 | A block, stairs, a slab, a wall, a pressure plate and a button, as hard as stone, for which you need a pickaxe | observed: original source (`ofFullCopy(STONE)`) | `horizon/block` | played:0342a42 both games: placed on stone and leaves, on six sides, and in special places: slabs together, rows of walls, corners of stairs, water. How long mining takes wasn't timed | done |
| B2 | The button stays in for 20 ticks. Players and mobs press the plate, an item doesn't. Both sound like stone | observed: original source (`BlockSetType.STONE`) | `horizon/block` | played:0342a42 both games: the button is in after a click and out 2.4 seconds later, and an item leaves the plate alone. played:fbf1ec3 both real games: a player on the plate presses it, and leaves it again. The sounds weren't listened to | done |
| B3 | The creative tab Luminax has the wand and then the six blocks | observed: original source | `horizon/creative_tab` | played:0342a42 the real game: the tab, its name and its seven things in that order. played:fbf1ec3 both real games: the same tab | done |
| B4 | Each block drops itself. Seven recipes, unlocked by what they need, and the tags for walls, slabs, stairs, buttons and plates | data: the original's files in 26.4.1's format | `data` | played:0342a42 both games: what every block drops with a hand, a pickaxe and shears. The seven recipes are there. A crafter makes all seven. played:fbf1ec3 both real games: a block made by hand in a crafting table | done |
| B5 | A block that glows gives light 15, one that doesn't gives none | observed: original source | `horizon/block`, `state_light` | played:0342a42 both games: 15 places in a closed room | done |
| B6 | Every block keeps a colour, white until it gets another | observed: original source (`LuminaxBlockEntity`) | parts `Coloured`, `Placed` | host:a_block_keeps_its_new_colour played:0342a42 both games | done |
| B7 | A changed colour is told to the blocks beside it. An observer only notices a changed glow | observed: original source (`update`) | `blocks::set_colour`, `colour_by_command` | played:0342a42 both games: an observer beside each block, five changes, and a piston that only looks again when it hears of the colour | done |
| B8 | `/data`, `/setblock`, `/fill` and saved structures give a colour from any kind of number. What the block doesn't know is forgotten | observed: original source; played in Java | mixins `given_data`, `commanded_data`, `colour_by_command` | rule:a_block_forgets_what_it_doesnt_know_and_reads_any_number played:0342a42 both games: 49 commands, structures and pistons | done |
| B9 | An item with a saved colour gives it to the placed block. A second slab in the same block keeps the first one's colour | observed: played in Java | mixins `placed_glow`, `item_data` | rule:what_was_there_is_given_back_once_and_only_in_its_place played:0342a42 both games | done |
| B10 | The blocks show their colour, with no darker sides. As items they are white | observed: original source; its models | `Tint`, `assets` | played:0342a42 both real games: the same picture from five places. played:fbf1ec3 both real games: 80 looks from two sides, and all seven in the hand | done |
| B11 | A wand in the off hand decides whether a placed block glows. One in the main hand can't place | observed: original source (`getStateForPlacement`) | mixin `placed_glow` | played:0342a42 both games: 584 placings with four wands, a stick and nothing | done |
| B12 | The same is on the player's screen before the server answers | observed: original source | mixin `shown_glow` | played:0342a42 the real game with a server that stood still: glow on, off and no wand. played:fbf1ec3 both real games with both servers standing still: glowing and white first, the colour after the answer, the same picture | done |
| B13 | A placed block gets the colour of the wand in either hand, main hand first | observed: original source (`setPlacedBy`) | part `Placed` | rule:the_main_hand_goes_before_the_off_hand played:0342a42 both games | done |
| B14 | With a wand in the off hand, a button where there is no place for it isn't placed. In Java the game crashes there. It also crashes when a command took the wand's glow away. Allowed by the pack owner (map, D106) | observed: both crashes played in the real Java game | mixin `placed_glow` | played:0342a42 30 such clicks: nothing happens. Everywhere else it places as in Java | adapted |
| B15 | With a wand whose colour a command took away, the placed block is used up. In Java placing stops halfway with an error in the log, and the player keeps the block. It is white in both. Allowed by the pack owner (map, D106) | observed: played in Java, in survival | part `Placed` | played:0342a42 both games: 3 blocks left in Java, 2 in ours | adapted |
| B16 | A wand is one to a stack, starts white and without glow, and keeps `luminax:color` and `luminax:glowing` | observed: original source | `horizon/item`, `wand.rs` | rule:a_new_wand_is_white_and_doesnt_glow_and_keeps_nothing_of_that played:0342a42 both games | done |
| B17 | Used on one of the six blocks, it gives that block its colour and glow. A button is pressed instead, unless the player crouches | observed: original source (`useOn`) | part `Wand` | played:0342a42 both games: every block and wand, crouching and not | done |
| B18 | Used on anything else nothing happens, and the hand doesn't swing | observed: original source (`FAIL`) | part `Wand` | played:0342a42 both games: nothing changes. The hand wasn't looked at | done |
| B19 | Under the pointer: `Color: #RRGGBB` in that colour and `Glowing: Enabled` or `Disabled` | observed: original source (`appendHoverText`) | `wand::lines` | played:0342a42 both real games: five wands, the same picture | done |
| B20 | X switches the glow of the held wand, and says so above the hotbar | observed: original source | `keys.rs` | host:switching_the_glow_changes_the_held_wand_and_says_so host:without_a_wand_nothing_happens played:0342a42 both games | done |
| B21 | V opens the colour picker, only with a wand in one of the hands and no other screen open | observed: original source | `keys.rs` | played:0342a42 both real games | done |
| B22 | What a player changes counts on their own screen at once, before the server answers | observed: original source (`stack.set`) | `keys.rs`, `Ahead` | host:a_change_counts_at_once_until_the_wand_is_another played:0342a42 the real game | done |
| B23 | The square gives strength and brightness, the bar the hue, three bars red, green and blue. The colour is sent when the mouse is let go | observed: SathLib's source | `picker.rs` | rule:the_square_gives_strength_and_brightness_and_picks_when_let_go rule:the_rainbow_gives_the_hue_and_a_grey_keeps_it rule:a_bar_changes_only_its_own_part rule:only_the_left_button_counts played:0342a42 both real games: 30 cases, the same picture to the dot | done |
| B24 | A colour can be typed as `#RRGGBB`, and counts with Enter or when the box is left | observed: SathLib's source | `picker.rs`, `colour.rs` | rule:typing_a_colour_and_pressing_enter rule:leaving_the_box_takes_what_is_typed_a_tick_later rule:nothing_typed_gives_the_colour_back rule:text_becomes_a_colour_as_java_reads_it played:0342a42 both real games | done |
| B25 | The box selects, copies, cuts and pastes as the game's own | vanilla: `EditBox` | `picker.rs`, `keys.rs` | rule:the_cursor_moves_and_selects played:0342a42 both real games | done |
| B26 | In a window that is too small, what sticks out can't be clicked | observed: SathLib's source | `picker.rs` | rule:a_small_window_cuts_off_what_can_be_clicked played:fbf1ec3 both real games, in windows of 500 by 300 and 330 by 250: the same picture, and a click in the square works. Clicks beyond the edge weren't tried | done |
| B27 | Controls lists the two keys under Luminax, by name | observed: original source | `keys.rs`, `register` | played:0342a42 both real games: the same names, keys and order | done |
| B28 | Two pages Horizon makes itself: Controls has one more heading with the mod's name and version, and Config in the list of mods shows the two keys. In Java that page is empty. Allowed by the pack owner (map, D106) | observed: opened in the real Java game | Horizon | played:0342a42 both real games | adapted |
| B29 | A Luminax block put in a frame of Framed Blocks keeps the colour and glow of the wand in either hand, white and dark without one. A click with the wand paints it there. Only the whole block, not the other five. Works without Framed Blocks too | observed: original source (`compat/framedblocks`); played in Java | `src/framed.rs`, only built when Framed Blocks is there | played:0342a42 both games: 108 times putting in, 99 clicks with a wand or something else, 13 frames made by a command, the arm that swings, two players, world stopped and opened again. Taking it out only with a hammer made for the try | done |
| B30 | The narrator reads the picker's title when it opens, and nothing of its parts. The world goes on behind it | observed: SathLib's source (`SLScreen.isPauseScreen`); vanilla: `Screen` | mixin `narrated`; Horizon does the second by itself | played:0342a42 the real game said "Color Picker. Use mouse cursor or Tab button to select element". Not played in Java | done |
| B31 | A double slab drops two slabs, as the game's own do. In Java only one. Allowed by the pack owner (map, D106) | data: the original's file (`dropSelf`); played in Java | `data/luminax/loot_table` | played:0342a42 both games: one in Java, two in ours. A single slab drops one in both | adapted |
| B32 | In a frame of Framed Blocks with two blocks inside, both keep their colour. In Java the second one loses it when the first is a Luminax block. Allowed by the pack owner (map, D106) | observed: original source (`LuminaxCamoContainerClientHandler`); played in Java | `src/framed.rs`; Framed Blocks draws it | played:0342a42 both real games, nine frames, pictures in the project's files. played:fbf1ec3 both real games, three frames | adapted |
| B33 | A saved structure that is put down turned or mirrored turns the stairs, walls and buttons, and leaves every block's glow and colour alone | vanilla: `StairBlock.rotate`, `WallBlock.rotate` | part `Placed` (`rotate`, `mirror`) | played:0342a42 both games: 29 blocks, turned three ways and mirrored two. played:fbf1ec3 both real games: a stair, a wall and a button, put down five ways | done |
| B34 | After a restart every block still has its colour, its glow and all that `/data` shows | vanilla: `BlockEntity.saveWithoutMetadata` | mixin `empty_parts` | played:0342a42 both games: a restart in the middle of 60 situations, and of 8 again after the repair | done |
| B35 | A frame of Framed Blocks with a black Luminax block inside is black as an item too. In Java that item is white. Allowed by the pack owner (map, D106) | observed: original source (`LuminaxCamoContainerClientHandler`); played in Java | `src/framed.rs`; Framed Blocks draws it | played:fbf1ec3 both real games, by fresh eyes: a cube and a slope in four colours | adapted |
| B36 | Grass from Framed Blocks' paint roller stays green on a frame with a Luminax block inside. In Java it turns black, grey or red. Allowed by the pack owner (map, D106) | observed: original source (`LuminaxCamoContainerClientHandler`); played in Java | `src/framed.rs`; Framed Blocks draws it | played:fbf1ec3 both real games, by fresh eyes: a cube and a slab in four colours, from two sides | adapted |

## Libraries

| Library | What this mod uses from it | Decision and reason |
|---|---|---|
| SathLib 1.0.2 | The colour picker, the names of on and off, keys and messages | Written inside this mod. Two more mods of the pack need SathLib, and can take the picker from here |

## API gaps

| Rows | What is missing | Counterpart in NeoForge or Fabric | Request |
|---|---|---|---|
| B11, B12 | What the other hand holds, when a block is placed | `BlockPlaceContext.getPlayer` | not asked: the pack is private |
| B8, B9 | A say in what a mod's block reads from the data it is given | `BlockEntity.loadAdditional` | not asked |
| B22 | Changing a held item on the player's own screen | `ItemStack.set` | not asked |
| B28 | The headings in Controls and the page behind Config | `KeyMapping.Category`, `IConfigScreenFactory` | not asked |

## Speed and threads

- A block does nothing by itself: no ticks, and nothing to do while it stands there.
- What is kept between two steps of placing is kept for each thread by itself, so regions don't meet.
- The keys and the picker are on the player's own game only, each behind a lock that nobody else holds.
- With regions on, every region's thread is told once which blocks are ours.

## Debt

| What | What goes wrong if nobody returns to it |
|---|---|
| Only one Horizon build fits | The build must be kept, or the eight changes checked again on the next one |
| B29 is built against a Framed Blocks that isn't finished | When its `CamoKind` changes, `src/framed.rs` has to change with it |
