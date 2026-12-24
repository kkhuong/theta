//! A small XML reader that reports what the JDK's SAX parser reports to a
//! `DefaultHandler`, for the two XML hand-history formats (iPoker, Merge).
//!
//! Two things matter beyond reading well-formed XML:
//!
//! - **Where it stops.** HRC drops a hand whose XML is not well-formed
//!   (`SAXException`), while an exception inside its handler aborts the whole
//!   import. Events are therefore delivered in document order up to the first
//!   error, and the two kinds of failure are kept apart ([`Stop`]).
//! - **How text is cut.** HRC's handlers treat every `characters()` call as
//!   a complete text, so the pieces must be the JDK's: text is delivered up to
//!   the next line break, with the following line appended once; an entity
//!   reference and a character outside the BMP end a piece.
//!
//! Not reproduced: the JDK reads through an 8192-character buffer and also
//! cuts text there; DTDs are refused.

/// Why reading stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// Not well-formed: Java's `SAXException`.
    Malformed(String),
    /// The handler failed: an exception that leaves the SAX parser.
    Thrown(String),
}

/// Attributes of a start tag, by qualified name (`Attributes.getValue(String)`).
#[derive(Debug, Default)]
pub struct Attributes(Vec<(String, String)>);

impl Attributes {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
}

/// `org.xml.sax.helpers.DefaultHandler`; an `Err` is an exception thrown by the handler.
pub trait Handler {
    fn start(&mut self, name: &str, attributes: &Attributes) -> Result<(), String>;
    fn text(&mut self, text: &str) -> Result<(), String>;
    fn end(&mut self, name: &str) -> Result<(), String>;
}

fn malformed<T>(message: &str) -> Result<T, Stop> {
    Err(Stop::Malformed(message.to_string()))
}

fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == ':'
}

fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || c.is_ascii_digit()
        || c == '-'
        || c == '.'
        || c == '\u{B7}'
        || c.is_numeric()
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

struct Reader<'a, 'h> {
    chars: Vec<char>,
    pos: usize,
    handler: &'h mut dyn Handler,
    open: Vec<String>,
    _text: std::marker::PhantomData<&'a str>,
}

/// Reads one document and reports it to `handler`.
pub fn parse(xml: &str, handler: &mut dyn Handler) -> Result<(), Stop> {
    let mut r = Reader {
        chars: xml.chars().collect(),
        pos: 0,
        handler,
        open: Vec::new(),
        _text: std::marker::PhantomData,
    };
    r.document()
}

impl Reader<'_, '_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn looking_at(&self, s: &str) -> bool {
        let mut i = self.pos;
        for c in s.chars() {
            if self.chars.get(i) != Some(&c) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn skip_space(&mut self) -> bool {
        let start = self.pos;
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
        self.pos > start
    }

    fn name(&mut self) -> Result<String, Stop> {
        let start = self.pos;
        match self.peek() {
            Some(c) if is_name_start(c) => self.pos += 1,
            _ => return malformed("a name was expected"),
        }
        while self.peek().is_some_and(is_name_char) {
            self.pos += 1;
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }

    fn thrown(result: Result<(), String>) -> Result<(), Stop> {
        result.map_err(Stop::Thrown)
    }

    fn document(&mut self) -> Result<(), Stop> {
        // Prolog: declaration, comments, processing instructions, white space.
        if self.looking_at("<?xml") && self.chars.get(5).is_some_and(|c| c.is_whitespace()) {
            self.until("?>")?;
        }
        self.misc()?;
        if self.peek() != Some('<') {
            return malformed("content is not allowed in prolog");
        }
        if self.looking_at("<!DOCTYPE") {
            return malformed("document type declarations are not supported");
        }
        self.pos += 1;
        self.start_tag()?;
        while !self.open.is_empty() {
            self.content()?;
        }
        self.misc()?;
        if self.pos < self.chars.len() {
            return malformed("markup after the root element");
        }
        Ok(())
    }

    /// Comments, processing instructions and white space outside the root element.
    fn misc(&mut self) -> Result<(), Stop> {
        loop {
            self.skip_space();
            if self.looking_at("<!--") {
                self.comment()?;
            } else if self.looking_at("<?") {
                self.instruction()?;
            } else {
                return Ok(());
            }
        }
    }

    fn until(&mut self, end: &str) -> Result<(), Stop> {
        while self.pos < self.chars.len() {
            if self.looking_at(end) {
                self.pos += end.chars().count();
                return Ok(());
            }
            if !is_xml_char(self.chars[self.pos]) {
                return malformed("invalid character");
            }
            self.pos += 1;
        }
        malformed("unexpected end of document")
    }

    fn comment(&mut self) -> Result<(), Stop> {
        self.pos += 4;
        loop {
            if self.looking_at("--") {
                if self.looking_at("-->") {
                    self.pos += 3;
                    return Ok(());
                }
                return malformed("-- inside a comment");
            }
            match self.peek() {
                Some(c) if is_xml_char(c) => self.pos += 1,
                Some(_) => return malformed("invalid character"),
                None => return malformed("unexpected end of document"),
            }
        }
    }

    fn instruction(&mut self) -> Result<(), Stop> {
        self.pos += 2;
        let target = self.name()?;
        if target.eq_ignore_ascii_case("xml") {
            return malformed("an XML declaration is only allowed at the start");
        }
        self.until("?>")
    }

    /// After `<`: a start tag or an empty element.
    fn start_tag(&mut self) -> Result<(), Stop> {
        let name = self.name()?;
        let mut attributes = Attributes::default();
        loop {
            let spaced = self.skip_space();
            match self.peek() {
                Some('>') => {
                    self.pos += 1;
                    Self::thrown(self.handler.start(&name, &attributes))?;
                    self.open.push(name);
                    return Ok(());
                }
                Some('/') => {
                    if self.chars.get(self.pos + 1) != Some(&'>') {
                        return malformed("/ must be followed by >");
                    }
                    self.pos += 2;
                    Self::thrown(self.handler.start(&name, &attributes))?;
                    return Self::thrown(self.handler.end(&name));
                }
                Some(_) if spaced => {
                    let key = self.name()?;
                    self.skip_space();
                    if self.peek() != Some('=') {
                        return malformed("attribute without a value");
                    }
                    self.pos += 1;
                    self.skip_space();
                    let value = self.attribute_value()?;
                    if attributes.get(&key).is_some() {
                        return malformed("attribute specified twice");
                    }
                    attributes.0.push((key, value));
                }
                Some(_) => {
                    return malformed("element type must be followed by attributes, > or />")
                }
                None => return malformed("unexpected end of document"),
            }
        }
    }

    fn attribute_value(&mut self) -> Result<String, Stop> {
        let quote = match self.peek() {
            Some(q @ ('"' | '\'')) => q,
            _ => return malformed("attribute value must be quoted"),
        };
        self.pos += 1;
        let mut value = String::new();
        loop {
            match self.peek() {
                None => return malformed("unexpected end of document"),
                Some(c) if c == quote => {
                    self.pos += 1;
                    return Ok(value);
                }
                Some('<') => return malformed("< in an attribute value"),
                Some('&') => {
                    self.pos += 1;
                    value.push(self.reference()?);
                }
                // Attribute-value normalisation: white space becomes a blank (CR LF a single one).
                Some('\r') => {
                    self.pos += 1;
                    if self.peek() == Some('\n') {
                        self.pos += 1;
                    }
                    value.push(' ');
                }
                Some('\t' | '\n') => {
                    self.pos += 1;
                    value.push(' ');
                }
                Some(c) if is_xml_char(c) => {
                    self.pos += 1;
                    value.push(c);
                }
                Some(_) => return malformed("invalid character"),
            }
        }
    }

    /// After `&`: a character reference or one of the five predefined entities.
    fn reference(&mut self) -> Result<char, Stop> {
        let end = match self.chars[self.pos..]
            .iter()
            .take(12)
            .position(|c| *c == ';')
        {
            Some(i) => self.pos + i,
            None => return malformed("reference without ;"),
        };
        let body: String = self.chars[self.pos..end].iter().collect();
        self.pos = end + 1;
        let c = if let Some(hex) = body.strip_prefix("#x") {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(dec) = body.strip_prefix('#') {
            dec.parse::<u32>()
                .ok()
                .filter(|_| dec.chars().all(|c| c.is_ascii_digit()))
                .and_then(char::from_u32)
        } else {
            match body.as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => None,
            }
        };
        match c {
            Some(c) if is_xml_char(c) => Ok(c),
            _ => malformed("unknown entity or invalid character reference"),
        }
    }

    /// One call of the entity scanner's `scanContent`: line breaks (each as `\n`), then
    /// text up to the next line break, `<`, `&`, `]` or a character that needs a closer look.
    fn scan(&mut self, out: &mut String) {
        loop {
            match self.peek() {
                Some('\n') => self.pos += 1,
                Some('\r') => {
                    self.pos += 1;
                    if self.peek() == Some('\n') {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
            out.push('\n');
        }
        while let Some(c) = self.peek() {
            let plain = (c >= ' ' || c == '\t') && !matches!(c, '<' | '&' | ']') && c <= '\u{FFFD}';
            if !plain {
                break;
            }
            out.push(c);
            self.pos += 1;
        }
    }

    /// A run of `]`; `]]>` is not allowed in text.
    fn brackets(&mut self, out: &mut String) -> Result<(), Stop> {
        let mut run = 0;
        while self.peek() == Some(']') {
            out.push(']');
            self.pos += 1;
            run += 1;
        }
        if run >= 2 && self.peek() == Some('>') {
            return malformed("]]> in content");
        }
        Ok(())
    }

    /// One step inside an element: a tag, a reference or a piece of text.
    fn content(&mut self) -> Result<(), Stop> {
        match self.peek() {
            None => malformed("unexpected end of document"),
            Some('<') => self.markup(),
            Some('&') => {
                self.pos += 1;
                let c = self.reference()?;
                Self::thrown(self.handler.text(&c.to_string()))
            }
            Some(_) => {
                let mut text = String::new();
                self.scan(&mut text);
                if self.peek() == Some('<') {
                    return Self::thrown(self.handler.text(&text));
                }
                let mut after_bracket = false;
                if self.peek() == Some(']') {
                    self.brackets(&mut text)?;
                    after_bracket = true;
                }
                match self.peek() {
                    Some('&') if !after_bracket => {}
                    Some(c) if !after_bracket && c > '\u{FFFF}' => {
                        text.push(c);
                        self.pos += 1;
                    }
                    Some(c) if !after_bracket && !matches!(c, '\n' | '\r') => {
                        debug_assert!(!is_xml_char(c) || c == '<');
                        return malformed("invalid character");
                    }
                    None if !after_bracket => return malformed("unexpected end of document"),
                    _ => {
                        self.scan(&mut text);
                        if self.peek() == Some(']') {
                            self.brackets(&mut text)?;
                        }
                    }
                }
                if text.is_empty() {
                    // Only reachable at the end of the document.
                    return malformed("unexpected end of document");
                }
                Self::thrown(self.handler.text(&text))
            }
        }
    }

    /// At `<` inside an element.
    fn markup(&mut self) -> Result<(), Stop> {
        if self.looking_at("</") {
            self.pos += 2;
            let name = self.name()?;
            self.skip_space();
            if self.peek() != Some('>') {
                return malformed("end tag must end with >");
            }
            self.pos += 1;
            if self.open.last() != Some(&name) {
                return malformed("end tag does not match the open element");
            }
            self.open.pop();
            Self::thrown(self.handler.end(&name))
        } else if self.looking_at("<!--") {
            self.comment()
        } else if self.looking_at("<![CDATA[") {
            self.pos += 9;
            let start = self.pos;
            while self.pos < self.chars.len() && !self.looking_at("]]>") {
                if !is_xml_char(self.chars[self.pos]) {
                    return malformed("invalid character");
                }
                self.pos += 1;
            }
            if self.pos >= self.chars.len() {
                return malformed("unexpected end of document");
            }
            let text: String = self.chars[start..self.pos]
                .iter()
                .collect::<String>()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            self.pos += 3;
            if text.is_empty() {
                return Ok(());
            }
            Self::thrown(self.handler.text(&text))
        } else if self.looking_at("<?") {
            self.instruction()
        } else {
            self.pos += 1;
            self.start_tag()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Handler for Log {
        fn start(&mut self, name: &str, a: &Attributes) -> Result<(), String> {
            let attrs: Vec<String> = a.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
            self.0.push(format!("<{name} {}>", attrs.join(",")));
            if name == "boom" {
                return Err("boom".into());
            }
            Ok(())
        }
        fn text(&mut self, text: &str) -> Result<(), String> {
            self.0.push(format!("{text:?}"));
            Ok(())
        }
        fn end(&mut self, name: &str) -> Result<(), String> {
            self.0.push(format!("</{name}>"));
            Ok(())
        }
    }

    fn run(xml: &str) -> (Vec<String>, Result<(), Stop>) {
        let mut log = Log::default();
        let result = parse(xml, &mut log);
        (log.0, result)
    }

    #[test]
    fn events() {
        let (log, result) = run("<a x=\"1\" y='a&amp;b\tc'>\n<b/>t1\r\nt2\nt3<c>A&amp;B</c></a>");
        assert_eq!(result, Ok(()));
        assert_eq!(
            log,
            [
                "<a x=1,y=a&b c>",
                "\"\\n\"",
                "<b >",
                "</b>",
                "\"t1\\nt2\"",
                "\"\\nt3\"",
                "<c >",
                "\"A\"",
                "\"&\"",
                "\"B\"",
                "</c>",
                "</a>"
            ]
        );
    }

    #[test]
    fn failures() {
        assert!(matches!(run("<a><b></a>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a x=1></a>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a>&nbsp;</a>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a>A & B</a>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a/><b/>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("x<a/>").1, Err(Stop::Malformed(_))));
        assert!(matches!(run("<a x='1' x='2'/>").1, Err(Stop::Malformed(_))));
        // The handler's failure comes first when it is first in the document.
        assert_eq!(run("<a><boom/><b></a>").1, Err(Stop::Thrown("boom".into())));
        let (log, result) = run("<a>x<b></a>");
        assert!(matches!(result, Err(Stop::Malformed(_))));
        assert_eq!(log, ["<a >", "\"x\"", "<b >"]);
    }
}
