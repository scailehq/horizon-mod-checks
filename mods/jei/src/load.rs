//! Starting and stopping JEI: `JeiStarter`, `PluginLoader` and `PluginCaller`.
use crate::api::*;
use crate::config::sorting::Sorting;
use crate::log;
use crate::pages;
use crate::recipes::Recipes;
use mod_api::ClientHost;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// JEI with everything the plugins added.
pub struct Started {
    /// JEI.
    pub jei: Arc<Jei>,
    /// Buttons next to recipes.
    pub buttons: Vec<RecipeButtonFactory>,
    /// Another way to search.
    pub search: Option<Matches>,
    /// What the mods turned off.
    pub features: Features,
    plugins: Vec<Arc<dyn Plugin>>,
}

/// `callOnPlugins`: does one part for every plugin. One that fails doesn't stop the others.
fn each(title: &str, plugins: &[Arc<dyn Plugin>], mut run: impl FnMut(&dyn Plugin)) {
    log::info(format_args!("{title}..."));
    let start = Instant::now();
    for plugin in plugins {
        let one = Instant::now();
        log::guard(|| format!("Caught an error from mod plugin: {}", plugin.uid()), || run(&**plugin));
        if one.elapsed() > Duration::from_millis(10) {
            log::info(format_args!("{title}: {} took {:.1?}", plugin.uid(), one.elapsed()));
        }
    }
    log::info(format_args!("{title} took {:.1?}", start.elapsed()));
}

/// Starts JEI for the world that is open. `others` are the plugins of mods.
pub fn start(host: &dyn ClientHost, others: Vec<Arc<dyn Plugin>>, sorting: Arc<Sorting>) -> Started {
    let start = Instant::now();
    let mut plugins = vec![crate::vanilla::plugin()];
    plugins.extend(others.into_iter().filter(|plugin| log::guard(|| "Failed to get plugin UID, removing plugin from JEI".into(), || plugin.uid()).is_some()));
    plugins.push(Arc::new(pages::Internal));
    let plugins: Vec<Arc<dyn Plugin>> = plugins;

    let features = Features::default();
    each("Configuring JEI", &plugins, |plugin| plugin.configure(&features));
    let mut subtypes = Subtypes::default();
    each("Registering subtypes", &plugins, |plugin| plugin.register_subtypes(host, &mut subtypes));
    let jei = Arc::new(Jei::new(Arc::new(subtypes)));
    let cx = &Context { host, jei: &jei };
    each("Registering ingredients", &plugins, |plugin| plugin.register_ingredients(cx, &mut IngredientRegistration { plugin: plugin.uid() }));
    let mut extra = Vec::new();
    each("Registering extra ingredients", &plugins, |plugin| plugin.register_extra_ingredients(cx, &mut extra));
    jei.ingredients().add_extra(host, extra);
    each("Registering search ingredient aliases", &plugins, |plugin| plugin.register_aliases(cx, &mut Aliases));
    each("Registering Mod Info", &plugins, |plugin| plugin.register_mod_info(cx, jei.mod_names()));

    let mut categories = Categories::default();
    each("Registering categories", &plugins, |plugin| plugin.register_categories(cx, &mut categories));
    let mut extensions = VanillaExtensions::default();
    each("Registering vanilla category extensions", &plugins, |plugin| plugin.register_vanilla_extensions(cx, &mut extensions));
    jei.set_extensions(extensions);
    let mut stations = Stations::default();
    each("Registering recipe catalysts", &plugins, |plugin| plugin.register_crafting_stations(cx, &mut stations));
    jei.set_recipes(Recipes::new(cx, categories.0, stations.0, sorting));
    let mut advanced = Advanced::default();
    each("Registering advanced plugins", &plugins, |plugin| plugin.register_advanced(cx, &mut advanced));
    for plugin in advanced.plugins {
        log::info(format_args!("Added recipe manager plugin: {}", plugin.name()));
        jei.recipes().add_plugin(plugin);
    }
    for (page, decorator) in advanced.decorators {
        jei.recipes().add_decorator(&page, decorator);
    }
    each("Registering recipes", &plugins, |plugin| {
        let mut recipes = RecipeRegistration::default();
        plugin.register_recipes(cx, &mut recipes);
        let infos = recipes.0.into_iter().map(|(ingredients, words)| pages::info::recipe(cx, ingredients, words));
        jei.recipes().add(cx, &pages::info::recipe_type(), infos);
    });
    let mut transfers = Transfers::default();
    each("Registering recipes transfer handlers", &plugins, |plugin| plugin.register_transfer_handlers(cx, &mut transfers));
    jei.set_transfers(transfers);
    let mut screens = ScreenHandlers::default();
    crate::places::register(&mut screens, &features);
    each("Registering gui handlers", &plugins, |plugin| plugin.register_gui_handlers(cx, &mut screens));
    jei.set_screens(screens);
    jei.ingredients().listen(Arc::new(|cx, change| {
        if matches!(change, IngredientChange::Visibility(..)) {
            cx.jei.recipes().forget_visible();
        }
    }));
    log::info(format_args!("Starting JEI took {:.1?}", start.elapsed()));
    Started { jei, buttons: advanced.buttons, search: advanced.search, features, plugins }
}

impl Started {
    /// `onRuntimeAvailable`: once the screens of JEI are there too.
    pub fn tell_ready(&self, host: &dyn ClientHost) {
        let cx = &Context { host, jei: &self.jei };
        each("Sending Runtime", &self.plugins, |plugin| plugin.on_runtime_available(cx));
    }
    /// The world closes, or the recipes change.
    pub fn stop(&self, host: &dyn ClientHost) {
        log::info(format_args!("Stopping JEI"));
        let cx = &Context { host, jei: &self.jei };
        each("Sending Runtime Unavailable", &self.plugins, |plugin| plugin.on_runtime_unavailable(cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;
    use mod_api::{Identifier, Text};
    use std::sync::Mutex;

    /// A mod with a page of its own, as another mod would write it.
    struct Mine(Arc<Mutex<Vec<&'static str>>>);
    struct MyPage;
    fn my_type() -> RecipeType<[&'static str; 2]> {
        RecipeType::new(Identifier::parse("mine:page").unwrap())
    }
    impl RecipeCategory for MyPage {
        type Recipe = [&'static str; 2];
        fn recipe_type(&self) -> RecipeType<Self::Recipe> {
            my_type()
        }
        fn title(&self) -> Text {
            Text::literal("Mine")
        }
        fn width(&self) -> i32 {
            80
        }
        fn height(&self) -> i32 {
            20
        }
        fn icon(&self) -> Option<Picture> {
            None
        }
        fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, [from, to]: &Self::Recipe, _: &FocusGroup) {
            builder.input(1, 1).add(word(from));
            builder.output(60, 1).add(word(to));
        }
    }
    impl Plugin for Mine {
        fn uid(&self) -> Identifier {
            Identifier::parse("mine:jei").unwrap()
        }
        fn register_ingredients(&self, cx: &Context, ingredients: &mut IngredientRegistration) {
            ingredients.register(cx, ["ore", "metal", "hidden"].map(word).into(), Words, Words);
        }
        fn register_extra_ingredients(&self, _: &Context, extra: &mut Vec<TypedIngredient>) {
            extra.push(word("oven"));
        }
        fn register_aliases(&self, cx: &Context, aliases: &mut Aliases) {
            aliases.add(cx, &word("ore"), "stone");
        }
        fn register_categories(&self, _: &Context, categories: &mut Categories) {
            categories.add(MyPage);
        }
        fn register_crafting_stations(&self, _: &Context, stations: &mut Stations) {
            stations.add(&[my_type().uid()], word("oven"));
        }
        fn register_recipes(&self, cx: &Context, recipes: &mut RecipeRegistration) {
            recipes.add(cx, &my_type(), [["ore", "metal"]]);
            recipes.add_info(vec![word("ore")], vec![Text::literal("Dig for it.")]);
        }
        fn on_runtime_available(&self, _: &Context) {
            self.0.lock().unwrap().push("ready");
        }
        fn on_runtime_unavailable(&self, _: &Context) {
            self.0.lock().unwrap().push("gone");
        }
    }
    /// Fails wherever it can.
    struct Broken(bool);
    impl Plugin for Broken {
        fn uid(&self) -> Identifier {
            assert!(self.0, "no name");
            Identifier::parse("broken:jei").unwrap()
        }
        fn configure(&self, _: &Features) {
            panic!("broken")
        }
        fn register_recipes(&self, _: &Context, _: &mut RecipeRegistration) {
            panic!("broken")
        }
        fn on_runtime_available(&self, _: &Context) {
            panic!("broken")
        }
    }

    #[test]
    fn a_mod_adds_its_page() {
        let _turn = settings(|config| config.recipes.show_tag_recipes = false);
        let heard = Arc::default();
        let plugins: Vec<Arc<dyn Plugin>> = vec![Arc::new(Broken(true)), Arc::new(Broken(false)), Arc::new(Mine(Arc::clone(&heard)))];
        let started = start(&Player, plugins, Arc::new(Sorting::in_memory(crate::config::sorting::recipe_pages, true)));
        started.tell_ready(&Player);
        let cx = Context { host: &Player, jei: &started.jei };
        let pages = |role, name| cx.jei.recipes().categories(&cx, &[], &Focus::new(role, word(name)).into(), false).iter().map(|page| page.uid().to_string()).collect::<Vec<_>>();
        let both = |mut found: Vec<String>| {
            found.sort();
            found
        };
        assert_eq!(both(pages(Role::Input, "ore")), ["jei:information", "mine:page"]);
        assert_eq!(pages(Role::Output, "metal"), ["mine:page"]);
        assert_eq!(pages(Role::CraftingStation, "oven"), ["mine:page"]);
        assert_eq!(cx.jei.ingredients().all(&words()).len(), 4);
        started.stop(&Player);
        assert_eq!(*heard.lock().unwrap(), ["ready", "gone"]);
    }
}
