# Test curios

A small mod for both games that tries what only other mods can ask of [Curios-H](../../mods/curios/). It never goes in the pack:
only the twin run and the speed check put it beside the mod they play. `tools/twin/scripts/curios/original.toml` asks for it.

It gives things of the game itself a behaviour for when they are worn. What a mod hears of a player is said in the chat, so
`heard Anna` compares it. `/worn <somebody>` answers with all that they wear:
how many slots of each kind there are, what is in them, the cosmetics, which eyes are closed, which slots are off, which extra slots last,
and what ticked in the last tick. Each game saves that in another place, so no command of the game reads it the same way in both.

| Thing | What it does when worn |
| --- | --- |
| Leather | Is put on by using it, and always stays when its wearer dies. Tells what happens to it |
| Rabbit's foot | Can't be taken off. Tells what happens to it |
| Blaze rod | Switches the first charm slot off, and on again when it goes. Tells what happens to it |
| Emerald | 4 armour as a charm. Tells what happens to it |
| Coal | Only fits in the first slot of a kind: a listener says so |
| Paper | Is gone when its wearer dies: a listener says so |
| Iron ingot | Fortune and Looting 10 |
| Copper ingot | A mask against endermen |
| Gold nugget | Piglins stay calm |
| Feather | Its wearer walks on powder snow |
| Quartz | As a ring: 2 charm slots and 3 luck |
| Flint, brick | As a ring: `add_multiplied_total` of 1 and 0.5 on charm slots |
| Nether brick | 5 luck, for a ring or a charm |
| Chainmail helmet | 3 charm slots, as armour |

Players also have an attribute of this mod, `testcurios:thing`, 0 at first. No item gives it: a bonus written on an item does.

- `neoforge/` is for the original, on NeoForge 26.1.2. `tools/twin/setup.py` turns it into a jar.
- `horizon/` is for our port. It's built together with it, by Horizon's launcher.

Change something in one? Change it in the other as well, or the twin run compares two different tests. What it draws and the looks of a slot
are in the project's files, `checks/curios-beside-java/try/`: no server shows those.
