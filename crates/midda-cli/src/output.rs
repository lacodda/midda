//! Where a command prints, and how: the answer on standard output, whatever
//! is said beside it on standard error, so a pipe carries the answer alone.

use std::io::{IsTerminal as _, Write};

use serde::Serialize;

/// The two streams of a process, or two buffers of a test.
pub struct Output {
    out: Box<dyn Write>,
    aside: Box<dyn Write>,
    /// Whether somebody is there to watch a counter move and to answer.
    attended: bool,
}

impl Output {
    pub fn of_this_process() -> Self {
        Self {
            out: Box::new(std::io::stdout()),
            aside: Box::new(std::io::stderr()),
            attended: std::io::stderr().is_terminal() && std::io::stdin().is_terminal(),
        }
    }

    #[cfg(test)]
    pub fn to(out: Box<dyn Write>, aside: Box<dyn Write>) -> Self {
        Self { out, aside, attended: false }
    }

    /// Whether a question would be read by a person.
    pub const fn attended(&self) -> bool {
        self.attended
    }

    /// Prints one line of the answer.
    ///
    /// A pipe closed at the other end - `midda scan | head` - is not a
    /// failure: whoever was reading has what they wanted. There is nothing to
    /// do about any other failure to print, either, and what the command did
    /// is done.
    pub fn line(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    /// Prints the answer as JSON.
    pub fn json(&mut self, answer: &impl Serialize) -> Result<(), String> {
        let text = serde_json::to_string_pretty(answer).map_err(|error| format!("the answer could not be written as JSON: {error}"))?;
        self.line(&ascii(&text));
        Ok(())
    }

    /// Says something beside the answer.
    pub fn aside(&mut self, text: &str) {
        let _ = writeln!(self.aside, "{text}");
    }

    /// Asks a question and reads one line of answer.
    pub fn ask(&mut self, question: &str) -> String {
        let _ = write!(self.aside, "{question} ");
        let _ = self.aside.flush();
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        answer.trim().to_lowercase()
    }
}

/// `json` with every character past ASCII written as `\uXXXX`.
///
/// The same document to any reader of JSON, and the only one that survives
/// the way there: Windows PowerShell and `cmd` read a program's output in the
/// console's code page, where the UTF-8 of `Документы` arrives as something
/// else, and a script that then opens the path finds nothing. Outside its
/// strings JSON is ASCII already, so every character met is in one.
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() {
            out.push(character);
        } else {
            let mut units = [0_u16; 2];
            for unit in character.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// `text` filled with spaces on the left to `width`.
pub fn right(text: &str, width: usize) -> String {
    format!("{text:>width$}")
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    /// What a command printed, kept.
    #[derive(Clone, Default)]
    pub struct Printed(Rc<RefCell<Vec<u8>>>);

    impl Printed {
        pub fn text(&self) -> String {
            String::from_utf8(self.0.borrow().clone()).expect("text")
        }
    }

    impl Write for Printed {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// An output nobody is watching, and what is printed to it: the answer,
    /// and what is said beside it.
    pub fn printed() -> (Output, Printed, Printed) {
        let (out, aside) = (Printed::default(), Printed::default());
        (Output::to(Box::new(out.clone()), Box::new(aside.clone())), out, aside)
    }

    #[test]
    fn json_is_ascii_and_reads_back_as_it_was() {
        let name = "Документы \u{1f4c1} \"x\\y\"";
        let (mut output, out, _) = printed();
        output.json(&serde_json::json!({ "name": name })).expect("printed");
        assert!(out.text().is_ascii(), "{}", out.text());
        let read: serde_json::Value = serde_json::from_str(&out.text()).expect("JSON");
        assert_eq!(read["name"], name);
    }
}
