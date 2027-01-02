package twinfacts;

import java.io.PrintWriter;
import java.util.*;
import com.google.gson.*;
import com.mojang.serialization.JsonOps;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.*;
import net.minecraft.world.item.crafting.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.*;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerStartedEvent;

/** Writes what the running game knows about every block, item and recipe of a mod, and of Minecraft itself, to
 * facts.jsonl in the server's folder. The mod's id is in the file facts-of.txt there. */
@Mod("twinfacts")
public class Facts {
    public Facts(IEventBus bus) {
        NeoForge.EVENT_BUS.addListener(this::write);
    }

    interface Asked { Object get() throws Throwable; }

    /** One fact. One the game can't tell for this thing is left out, not guessed. */
    static void put(JsonObject to, String name, Asked asked) {
        try {
            Object value = asked.get();
            to.add(name, value instanceof JsonElement json ? json
                : value instanceof Number number ? new JsonPrimitive(number)
                : value instanceof Boolean yes ? new JsonPrimitive(yes)
                : value instanceof Collection<?> many ? list(many) : new JsonPrimitive(String.valueOf(value)));
        } catch (Throwable error) {
            to.addProperty("no_" + name, error.toString());
        }
    }

    static JsonArray list(Collection<?> many) {
        var out = new JsonArray();
        many.stream().map(String::valueOf).sorted().forEach(out::add);
        return out;
    }

    static JsonArray boxes(net.minecraft.world.phys.shapes.VoxelShape shape) {
        var out = new JsonArray();
        for (var box : shape.toAabbs()) {
            var one = new JsonArray();
            for (double at : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) one.add(at);
            out.add(one);
        }
        return out;
    }

    void write(ServerStartedEvent event) {
        try (var out = new PrintWriter("facts.jsonl", "UTF-8")) {
            var server = event.getServer();
            var level = server.overworld();
            var at = new BlockPos(0, 200, 0);
            var of = java.nio.file.Files.readString(java.nio.file.Path.of("facts-of.txt")).strip();
            for (var block : BuiltInRegistries.BLOCK) {
                var id = BuiltInRegistries.BLOCK.getKey(block);
                boolean own = id.getNamespace().equals(of);
                if (!own && !id.getNamespace().equals("minecraft")) continue;
                for (var state : own ? block.getStateDefinition().getPossibleStates() : List.of(block.defaultBlockState())) {
                    level.setBlock(at, state, 18);
                    var fact = new JsonObject();
                    fact.addProperty("kind", "block");
                    fact.addProperty("id", id.toString());
                    var properties = new JsonObject();
                    for (var property : state.getProperties()) properties.addProperty(property.getName(), name(state, property));
                    fact.add("state", properties);
                    fact.addProperty("default", state == block.defaultBlockState());
                    put(fact, "hardness", () -> state.getDestroySpeed(level, at));
                    put(fact, "explosion_resistance", block::getExplosionResistance);
                    put(fact, "emission", state::getLightEmission);
                    put(fact, "dampening", state::getLightDampening);
                    put(fact, "requires_tool", state::requiresCorrectToolForDrops);
                    put(fact, "random_ticks", state::isRandomlyTicking);
                    put(fact, "friction", block::getFriction);
                    put(fact, "speed_factor", block::getSpeedFactor);
                    put(fact, "jump_factor", block::getJumpFactor);
                    put(fact, "map_color", () -> state.getMapColor(level, at).id);
                    var sound = state.getSoundType();
                    put(fact, "sound_break", () -> sound.getBreakSound().location());
                    put(fact, "sound_step", () -> sound.getStepSound().location());
                    put(fact, "sound_place", () -> sound.getPlaceSound().location());
                    put(fact, "sound_hit", () -> sound.getHitSound().location());
                    put(fact, "sound_fall", () -> sound.getFallSound().location());
                    put(fact, "sound_volume", sound::getVolume);
                    put(fact, "sound_pitch", sound::getPitch);
                    put(fact, "can_occlude", state::canOcclude);
                    put(fact, "solid_render", state::isSolidRender);
                    put(fact, "skylight_down", state::propagatesSkylightDown);
                    put(fact, "ignited_by_lava", state::ignitedByLava);
                    put(fact, "push", state::getPistonPushReaction);
                    put(fact, "instrument", state::instrument);
                    put(fact, "replaceable", state::canBeReplaced);
                    put(fact, "full_collision", () -> state.isCollisionShapeFullBlock(level, at));
                    put(fact, "block_entity", state::hasBlockEntity);
                    put(fact, "outline", () -> boxes(state.getShape(level, at, CollisionContext.empty())));
                    put(fact, "collision", () -> boxes(state.getCollisionShape(level, at, CollisionContext.empty())));
                    put(fact, "tags", () -> state.tags().map(tag -> tag.location().toString()).toList());
                    out.println(fact);
                }
            }
            level.setBlock(at, Blocks.AIR.defaultBlockState(), 18);
            var ops = server.registryAccess().createSerializationContext(JsonOps.INSTANCE);
            for (var item : BuiltInRegistries.ITEM) {
                var id = BuiltInRegistries.ITEM.getKey(item);
                if (!id.getNamespace().equals(of) && !id.getNamespace().equals("minecraft")) continue;
                var stack = new ItemStack(item);
                var fact = new JsonObject();
                fact.addProperty("kind", "item");
                fact.addProperty("id", id.toString());
                put(fact, "components", () -> net.minecraft.core.component.DataComponentMap.CODEC
                    .encodeStart(ops, item.components()).getOrThrow());
                put(fact, "burn_time", () -> stack.getBurnTime(RecipeType.SMELTING, server.fuelValues()));
                put(fact, "compost", () -> ComposterBlock.getValue(stack));
                put(fact, "tags", () -> stack.tags().map(tag -> tag.location().toString()).toList());
                out.println(fact);
            }
            for (var recipe : server.getRecipeManager().getRecipes()) {
                var id = recipe.id().identifier();
                if (!id.getNamespace().equals(of) && !id.getNamespace().equals("minecraft")) continue;
                var fact = new JsonObject();
                fact.addProperty("kind", "recipe");
                fact.addProperty("id", id.toString());
                put(fact, "recipe", () -> Recipe.CODEC.encodeStart(ops, recipe.value()).getOrThrow());
                put(fact, "book", () -> BuiltInRegistries.RECIPE_BOOK_CATEGORY.getKey(recipe.value().recipeBookCategory()).toString());
                out.println(fact);
            }
            // Which items lie in which tab of the creative inventory, in which order. Of Minecraft's own tabs only what the mod put there
            CreativeModeTabs.tryRebuildTabContents(server.getWorldData().enabledFeatures(), true, server.registryAccess());
            for (var tab : BuiltInRegistries.CREATIVE_MODE_TAB) {
                var id = BuiltInRegistries.CREATIVE_MODE_TAB.getKey(tab);
                boolean own = id.getNamespace().equals(of);
                if (tab.getType() != CreativeModeTab.Type.CATEGORY || !own && !id.getNamespace().equals("minecraft")) continue;
                var fact = new JsonObject();
                fact.addProperty("kind", "tab");
                fact.addProperty("id", id.toString());
                put(fact, "title", () -> tab.getDisplayName().getContents() instanceof net.minecraft.network.chat.contents.TranslatableContents words
                    ? words.getKey() : tab.getDisplayName().getString());
                if (own) fact.add("icon", stack(ops, tab.getIconItem()));
                var items = new JsonArray();
                for (var stack : tab.getDisplayItems())
                    if (own || BuiltInRegistries.ITEM.getKey(stack.getItem()).getNamespace().equals(of)) items.add(stack(ops, stack));
                fact.add("items", items);
                int last = 0;  // how many of the mod's are the last ones of the tab
                for (var stack : tab.getDisplayItems()) last = BuiltInRegistries.ITEM.getKey(stack.getItem()).getNamespace().equals(of) ? last + 1 : 0;
                fact.addProperty("last", last);
                if (own || !items.isEmpty()) out.println(fact);
            }
            var end = new JsonObject();
            end.addProperty("kind", "end");
            out.println(end);
        } catch (Throwable error) {
            error.printStackTrace();
        }
    }

    static JsonObject stack(com.mojang.serialization.DynamicOps<JsonElement> ops, ItemStack stack) {
        var said = new JsonObject();
        said.addProperty("id", BuiltInRegistries.ITEM.getKey(stack.getItem()).toString());
        said.add("components", net.minecraft.core.component.DataComponentPatch.CODEC.encodeStart(ops, stack.getComponentsPatch()).getOrThrow());
        return said;
    }

    static <T extends Comparable<T>> String name(BlockState state, net.minecraft.world.level.block.state.properties.Property<T> property) {
        return property.getName(state.getValue(property));
    }
}
