//! Summary information of a package. Its strings use an ANSI code page of
//! their own, see <https://learn.microsoft.com/windows/win32/msi/codepage-summary>.
//! UTF-8 is not such a page, so it is never written here even when the
//! database needs it.
use super::{CODE_PAGES, Db, keeps, mismatch};
use crate::Result;
use crate::project::Project;
use msi::CodePage;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

const STREAM: &str = "\u{5}SummaryInformation";
const SUBJECT: u32 = 3;
const AUTHOR: u32 = 4;
/// The property set has one section, right after its two fixed headers.
const SECTION: usize = 48;
const STRING: u32 = 30;

pub(crate) struct Summary {
    page: CodePage,
    pub(crate) subject: String,
    pub(crate) author: String,
}

impl Summary {
    /// The product name and the publisher in the first page that keeps both.
    /// Mixed scripts fit no such page. The summary then carries the ASCII
    /// product ID, while the database still holds the full texts.
    pub(crate) fn of(project: &Project) -> Self {
        let (subject, author) = (project.display_name(), project.manufacturer());
        let page = CODE_PAGES
            .into_iter()
            .find(|page| keeps(*page, subject) && keeps(*page, author));
        let (page, subject, author) = match page {
            Some(page) => (page, subject, author),
            None => (CODE_PAGES[0], &*project.app_id, &*project.app_id),
        };
        Self {
            page,
            subject: subject.into(),
            author: author.into(),
        }
    }

    fn fields(&self) -> [(u32, Vec<u8>); 2] {
        [(SUBJECT, &self.subject), (AUTHOR, &self.author)]
            .map(|(id, text)| (id, self.page.encode(text)))
    }

    /// The `msi` crate reserves the UTF-8 length of a string, which damages
    /// the stream when the encoded text is shorter. ASCII text of the encoded
    /// length keeps its layout valid until [`Summary::fill`] replaces it.
    pub(super) fn reserve(&self, db: &mut Db) {
        let [subject, author] = self.fields().map(|(_, bytes)| "?".repeat(bytes.len()));
        let summary = db.summary_info_mut();
        summary.set_codepage(self.page);
        summary.set_subject(subject);
        summary.set_author(author);
    }

    pub(super) fn fill(&self, package: Vec<u8>) -> Result<Vec<u8>> {
        let mut file = cfb::CompoundFile::open(Cursor::new(package))?;
        let mut stream = file.open_stream(STREAM)?;
        let mut data = Vec::new();
        stream.read_to_end(&mut data)?;
        for (id, bytes) in self.fields() {
            let start = text(&data, id, bytes.len())
                .ok_or_else(|| mismatch("unexpected package summary layout"))?;
            stream.seek(SeekFrom::Start(start as u64))?;
            stream.write_all(&bytes)?;
        }
        stream.flush()?;
        drop(stream);
        file.flush()?;
        Ok(file.into_inner().into_inner())
    }

    pub(super) fn check(&self, db: &Db) -> Result<()> {
        let summary = db.summary_info();
        if summary.codepage() != self.page
            || summary.subject() != Some(&*self.subject)
            || summary.author() != Some(&*self.author)
        {
            return Err(mismatch("unexpected package summary"));
        }
        Ok(())
    }
}

/// Position of a string property that holds exactly `length` bytes.
fn text(data: &[u8], id: u32, length: usize) -> Option<usize> {
    let long = |at: usize| {
        let bytes = data.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let count = long(SECTION + 4)? as usize;
    let entry = (0..count)
        .map(|i| SECTION + 8 + i * 8)
        .find(|at| long(*at) == Some(id))?;
    let value = SECTION + long(entry + 4)? as usize;
    let start = value + 8;
    let sized = long(value)? == STRING && long(value + 4)? as usize == length + 1;
    (sized && data.get(start + length) == Some(&0)).then_some(start)
}
