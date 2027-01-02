package testcurios;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Collectors;
import java.util.stream.IntStream;
import net.minecraft.commands.Commands;
import net.minecraft.commands.arguments.EntityArgument;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EquipmentSlotGroup;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeModifier;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;
import net.minecraft.world.entity.monster.EnderMan;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.storage.loot.LootContext;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.ItemAttributeModifierEvent;
import net.neoforged.neoforge.event.entity.EntityAttributeModificationEvent;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;
import top.theillusivec4.curios.api.CurioAttributeModifiers;
import top.theillusivec4.curios.api.CuriosApi;
import top.theillusivec4.curios.api.SlotAttribute;
import top.theillusivec4.curios.api.SlotContext;
import top.theillusivec4.curios.api.common.DropRule;
import top.theillusivec4.curios.api.common.slot.SlotTypePredicate;
import top.theillusivec4.curios.api.event.CurioCanEquipEvent;
import top.theillusivec4.curios.api.event.CurioChangeEvent;
import top.theillusivec4.curios.api.event.CurioDropsEvent;
import top.theillusivec4.curios.api.event.DropRulesEvent;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import top.theillusivec4.curios.api.type.capability.ICurioItem;
import top.theillusivec4.curios.api.type.capability.ICuriosItemHandler;
import top.theillusivec4.curios.api.type.inventory.IDynamicStackHandler;

/** Tries what other mods can ask of Curios: ../../README.md. The same as ../../horizon/src/lib.rs. */
@Mod("testcurios")
public class TestCurios {

  /** Tells every player, with the wearer's name in front. What is worn by others isn't told. */
  static void say(LivingEntity wearer, String text) {
    if (wearer instanceof ServerPlayer player) {
      player.level().getServer().getPlayerList()
          .broadcastSystemMessage(Component.literal(player.getScoreboardName() + ": " + text), false);
    }
  }

  static String at(SlotContext slot) {
    return slot.identifier() + slot.index() + (slot.cosmetic() ? "c" : "") + (slot.visible() ? "" : "h");
  }

  static String name(ItemStack stack) {
    return stack.isEmpty() ? "-" : stack.getItem().toString().replace("minecraft:", "") + "*" + stack.getCount();
  }

  static String names(IDynamicStackHandler stacks) {
    return IntStream.range(0, stacks.getSlots()).mapToObj(slot -> name(stacks.getStackInSlot(slot))).collect(Collectors.joining(" "));
  }

  static String off(List<Boolean> states) {
    return states.stream().map(on -> on ? "1" : "0").collect(Collectors.joining());
  }

  /** Rust writes 2.0 as 2. */
  static String number(double amount) {
    return amount == Math.rint(amount) ? Long.toString((long) amount) : Double.toString(amount);
  }

  /**
   * Everything that is worn, kind by kind: the number of slots, what is in them, the cosmetics, the closed eyes, the slots that are off, and the
   * lasting extra slots.
   */
  static String all(ICuriosItemHandler worn) {
    return worn.getCurios().entrySet().stream().map(entry -> {
      var kind = entry.getValue();
      List<String> lasting = kind.getPermanentModifiers().stream().map(one -> "\"" + one.id() + "=" + number(one.amount()) + "\"").sorted().toList();
      return entry.getKey() + " " + kind.getSlots() + "/" + kind.getBaseSize() + " [" + names(kind.getStacks()) + "] [" + names(kind.getCosmeticStacks())
          + "] " + off(kind.getRenders()) + " " + off(kind.getActiveStates()) + " " + lasting;
    }).collect(Collectors.joining("; "));
  }

  /** What ticked in this tick, for each wearer. */
  static final Map<Integer, Set<String>> TICKED = new HashMap<>();

  static void command(RegisterCommandsEvent event) {
    event.getDispatcher().register(Commands.literal("worn").requires(Commands.hasPermission(Commands.LEVEL_GAMEMASTERS))
        .then(Commands.argument("who", EntityArgument.entity()).executes(context -> {
          Entity who = EntityArgument.getEntity(context, "who");
          String worn = who instanceof LivingEntity wearer ? CuriosApi.getCuriosInventory(wearer).map(TestCurios::all).orElse("") : "";
          String ticked = String.join(", ", TICKED.getOrDefault(who.getId(), Set.of()));
          context.getSource().sendSuccess(() -> Component.literal(worn + ". Ticks: [" + ticked + "]"), false);
          return 1;
        })));
  }

  static AttributeModifier modifier(String id, double amount, AttributeModifier.Operation operation) {
    return new AttributeModifier(Identifier.fromNamespaceAndPath("t", id), amount, operation);
  }

  static CurioAttributeModifiers charms(String id, double amount, AttributeModifier.Operation operation) {
    return CurioAttributeModifiers.EMPTY.withModifierAdded(SlotAttribute.getOrCreate("charm"), modifier(id, amount, operation), "ring");
  }

  static void brings(Item item, CurioAttributeModifiers all) {
    CuriosApi.registerCurio(item, new ICurioItem() {
      @Override
      public CurioAttributeModifiers getDefaultCurioAttributeModifiers(ItemStack stack) {
        return all;
      }
    });
  }

  /** Tells what happens to it. */
  static class Talks implements ICurioItem {
    @Override
    public void curioTick(SlotContext slot, ItemStack stack) {
      if (!slot.entity().level().isClientSide()) {
        TICKED.computeIfAbsent(slot.entity().getId(), id -> new TreeSet<>()).add(at(slot) + " " + name(stack));
      }
    }

    @Override
    public void onEquip(SlotContext slot, ItemStack before, ItemStack stack) {
      say(slot.entity(), "on " + at(slot) + " " + name(before) + " to " + name(stack));
    }

    @Override
    public void onUnequip(SlotContext slot, ItemStack now, ItemStack stack) {
      say(slot.entity(), "off " + at(slot) + " " + name(stack) + " to " + name(now));
    }

    @Override
    public void onStateChange(SlotContext slot, ItemStack before, ItemStack stack) {
      say(slot.entity(), "state " + at(slot) + " " + name(before) + " to " + name(stack));
    }
  }

  static void register() {
    CuriosApi.registerCurio(Items.LEATHER, new Talks() {
      @Override
      public boolean canEquipFromUse(SlotContext slot, ItemStack stack) {
        return true;
      }

      @Override
      public DropRule getDropRule(SlotContext slot, DamageSource source, boolean hit, ItemStack stack) {
        return DropRule.ALWAYS_KEEP;
      }
    });
    CuriosApi.registerCurio(Items.RABBIT_FOOT, new Talks() {
      @Override
      public boolean canUnequip(SlotContext slot, ItemStack stack) {
        return false;
      }
    });
    CuriosApi.registerCurio(Items.BLAZE_ROD, new Talks() {
      @Override
      public void onEquip(SlotContext slot, ItemStack before, ItemStack stack) {
        super.onEquip(slot, before, stack);
        CuriosApi.getCuriosInventory(slot.entity()).get().setSlotActive("charm", 0, false);
      }

      @Override
      public void onUnequip(SlotContext slot, ItemStack now, ItemStack stack) {
        super.onUnequip(slot, now, stack);
        CuriosApi.getCuriosInventory(slot.entity()).get().setSlotActive("charm", 0, true);
      }
    });
    CuriosApi.registerCurio(Items.EMERALD, new Talks() {
      @Override
      public CurioAttributeModifiers getDefaultCurioAttributeModifiers(ItemStack stack) {
        return CurioAttributeModifiers.EMPTY.withModifierAdded(Attributes.ARMOR,
            modifier("em", 4, AttributeModifier.Operation.ADD_VALUE), "charm");
      }
    });
    CuriosApi.registerCurio(Items.IRON_INGOT, new ICurioItem() {
      @Override
      public int getFortuneLevel(SlotContext slot, LootContext loot, ItemStack stack) {
        return 10;
      }

      @Override
      public int getLootingLevel(SlotContext slot, LootContext loot, ItemStack stack) {
        return 10;
      }
    });
    CuriosApi.registerCurio(Items.COPPER_INGOT, new ICurioItem() {
      @Override
      public boolean isEnderMask(SlotContext slot, EnderMan enderman, ItemStack stack) {
        return true;
      }
    });
    CuriosApi.registerCurio(Items.GOLD_NUGGET, new ICurioItem() {
      @Override
      public boolean makesPiglinsNeutral(SlotContext slot, ItemStack stack) {
        return true;
      }
    });
    CuriosApi.registerCurio(Items.FEATHER, new ICurioItem() {
      @Override
      public boolean canWalkOnPowderedSnow(SlotContext slot, ItemStack stack) {
        return true;
      }
    });
    brings(Items.QUARTZ, charms("x", 2, AttributeModifier.Operation.ADD_VALUE)
        .withModifierAdded(Attributes.LUCK, modifier("l", 3, AttributeModifier.Operation.ADD_VALUE), "ring"));
    brings(Items.FLINT, charms("m", 1, AttributeModifier.Operation.ADD_MULTIPLIED_TOTAL));
    brings(Items.BRICK, charms("m", 0.5, AttributeModifier.Operation.ADD_MULTIPLIED_TOTAL));
    brings(Items.NETHER_BRICK, CurioAttributeModifiers.EMPTY.withModifierAdded(Attributes.LUCK,
        modifier("two", 5, AttributeModifier.Operation.ADD_VALUE), SlotTypePredicate.builder().withId("ring", "charm").build()));

    IEventBus bus = NeoForge.EVENT_BUS;
    bus.addListener((ServerTickEvent.Pre event) -> TICKED.clear());
    bus.addListener((ItemAttributeModifierEvent event) -> {
      if (event.getItemStack().is(Items.CHAINMAIL_HELMET)) {
        event.addModifier(SlotAttribute.getOrCreate("charm"), modifier("h", 3, AttributeModifier.Operation.ADD_VALUE), EquipmentSlotGroup.HEAD);
      }
    });
    bus.addListener((CurioCanEquipEvent event) -> {
      if (event.getStack().is(Items.COAL)) {
        event.setEquipResult(event.getSlotContext().index() != 1);
      }
    });
    bus.addListener((CurioChangeEvent.Item event) -> say(event.getSlotContext().entity(),
        "change " + at(event.getSlotContext()) + " " + name(event.getFrom()) + " to " + name(event.getTo())));
    bus.addListener((CurioChangeEvent.State event) -> say(event.getSlotContext().entity(),
        "switch " + at(event.getSlotContext()) + " " + name(event.getFrom()) + " to " + name(event.getTo())));
    bus.addListener((DropRulesEvent event) -> {
      say(event.getEntity(), "rules " + event.isRecentlyHit());
      event.addOverride(stack -> stack.is(Items.PAPER), DropRule.DESTROY);
    });
    bus.addListener((CurioDropsEvent event) -> say(event.getEntity(),
        "drops " + event.getDrops().stream().map(drop -> name(drop.getItem())).toList()));
  }

  static final DeferredRegister<Attribute> ATTRIBUTES = DeferredRegister.create(Registries.ATTRIBUTE, "testcurios");
  static final DeferredHolder<Attribute, Attribute> THING = ATTRIBUTES.register("thing",
      () -> new RangedAttribute("attribute.name.testcurios.thing", 0, 0, 100).setSyncable(true));

  public TestCurios(IEventBus bus) {
    ATTRIBUTES.register(bus);
    bus.addListener((EntityAttributeModificationEvent event) -> event.add(EntityType.PLAYER, THING));
    NeoForge.EVENT_BUS.addListener(TestCurios::command);
    bus.addListener((FMLCommonSetupEvent event) -> event.enqueueWork(TestCurios::register));
  }
}
