# Modonomicon-H

Guide books in the game that show your progress. A port of [klikli-dev's mod](https://modrinth.com/mod/modonomicon) to Horizon, for
Minecraft 26.4.1.

- Other mods bring their books with it. By itself this mod has no book that tells something.
- A book opens with a map of entries. Read one, or do what it asks, and new ones open.
- Pages show recipes, animals and structures. A structure can also show through in the world, so you can build it there.
- Set bookmarks, search, or hold a key over an item to open the page about it.
- Books go on a lectern and in a bookshelf.

The H stands for Horizon. The original is "Modonomicon" by Kli Kli.

It is a native mod for Horizon `nightly-2026-12-29-fbf1ec3`. The server and every player need it.

## Settings

In `config/modonomicon-client.toml`, and in Options > Mods. Every player has their own.

| Setting | Values | What it does |
| --- | --- | --- |
| `enableSmoothZoom` | true, false | The map of a book zooms smoothly |
| `storeLastOpenPageWhenClosingEntry` | true, false | A closed entry opens again at the same page. Closing the whole book with Esc always keeps the page |
| `showResearchToasts` | true, false | Pop-ups when you find something out |
| `fontFallbackLocales` | languages | These use Minecraft's own letters in books. Only in the file |
| `pauseGameWhenOpen` | true, false | A single-player game stands still while a book is open |
| `showRecipeLookupHints` | true, false | An item in a book says that a click shows its recipes, for which JEI has to be there |
| `associatedItemsHoldDurationMs` | 0 to 10000 | How long to hold the key before the page about an item opens |
| `debugOverlay` | true, false | For people who make books: F6 shows lines around the parts of a page |

## For a mod that needs it

Books, structures and research are the same files as for the original, in `data/<mod>/modonomicon/`. They need no code.

For anything else, write `[dependencies] modonomicon = "^0.5"` in its `horizon-mod.toml`, and `use modonomicon::api` in its code.
`Cargo.toml` stays as it is.

| What | Start with |
| --- | --- |
| A kind of page of its own | `api::RecipePage`, and `api::add_page` in `register` |
| Drawing on that page: items, fluids, pictures, texts | `api::Pen`, and `api::art` for the pictures of the book's look |
| An item of its own that is a book | `registrar.item_part(item, api::BookItem("mod:book"))` |
| A structure: get it, is it built, which blocks | `api::multiblock` on the server, `api::multiblock_seen` in a player's game |
| Show a structure in the world | `api::show_preview`, `api::preview` |
| Open a book | `api::open_book` |

`tools/tries/modonomicon-beside-java/example` is a small mod that uses all of it.

## Differences from the original

The codes match the rows in `PORT.md`.

- (B35) On a server, "recently unlocked" lists what is new, a category's first entry opens only once, and command links look used.
  In the original that only works in single player.
- (B36) On a server, a bookmark that you take away stays away. In the original it comes back.
- (B40) A mistake in a book that stops the original's game only leaves something out here. Closing a book that
  is gone doesn't throw anyone off the server. A bookmark of a page
  that is gone doesn't hide the others. And after a `/reload` that failed, nothing is marked as unread again.
- (B41) The settings are on Horizon's own page for mods. The hold time goes in steps of 50, and the languages are only in the file.
  Controls has one more heading.
- (B42) `/give` hands out a book with a wrong name. It opens nothing. The original refuses the command.
- (B44) A page about an ender dragon or an armor stand has no picture of it.
- (B45) Stone, grass and other blocks with several looks can show another of these looks on a page.
- (B46) Left out, because none of the mods we looked at uses them: events for other mods, changing a book while the game runs, and own
  kinds of conditions, structure places and links. A mod that isn't built yet, such as Neo Vitae or Witchery, may need them.
- (B47) A few texts look different: Markdown that is written wrong in a strange way, and where a line breaks beside very new letters.
- (B48) What was read and researched in a world of the original doesn't come along.
- (B49) On a server, a command with a wrong name answers with only the error. The original puts "Can't deliver chat message; check server logs:" in front.
- (B50) A spectator who sneaks and right-clicks a lectern reads the book. In the original they take it out.

`PORT.md` lists every behaviour and how it was checked. `MOD.md` says which version it was made from.
