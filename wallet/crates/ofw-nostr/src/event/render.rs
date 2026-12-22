use super::*;
use ofw_json::Quoted;
use std::fmt::{self, Display, Formatter, Write};

struct TagList<'a>(&'a Tags);
impl Display for TagList<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_char('[')?;
        for (i, tag) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_char(',')?;
            }
            f.write_char('[')?;
            for (j, s) in tag.iter().enumerate() {
                if j != 0 {
                    f.write_char(',')?;
                }
                Quoted(s).fmt(f)?;
            }
            f.write_char(']')?;
        }
        f.write_char(']')
    }
}

struct DigestWriter(Sha256);
impl Write for DigestWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.update(s.as_bytes());
        Ok(())
    }
}
impl Draft {
    /// Stream the canonical NIP-01 array into SHA-256 without copying its contents.
    pub fn id(&self, author: XOnlyPublicKey) -> Id {
        let mut out = DigestWriter(Sha256::new());
        write!(
            out,
            r#"[0,"{}",{},{},{},{}]"#,
            hex::encode(&author.serialize()),
            self.created_at,
            self.kind,
            TagList(&self.tags),
            Quoted(&self.content)
        )
        .expect("digest writes cannot fail");
        out.0.finalize().into()
    }
}

struct Count(usize);
impl Write for Count {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

struct Output(Encoded);
impl Write for Output {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 .0.push_bytes(s.as_bytes()).map_err(|_| fmt::Error)
    }
}
impl Event {
    fn render(&self, out: &mut impl Write) -> fmt::Result {
        let d = &self.draft;
        write!(
            out,
            concat!(
                r#"{{"id":"{}","pubkey":"{}","created_at":{},"kind":{},"#,
                r#""tags":{},"content":{},"sig":"{}"}}"#
            ),
            hex::encode(&self.id),
            hex::encode(&self.author.serialize()),
            d.created_at,
            d.kind,
            TagList(&d.tags),
            Quoted(&d.content),
            hex::encode(self.signature.as_ref())
        )
    }

    pub(crate) fn json_len(&self) -> usize {
        let mut count = Count(0);
        self.render(&mut count)
            .expect("counting writes cannot fail");
        count.0
    }

    /// Serialize the verified event directly into fixed-capacity wiping storage.
    pub fn json(&self) -> Text {
        self.framed_json("", "")
            .expect("the measured event fits and JSON is UTF-8")
    }

    pub(crate) fn framed_json(&self, prefix: &str, suffix: &str) -> Result<Text> {
        let size = prefix.len() + self.json_len() + suffix.len();
        let mut out = Output(Encoded(Secret::with_capacity(size)));
        out.write_str(prefix).map_err(|_| Error::Limit)?;
        self.render(&mut out).map_err(|_| Error::Limit)?;
        out.write_str(suffix).map_err(|_| Error::Limit)?;
        Text::checked(out.0)
    }
}
