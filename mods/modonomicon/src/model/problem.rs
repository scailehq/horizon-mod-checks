//! What is wrong with a book, `BookErrorManager`: shown when somebody opens it.
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub message: String,
    /// What the exception behind it says, with its kind.
    pub cause: Option<String>,
    pub context: String,
    pub blocks: bool,
}

impl Problem {
    /// `BookErrorInfo.toString`.
    pub fn describe(&self) -> String {
        format!(
            "BookErrorInfo{{ \nerrorMessage='{}', \ncontext='{}', \nexception='{}', \nblocksOpening='{}'\n}}",
            self.message,
            self.context,
            self.cause.as_deref().unwrap_or_default(),
            self.blocks
        )
    }
}

/// Where in the book the work is, `BookErrorContextHelper`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub category: Option<String>,
    pub entry: Option<String>,
    pub page: Option<usize>,
}

/// The problems of one book, and where the next one is.
#[derive(Clone, Debug, Default)]
pub struct Problems {
    found: RefCell<Vec<Problem>>,
    place: RefCell<Place>,
    /// The original only says where it is while it reads a link.
    context: RefCell<Option<String>>,
}

impl Problems {
    pub fn at(&self, change: impl FnOnce(&mut Place)) {
        change(&mut self.place.borrow_mut());
    }

    /// `setContext`.
    pub fn context(&self, context: Option<String>) {
        *self.context.borrow_mut() = context;
    }

    /// `BookErrorContextHelper.toString`.
    pub fn place(&self) -> String {
        let place = self.place.borrow();
        let word = |text: &Option<String>| text.clone().unwrap_or_else(|| "null".to_owned());
        let page = place.page.map_or_else(|| "null".to_owned(), |page| page.to_string());
        format!("Category: {}, \nEntry: {}, \nPage: {page}", word(&place.category), word(&place.entry))
    }

    pub fn wrong(&self, message: impl Into<String>) {
        let context = self.context.borrow().clone().unwrap_or_default();
        self.add(message.into(), None, context);
    }

    /// A link asks for a page with something that isn't a number.
    pub fn no_number(&self, link: &str, number: &str) {
        let context = self.context.borrow().clone().unwrap_or_default();
        let why = format!("java.lang.NumberFormatException: For input string: \"{number}\"");
        self.add(format!("Invalid page number in entry link: {link}"), Some(why), context);
    }

    /// `why` is what an `IllegalArgumentException` says.
    pub fn failed(&self, message: impl Into<String>, why: &str) {
        let context = self.context.borrow().clone().unwrap_or_default();
        self.add(message.into(), Some(java(why)), context);
    }

    /// A link in a text. `cause` names the kind of the exception, and a book can allow wrong links.
    pub fn link(&self, message: String, cause: String, blocks: bool) {
        let context = self.context.borrow().clone().unwrap_or_default();
        self.found.borrow_mut().push(Problem { message, cause: Some(cause), context, blocks });
    }

    /// The whole book can't be made.
    pub fn stopped(&self, message: impl Into<String>, why: &str) {
        let context = self.context.borrow().clone().unwrap_or_else(|| self.place());
        self.add(message.into(), Some(java(why)), context);
    }

    fn add(&self, message: String, cause: Option<String>, context: String) {
        self.found.borrow_mut().push(Problem { message, cause, context, blocks: true });
    }

    pub fn into_found(self) -> Vec<Problem> {
        self.found.into_inner()
    }
}

fn java(why: &str) -> String {
    format!("java.lang.IllegalArgumentException: {why}")
}
