# Just Enough Items-H

Shows every item, how to make it and what it's used for. A port of
[Just Enough Items (JEI)](https://www.curseforge.com/minecraft/mc-mods/jei) to Horizon, for Minecraft 26.4.1.

- A list of everything stands right of every window with slots. The box below it searches. `@` looks for a mod, `#` for a
  tag, `$` in the tooltip, `%` for a creative tab, `^` for a color and `&` for an id.
- **R** or a click shows how something is made, **U** or the right button what it's used for.
- **A** bookmarks an ingredient or a recipe. The **+** beside a recipe moves it into the open window.
- The wrench opens the folder with the settings. With control it switches cheat mode, for those who may.
- All keys can be changed in Controls.

The H stands for Horizon. The original is "Just Enough Items" by mezz.

It is a native mod for Horizon `nightly-2026-12-29-fbf1ec3`. The server and every player need it. Settings are in
`config/jei/client/`: `jei-client.ini`, `jei-mod-id-format.ini`, `jei-colors.ini` and `jei-debug.ini`. A file is only there once
something was changed, and `config/jei/client/default/` shows them all with their first values. Each world has
`serverconfig/jei/jei-server.ini`, which says who may cheat.

## For other mods

Another mod of the pack uses it as a crate, `jei::api`. It has the same parts and names as the original's.

1. `jei = { version = "^0.1", optional = true }` under `[dependencies]` in `horizon-mod.toml`.
2. A type with `impl jei::api::Plugin`. Its functions are those of `IModPlugin`: pages, recipes, stations, moving recipes, and so on.
3. `jei::api::register_plugin(...)` in the mod's `register`.

[Linking two mods](../../docs/how-to/linking-two-mods.md) says how that works when JEI may be missing.

## Differences from the original

The codes match the rows in `PORT.md`.

- (B72) Tools in the anvil's recipes for enchanting look new. In Java they look worn out.
- (B73) What is about to be crafted in the own grid is still there after looking at a recipe. In Java it is gone.
- (B74) The server and every player need JEI. In Java a player with JEI can join a server without it.
- (B75) Big numbers of fluids always have a comma, `1,000`. In Java it follows the country of the computer.
- (B76) Controls has one more heading and writes two keys together in its own way, and Config in the list of mods shows the keys.
- (B77) The smoker and the blast furnace show 5 seconds, as in Java, though 26.4.1 writes it down another way.
- (B78) The recipes for firework stars are filled in when a crafting table is looked up. In Java they are empty boxes.
- (B79) Sorting by armor counts every piece. In Java only chestplates are sorted right.
- (B80) A click on an ingredient that can be any of a tag, such as any planks, opens the page with all of them. In Java it opens the recipe of the one that shows. Holding shift does that in ours too.
- (B81) When you share an item to the chat while things lie in a crafting table, you get those things back at once. In Java they seem gone until you close another window.
- (B82) When a server no longer hides a group of items, they are back in the list right after `/reload`. In Java they stay missing, also after joining again.
- (B83) A potion, goat horn or other item with data that you share in the chat is a proper link. In Java it is a long broken text that can't be clicked.
- (B84) In spectator mode the + button is grey: you only look. In Java it moves items, also into real furnaces and chests.

Not tried in the game yet:

- (B42) A player who sends the server wrong requests.
- (B57) Taking over settings of older versions of JEI.
- (B59) Three settings: `catchRenderErrorsEnabled`, `recipeSyncWarningEnabled` and `logSuffixTreeStats`.
- (B71) A mod that brings its own way of searching.

`PORT.md` lists every behaviour and how it was checked. `MOD.md` says which version it was made from.
