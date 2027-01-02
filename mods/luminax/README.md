# Luminax-H

Simple glowing blocks in every colour you like. A port of
[Satherov's mod](https://www.curseforge.com/minecraft/mc-mods/luminax) to Horizon, for Minecraft 26.4.1.

- Six blocks: a block, stairs, a slab, a wall, a pressure plate and a button.
- The wand gives them a colour and turns their light on or off. Use it on a block, or hold it in your other hand while you
  place one. A button only takes the colour while you crouch, as in the original.
- With the wand in your hand, **V** opens the colour picker and **X** turns the glow on or off. Both keys can be changed in
  Controls.

The H stands for Horizon. The original is "Luminax" by Satherov.

It is a native mod for Horizon `nightly-2026-12-29-fbf1ec3`. The server and every player need it. It has no settings.

With Framed Blocks for Horizon, a Luminax block keeps its colour and glow inside a frame. Luminax works without it too.

## Differences from the original

The codes match the rows in `PORT.md`.

- (B14) With a wand in the other hand, a button where there is no place for it isn't placed. In Java the game crashes.
- (B15) With a wand whose colour was taken away by a command, a placed block is used up. In Java the player keeps it.
- (B28) Controls has one more heading for the mod, and Config in the list of mods shows its two keys. In Java that page is empty.
- (B31) A double slab gives two slabs back. In Java only one.
- (B32) In a frame of Framed Blocks with two blocks inside, both keep their colour. In Java the second one can lose it.
- (B35) A frame with a black Luminax block inside is black as an item too. In Java that item is white.
- (B36) Grass on a frame with a Luminax block inside stays green. In Java it turns black, grey or red.
- Written but not tried in the game yet: crafting (B4) and the picker in a very small window (B26).

`PORT.md` lists every behaviour and how it was checked. `MOD.md` says which versions it was made from.
