# Port: Modonomicon

- Original: Modonomicon 2.26.0, NeoForge, Minecraft 26.1.2, https://modrinth.com/mod/modonomicon
- Licence: MIT / MIT, some pictures CC-BY-4.0 -> publishable (this pack stays private)
- Horizon pin: 0342a42bd8279d6d5ba4b06ef6f3271b797f5667
- Shape: native, with mixins. A library: books, structures and research are files in a data pack or a mod, other mods can write
  `use modonomicon::api`
- Scope of this version: everything the original does in the game, but for B44 to B46.

## Parts list

Every package of the original, at the commit in `MOD.md`. `common/src/main/java/com/klikli_dev/modonomicon` is left out of the names.

| Part | In the original | Covered by |
|---|---|---|
| Start-up, names, registering | `Modonomicon`, `registry`, `events`, `util` | B1, B28, B30 |
| Reading data packs, sending them to players | `data`, `data/load`, `networking/Sync*` | B1, B2, B3 |
| Books, categories, entries, commands | `book`, `book/entries` | B1 |
| Mistakes in books | `book/error` | B4 |
| Pages | `book/page`, `client/render/page` | B15 to B19 |
| Conditions | `book/conditions`, `book/conditions/context` | B22 |
| The demo book's own additions | `datagen/book/addtodemo`, `book/runtime`, `api/book/runtime` | B31, B46 |
| Items that belong to an entry | `book/associated`, `client/gui/book/associated` | B29 |
| What a player read, marked and left open | `bookstate`, `bookstate/access`, `bookstate/interaction`, `bookstate/visibility`, `bookstate/visual` | B23 |
| Opening and closing books | `client`, `client/gui`, `client/gui/book` | B8 |
| Bookmarks, search, what was unlocked last | `client/gui/book/bookmarks`, `client/gui/book/search`, `client/gui/book/recentlyunlocked` | B13 |
| Buttons | `client/gui/book/button` | B12 |
| The screen of an entry, its links | `client/gui/book/entry`, `client/gui/book/entry/linkhandler` | B7, B12 |
| Research on a page | `client/gui/book/entry/scholarship`, `scholarship` | B25 |
| The list of categories and entries | `client/gui/book/index` | B11 |
| Text with Markdown | `client/gui/book/markdown`, `client/gui/book/markdown/ext`, `client/gui/book/markdown/internal/renderer` | B5, B6 |
| The map of a category | `client/gui/book/node` | B9, B10 |
| Looks of a book | `client/gui/book/theme`, `client/gui/book/theme/defaults` | B14 |
| Pop-ups | `client/gui/toast` | B26 |
| Lines that help a book's maker | `client/debug` | B12 |
| A structure on a page | `client/render`, `client/render/fakelevel`, `client/render/pip`, `client/render/state/pip` | B19 |
| A structure in the world | `client/render/preview` | B21 |
| Commands | `command` | B27 |
| Fluids | `fluid`, `api/fluid` | B32 |
| Structures | `multiblock`, `multiblock/matcher`, `api/multiblock`, `api/stub`, `api/stub/multiblock`, `api/stub/multiblock/matcher` | B20, B33 |
| The book as an item | `item` | B28, B33 |
| Research | `research`, `research/action`, `research/data`, `research/effect`, `research/hook`, `research/hook/handlers`, `research/item`, `research/networking`, `research/stage`, `research/state`, `research/tooltip` | B24 |
| What research costs | `research/cost` | B24, B25 |
| Lecterns | `integration/LecternIntegration` | B30 |
| Recipe viewers | `integration/recipeviewer`, `integration/recipeviewer/jei`, `integration/recipeviewer/rei` | B43 |
| Messages | `networking` | B2, B23, B24 |
| Calls into the game | `mixin`, `platform`, `platform/services`, and `neo`: `mixin`, `client`, `gui`, `network`, `registry` | B8, B24, B28 |
| Settings | `neo`: `config` | B34, B41 |
| What other mods can use | `api`, `apiimpl`, `api/events` | B32, B33, B46 |
| Tools that write the files of a book | `api/datagen`, `datagen`, `gametest` | not needed in the game: they only run on a programmer's computer. The files that they made for the original's jar are in `data/` |
| Other loaders | `fabric`, `forge` | not needed: All the Mods 11 has NeoForge |

## Behaviour

Evidence: `observed:` `data:` `docs:` `author:` `vanilla:` `assumed:`.
Status: `todo`, `coded` (written, nothing shows the game calls it), `done` (a test fires its hook, or it was played),
`adapted` (differs from the original, or may), `blocked` (Horizon lacks something), `dropped` (left out on purpose).
Proof: `rule:test_name`, `host:test_name`, `played:BUILD what was seen`. "Both windows" means: the real Java game and Horizon's, next
to each other with the same data pack, pictures compared dot by dot. What that didn't cover is in `MOD.md`, "Checks".

| ID | Behaviour | Evidence | Horizon home | Proof | Status |
|---|---|---|---|---|---|
| B1 | Books, categories, entries, pages and commands come from `data/<mod>/modonomicon/books/`, with the original's fields, defaults and order | observed: original source and its answers | `model`, `json.rs`, `ids.rs`, `order.rs` | rule:a_book_is_put_together_from_its_files rule:the_originals_example_books_are_right rule:many_books_stand_as_in_java played:0.1 both windows | done |
| B2 | Everything goes to a player who joins, and to everybody after `/reload` | observed: original source | `network.rs`, `server/mod.rs` | rule:the_books_arrive_whole played:0.1 both windows, a real server, a second player who joined later | done |
| B3 | A wrong file of research or of a structure stops the whole `/reload` and everything stays as it was, and so does a file directly in `books/` | observed: seen in the real game | `server/files.rs`, `server/names.rs` | rule:wrong_files_stop_the_reload rule:what_stops_the_original_stops_ours played:0.1 both windows | done |
| B4 | A mistake in one book shows a page that says what is wrong, and leaves the other books alone | observed: original source | `model/problem.rs`, `client/room.rs` | rule:nothing_gets_lost played:0.1 both windows | done |
| B5 | Text with Markdown: headings, lists, bold, colours, underlined, links, and the original's own signs | observed: original source and its answers | `markdown.rs` | rule:trees rule:links_find_their_place played:0.1 both windows | done |
| B6 | Text breaks at the same letters, gets smaller until it fits, or goes on the next page | observed: original source and the game's own answers | `wrap.rs`, `client/words.rs`, `model/build.rs` | rule:lines_end_at_words rule:boundaries rule:a_text_gets_smaller_until_it_fits rule:a_long_text_goes_on_the_next_page played:0.1 both windows | done |
| B7 | Links to books, categories, entries, items, blocks, commands and websites, with what they say under the mouse | observed: original source | `model/link.rs`, `client/links.rs` | rule:links_find_their_place played:0.1 both windows | done |
| B8 | A book opens where it was left, closes one step at a time with Esc, and the game stands still behind it in single player | observed: original source | `client/desk.rs`, `mixins/pausing.rs` | played:0.1 both windows | done |
| B9 | The map of a category: moving, zooming, layers behind it, entries with their pictures and names, locked and unread ones | observed: original source | `client/node.rs` | played:0.1 both windows | done |
| B10 | Lines between entries, with their kinds, corners and arrows | observed: original source | `client/lines.rs` | rule:straight_and_with_corners rule:a_line_ends_at_the_parent played:0.1 both windows | done |
| B11 | The list instead of a map, and the leaflet with only one entry | observed: original source | `client/index.rs`, `client/desk.rs` | played:0.1 both windows | done |
| B12 | The open entry: two pages or one, all buttons, keyboard, what the narrator hears, F6 for a book's maker | observed: original source | `client/entry.rs`, `client/side.rs`, `client/widget.rs`, `mixins/narrating.rs` | rule:the_keyboard_goes_from_button_to_button rule:the_narrator_hears_of_the_buttons_that_work played:0.1 both windows, but nobody listened to the narrator | done |
| B13 | Search, bookmarks and what was unlocked last | observed: original source | `client/index.rs`, `marks.rs` | played:0.1 both windows | done |
| B14 | A book's own look, and the standard one for what it leaves out | observed: original source | `looks.rs`, `model/theme.rs` | rule:a_theme_uses_the_standard_pictures_for_what_it_lacks played:0.1 both windows | done |
| B15 | Pages with text, one item, pictures, or nothing | observed: original source | `client/pages.rs` | played:0.1 both windows | done |
| B16 | Pages with recipes, for every kind that the game has, and those with own slots | observed: original source | `recipes.rs`, `client/pages.rs` | rule:recipes_for_a_viewer_stand_under_each_other played:0.1 both windows | done |
| B17 | Pages with an animal that turns | observed: original source | `client/pages.rs`, `mixins/posing.rs` | rule:animals_turn_as_in_java played:0.1 both windows played:0.4 both windows | done |
| B18 | Pages with what a research step asks for, and its button | observed: original source | `client/scholar.rs`, `client/rows.rs` | played:0.1 both windows | done |
| B19 | Pages with a structure that turns, in the light and colours of Java | observed: original source | `client/stage.rs`, `engine.rs`, `mixins/{shade,model,neighbour,beside,mark,colored,waving}.rs` | rule:a_structure_is_lit_as_in_java rule:a_face_gets_the_color_of_its_place played:0.1 both windows played:0.4 both windows | done |
| B20 | Structures: both ways of writing them, seven kinds of places, four sides, is it built | observed: original source and its answers | `multiblock.rs`, `mixins/solid.rs` | rule:a_structure_stands_and_turns_as_in_java rule:a_dense_one_stands_around_its_middle rule:a_block_is_read_up_to_what_belongs_to_it played:0.1 both windows | done |
| B21 | A structure shows through in the world: follow the mouse, put it down, layer by layer, name and bar. Where one chest, sign or banner is behind another, the original has no fixed order for them (a `HashMap` by picture); ours goes from far to near | observed: original source | `client/preview.rs`, `mixins/{ghosts,place,solid}.rs` | rule:the_player_faces_a_side_as_in_java rule:a_ghost_is_as_bright_as_in_java rule:layers_come_one_after_the_other played:0.1 both windows played:0.4 both windows | done |
| B22 | Conditions decide what a player sees, and say why something is locked | observed: original source | `model/condition.rs`, `shelf.rs` | rule:what_a_player_sees_follows_the_research played:0.1 both windows | done |
| B23 | What was read, unlocked, bookmarked and left open is remembered for each player | observed: original source | `marks.rs`, `server/messages.rs` | rule:everything_comes_back_from_the_save rule:a_place_stays_until_the_server_knows_another played:0.1 both windows | done |
| B24 | Research: facts, numbers, steps with stages, what starts them, what they give, what they cost | observed: original source and its answers | `research`, `server/pay.rs` | rule:research_goes_on_by_itself_until_somebody_has_to_do_something rule:a_cost_takes_what_fits_and_leaves_enough_for_the_others rule:wrong_research_is_told played:0.1 both windows | done |
| B25 | The rows that show how far a step is, and their tooltips | observed: original source | `client/rows.rs`, `research/tooltip.rs` | rule:many_rows_share_a_line_until_it_is_full played:0.1 both windows | done |
| B26 | Pop-ups in the corner for research, one after the other | observed: original source | `client/toast.rs`, `mixins/{toast,toasts}.rs` | played:0.1 both windows | done |
| B27 | `/modonomicon reload` and `/modonomicon research ...`, with the same names, hints and answers | observed: original source | `server/commands.rs` | rule:commands_run_as_often_as_they_may rule:suggestions_start_at_any_part_of_a_name played:0.1 both windows | done |
| B28 | The book as an item: name, text, own look, opened look, places in the creative menu | observed: original source | `item.rs`, `mixins/look.rs` | rule:a_thing_is_read_as_in_a_command played:0.1 both windows | done |
| B29 | An item that a book tells about says so, and holding the key opens that page | observed: original source | `client/assoc.rs` | played:0.1 both windows | done |
| B30 | Books go on a lectern and in a bookshelf, and a book on a lectern opens there | observed: original source, seen in the real game | `server/lectern.rs` | played:0.1 both windows, a real server too played:0.4 both windows | done |
| B31 | The original's demo book gets the category, entry and page that the mod adds by itself | observed: original source | `model/demo.rs` | rule:the_demo_book_gets_what_the_original_adds played:0.1 both windows | done |
| B32 | Other mods add kinds of pages of their own, with recipes, fluids, pictures and links | observed: original source, and what Occultism and Theurgy use | `api.rs`, `client/pages.rs` | rule:another_mod_adds_a_kind_of_page played:0.1 with an example mod, only ours | done |
| B33 | Other mods ask for structures, show one in the world, and have an item of their own that is a book | observed: original source, and what Occultism and Theurgy use | `api.rs`, `item.rs` | played:0.1 with an example mod, only ours | done |
| B34 | The settings file `modonomicon-client.toml`: the same settings, limits and repairs, and changes count at once | observed: original source, seen in the real game | `client/settings.rs`, `config_file.rs` | rule:the_default_file_holds_the_originals_defaults rule:values_are_corrected_as_neoforge_does rule:a_wrong_file_is_written_anew played:0.1 both windows | done |
| B35 | On a real server the original's player never hears what is new: "recently unlocked" stays empty, a category's first entry opens again after each message of the server, and command links look unused. In ours they work as in single player | observed: seen in the real game | `client/mine.rs` | played:0.1 both windows, a real server | adapted |
| B36 | On a real server a bookmark that was taken away comes back in the original. In ours it stays away | observed: seen in the real game | `client/entry.rs` | played:0.1 both windows, a real server | adapted |
| B40 | What stops the original's game doesn't stop ours: a leaflet whose entry is wrong, a picture page without pictures, a recipe page without a recipe, a place in a structure without `display`, entries that link in a circle. Closing a book that a `/reload` took away throws the original's player off the server. A bookmark of an entry that is gone hides the bookmarks after it in the original, which its maker mended in 2.27.1. And after a `/reload` that failed, the original marks everything as unread again | observed: seen in the real game | `client/desk.rs`, `client/pages.rs`, `client/stage.rs`, `server/files.rs` | played:0.1 both windows | adapted |
| B41 | The settings stand on Horizon's page for mods: the hold time in steps of 50, the list of languages only in the file. Controls has one more heading | observed: seen in both games | `client/settings.rs` | played:0.1 ours | adapted |
| B42 | `/give` with a book that doesn't have a right name: ours gives a book that opens nothing, the original refuses | observed: seen in the real game | none: Horizon takes any value for a mod's component | played:0.1 both windows | adapted |
| B43 | Clicking an item in a book shows its recipes in JEI, its tooltip can say so, and a page can show any recipe that JEI knows | observed: original source, seen in the real game | `viewer.rs`, `client/pages.rs`, `client/grown.rs`, `client/desk.rs` | rule:recipes_for_a_viewer_stand_under_each_other rule:a_viewer_page_moves_a_lonely_second_recipe_up played:0.1 both windows, both with JEI played:0.4 both windows | done |
| B44 | A page with an ender dragon or an armor stand stays empty. In the original they turn there | observed: seen in both games | none: Horizon draws neither in a window | played:0.1 both windows | blocked |
| B45 | On a page, stone, grass, sand and other blocks with several looks show another one of them | observed: seen in both games | none: the function with that number can't be changed by a mixin | played:0.1 both windows | blocked |
| B46 | For other mods: events, changing books while the game runs, and own kinds of conditions, structure places and links | observed: original source | | | dropped |
| B47 | A few texts look different: Markdown that is written wrong in a strange way (180 of 60,000 made-up texts), and where a line breaks beside letters that are newer than Java's | observed: compared with the original's own libraries | `markdown.rs`, `wrap.rs` | rule:trees rule:boundaries | adapted |
| B48 | What was read and researched in a world of the original doesn't come along | assumed: Horizon keeps such things in another place | `marks.rs` | | adapted |
| B49 | A command with the name of a fact, step, number or book that isn't there says so. The original's own error can't be sent on a server, so there the player reads "Can't deliver chat message; check server logs:" and then the error | observed: played on both servers | `server/commands.rs` | played:0.2 both servers | adapted |
| B50 | A spectator who sneaks and right-clicks a lectern opens the book. The original lets them take it out, which spectators can't do with any other book | observed: played on both servers | `server/lectern.rs` | played:0.3 both servers | adapted |

## Libraries

| Library | What the original uses it for | Decision and reason |
|---|---|---|
| commonmark-java | Markdown | `comrak` 1.5.0, with the original's own signs added. Compared on 60,000 made-up texts |
| Gson, codecs | Reading files | `serde_json`, and own code with the same answers: `json.rs`, `ids.rs` |
| fastutil | The order of books and entries | Own code with the same order: `order.rs` |
| NeoForge's settings (night-config) | The settings file | `toml_edit`, and own code for repairs: `config_file.rs` |
| ICU, by the game | Where a line may break | `finl_unicode`, and own code: `wrap.rs` |
| Cloth Config, JEI, REI, Patchouli | All optional | Cloth Config is only for Fabric. JEI: B43. REI, the other list of recipes that the original knows, isn't in All the Mods 11 and isn't there for Horizon. A link to a Patchouli book does nothing without Patchouli, as in the original |

## API gaps

| Rows | What is missing | Counterpart in NeoForge or Fabric | Request |
|---|---|---|---|
| B8 | Pausing the game behind a mod's own screen | `Screen.isPauseScreen` | not asked |
| B19 | The light, shade and colours of blocks in a window | `PictureInPictureRenderer` | not asked |
| B19, B45 | Which look a block has in a window | `ModelBlockRenderer` with a seed | not asked |
| B20 | Whether the game counts a block as solid | `BlockState.isSolid` | not asked |
| B21 | Drawing blocks that show through in the world | `RenderLevelStageEvent` with own buffers | not asked |
| B26 | Pop-ups with a look of their own | `Toast` | not asked |
| B28 | An item whose look is read from its own data | `ItemModel` | not asked |
| B42 | A check on the value of a mod's component | `DataComponentType` with a codec | not asked |
| B44 | Ender dragons and armor stands in a window | `EntityRenderDispatcher` | not asked |

## Speed and threads

Nothing was measured in a running game yet. Books are put together once after each reload, on the first use, and shared after that.
A server only looks at what a player has when something in the inventory changes and research waits for an item.
Drawing happens on the game's own drawing thread. A structure in the world is looked at once for each picture, as in the original.

## Debt

| What | What goes wrong if nobody returns to it |
|---|---|
| The mixins fit one Horizon build only | They are checked again on the next one |
| B46 | **Look here before Neo Vitae or Witchery is built:** a mod that needs one of these four can't be finished until it is added: signals when a book opens or an entry is read, changing a book while the game runs, own kinds of conditions, own kinds of structure places and links. Occultism and Theurgy use none. Neo Vitae and Witchery weren't looked at, because we don't have a yes for them |
