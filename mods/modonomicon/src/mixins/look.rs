// A book looks as its own file says, `BookModel`: the item gets the name of that look just before its picture is made.
fn look(value: std::sync::Arc<horizon_assets::item_model::StackView>) -> std::sync::Arc<horizon_assets::item_model::StackView> {
    if value.item != ::mod_modonomicon::BOOK {
        return value;
    }
    let book = value.patch.get(::mod_modonomicon::BOOK_ID).and_then(|book| book.as_ref()?.as_str());
    let Some(look) = book.and_then(::mod_modonomicon::engine::look_of) else { return value };
    let mut other = (*value).clone();
    other.patch.insert("minecraft:item_model".to_owned(), Some(look.into()));
    std::sync::Arc::new(other)
}
