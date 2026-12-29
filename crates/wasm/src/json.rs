//! Just enough JSON writing for the page.

/// Writes JSON text, putting the commas in.
#[derive(Default)]
pub struct Json {
    out: String,
    /// The next item in the current list or object needs a comma before it.
    comma: bool,
}

impl Json {
    pub fn finish(self) -> String {
        self.out
    }

    fn before(&mut self) {
        if std::mem::replace(&mut self.comma, true) {
            self.out.push(',');
        }
    }

    pub fn object(&mut self, fill: impl FnOnce(&mut Json)) {
        self.nest('{', '}', fill);
    }

    pub fn list<T>(&mut self, items: impl IntoIterator<Item = T>, each: impl Fn(&mut Json, T)) {
        self.nest('[', ']', |j| {
            items.into_iter().for_each(|item| each(j, item))
        });
    }

    fn nest(&mut self, open: char, close: char, fill: impl FnOnce(&mut Json)) {
        self.before();
        self.out.push(open);
        self.comma = false;
        fill(self);
        self.out.push(close);
        self.comma = true;
    }

    /// Starts a member of an object. The next value written belongs to it.
    pub fn key(&mut self, name: &str) -> &mut Json {
        self.string(name);
        self.out.push(':');
        self.comma = false;
        self
    }

    pub fn string(&mut self, text: &str) {
        self.before();
        self.out.push('"');
        for c in text.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                c if c < ' ' => self.out.push_str(&format!("\\u{:04x}", c as u32)),
                c => self.out.push(c),
            }
        }
        self.out.push('"');
    }

    pub fn number(&mut self, n: usize) {
        self.before();
        self.out.push_str(&n.to_string());
    }

    pub fn boolean(&mut self, yes: bool) {
        self.before();
        self.out.push_str(if yes { "true" } else { "false" });
    }

    pub fn null(&mut self) {
        self.before();
        self.out.push_str("null");
    }

    /// A number, or null.
    pub fn maybe(&mut self, n: Option<usize>) {
        match n {
            Some(n) => self.number(n),
            None => self.null(),
        }
    }

    pub fn numbers<T: Copy + Into<u64>>(&mut self, items: &[T]) {
        self.list(items, |j, &n| j.number(n.into() as usize));
    }

    pub fn slots(&mut self, slots: &[Option<usize>]) {
        self.list(slots, |j, &slot| j.maybe(slot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_and_escapes() {
        let mut j = Json::default();
        j.object(|j| {
            j.key("a").numbers(&[1u32, 2]);
            j.key("b\"").list(["x\n", "\u{1}é"], |j, s| j.string(s));
            j.key("c").object(|_| {});
            j.key("d").slots(&[None, Some(3)]);
        });
        let want = r#"{"a":[1,2],"b\"":["x\n","\u0001é"],"c":{},"d":[null,3]}"#;
        assert_eq!(j.finish(), want);
    }
}
