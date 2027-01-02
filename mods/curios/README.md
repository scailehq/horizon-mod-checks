# Curios-H

Extra slots to wear rings, belts, necklaces and charms. A port of
[Curios API](https://www.curseforge.com/minecraft/mc-mods/curios) to Horizon, for Minecraft 26.4.1.

- It adds nothing to wear by itself. Other mods and data packs bring the items, and say which slots a player has.
- **G**, or the small button in the inventory, opens the window with the slots. The key can be changed in Controls.
- The dot beside a slot shows or hides what is worn there. Some slots have a second one, only for looks.
- `/curios` gives, takes, fills and empties slots.
- Data packs use the same files as the original: `data/<name>/curios/slots` and `data/<name>/curios/entities`.

The H stands for Horizon. The original is "Curios API" by Illusive Soulworks (TheIllusiveC4).

It is a native mod for Horizon `nightly-2026-12-29-fbf1ec3`. The server and every player need it. Settings:
`curios-common.toml` (slots), `curios-client.toml` (the button) and `curios-server.toml` in each world (dying, pages).

Another mod of the pack can use it as a crate: `curios::api` (who wears what), `curios::curio` (what an item does when worn),
`curios::drawing` (how it looks on the body), `curios::looks` (how a slot looks) and `curios::slots`.

## Differences from the original

The codes match the rows in `PORT.md`.

- (B25) Picking players in a command by what they wear, `@e[curios=...]`, isn't there. In Java every such command ends in an error.
- (B42) Things worn in a world from the original mod don't come along.
- (B43) What is left in the crafting squares goes back to the bag. In Java it is gone.
- (B44) A worn item that carries its own extra slots stays after leaving. In Java it can be gone.
- (B45) Clicking a button of the window keeps what is held. In Java it falls on the ground.
- (B46) `/curios set` answers with the number of slots. In Java the answer is broken.
- (B47) The dots stay with their slots when the recipe book opens.
- (B48) Slots given after `/curios reset` work at once. In Java after a reload.
- (B49) Fortune of a worn thing makes blocks drop more. In Java it only gives experience.
- (B50) Looting of a worn thing makes mobs drop more. In Java it does nothing.
- (B51) A mistake in a slot file is told in the log. In Java the server may not start.
- (B52) An item with a wrongly written Curios bonus is given without it. In Java the command is refused.
- (B53) `/curios` works in the functions of data packs. In Java it doesn't.
- (B54) A wrong slot name isn't red while it is typed. The message after Enter is the same.
- (B55) Controls has one more heading for the mod, and Config in the list of mods shows its key.
- (B56) Dying with an item that carries its own extra slots is as always. In Java the player can't come back.
- (B57) Something worn by an armour stand isn't drawn there.
- (B58) Extra slots go away with the item that gave them, also when its own slot is taken away. In Java they can stay.
- (B59) What is in a cosmetic slot comes back to the bag when the slot goes. In Java it is gone.
- (B60) When another mod saves what is worn and gives it back, nothing is doubled or lost. In Java it can be.
- (B61) What is worn in slots that an item gives is still worn after coming back. In Java it goes to the bag each time.
- (B62) A bonus of +50% on the number of slots gives half as many extra. In Java it halves them.
- (B63) `/curios reset` also takes the bonuses of what it deletes. In Java they stay.
- (B64) Worn Mending uses one experience ball at a time. In Java it uses up all that are merged.
- (B65) The heading in Key Binds says "Curios". In Java it is a raw code.
- (B66) A bonus for a ring or a charm slot counts in both. In Java it never counts.
- (B67) A mask calms every enderman. In Java only the first of each moment.
- (B68) The setting `renderCurios` works: off hides everything worn. In Java it does nothing.
- (B69) `/curios replace` with slot -1 says what is wrong. In Java it is an unexpected error.
- (B70) When a change to the slot files sends a worn thing to the bag, its bonuses go too. In Java they stay until its wearer leaves.
- (B71) A mob that wears something to walk on powder snow sinks in it. In Java it stays on top. Only data packs let mobs wear things.
- (B72) A slot that a data pack adds without a picture is simply empty. In Java it shows a purple and black square.
- (B73) A mob that wears something warm still freezes in powder snow. In Java it stays warm.
- Not tried in the game yet: how a worn thing's break looks and sounds to others (B39).

`PORT.md` lists every behaviour and how it was checked. `MOD.md` says which version it was made from.
