//! Files made to exhaust the reader, and valid ones that it met wrongly.
use super::*;
use std::io::Read;

type Raw16 = Vec<u16>;

/// The way Windows Installer names the stream of a table.
fn packed_name(name: &str) -> String {
    const DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    let digits: Vec<_> = name.chars().map(|c| DIGITS.find(c).unwrap()).collect();
    let pairs = digits.chunks(2).map(|pair| match pair {
        [a, b] => 0x3800 + (b << 6) + a,
        _ => 0x4800 + pair[0],
    });
    let name = pairs.map(|n| char::from_u32(n as u32).unwrap());
    std::iter::once('\u{4840}').chain(name).collect()
}

/// A package whose streams are replaced as they are, without any checks.
fn crafted(
    change: impl FnOnce(&mut cfb::CompoundFile<Cursor<Vec<u8>>>),
) -> Result<Contents, ReadError> {
    let db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    let bytes = db.into_inner().unwrap().into_inner();
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
    change(&mut file);
    file.flush().unwrap();
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("crafted.msi");
    std::fs::write(&path, file.into_inner().into_inner()).unwrap();
    open(&path)
}

fn put(file: &mut cfb::CompoundFile<Cursor<Vec<u8>>>, name: &str, bytes: &[u8]) {
    let mut stream = file.create_stream(name).unwrap();
    stream.write_all(bytes).unwrap();
    stream.flush().unwrap();
}

fn words(words: &Raw16) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// One table `T` of text columns, where every cell holds the first text.
fn wide(file: &mut cfb::CompoundFile<Cursor<Vec<u8>>>, columns: u16, rows: usize, page: u32) {
    let names: Vec<_> = (0..columns).map(|i| format!("C{i}")).collect();
    let texts: Vec<_> = ["T"]
        .into_iter()
        .chain(names.iter().map(String::as_str))
        .collect();
    let mut pool = page.to_le_bytes().to_vec();
    for text in &texts {
        pool.extend(words(&vec![text.len() as u16, 1]));
    }
    put(file, &packed_name("_StringPool"), &pool);
    put(file, &packed_name("_StringData"), texts.concat().as_bytes());
    put(file, &packed_name("_Tables"), &words(&vec![1]));
    // It describes the tables that were replaced.
    put(file, &packed_name("_Validation"), &[]);
    let kind = |i| if i == 0 { 0xAD48 } else { 0x9D48 };
    let catalog = [
        vec![1; columns.into()],
        (1..=columns).map(|i| i ^ 0x8000).collect(),
        (0..columns).map(|i| i + 2).collect(),
        (0..columns).map(kind).collect(),
    ];
    put(file, &packed_name("_Columns"), &words(&catalog.concat()));
    put(
        file,
        &packed_name("T"),
        &words(&vec![1; usize::from(columns) * rows]),
    );
}

#[test]
fn a_table_is_not_wider_or_longer_than_the_reader_can_take() {
    let read = |columns, rows, page| crafted(|file| wide(file, columns, rows, page));
    let usual = read(32, 1, 1252).unwrap();
    assert_eq!(usual.package.tables["T"].columns.len(), 32);
    assert_eq!(usual.package.tables["T"].rows.len(), 1);
    assert!(matches!(read(33, 1, 1252), Err(ReadError::Damaged(_))));
    // Windows Installer takes both, so they are not called damaged.
    assert!(matches!(
        read(1, 65_537, 1252),
        Err(ReadError::Unsupported(_))
    ));
    assert!(matches!(read(1, 1, 874), Err(ReadError::Unsupported(_))));
}

#[test]
fn texts_that_would_be_copied_many_times_are_refused_before_reading() {
    let summary = crafted(|file| put(file, "\u{5}SummaryInformation", &vec![0; 64 * 1024 + 1]));
    assert!(matches!(summary, Err(ReadError::TooLarge)));
    let long = |length: u32, columns: usize| {
        crafted(|file| {
            // An empty length means that the next number is the length.
            let mut pool = 1252_u32.to_le_bytes().to_vec();
            pool.extend(words(&vec![0, 1]));
            pool.extend(length.to_le_bytes());
            put(file, &packed_name("_StringPool"), &pool);
            put(
                file,
                &packed_name("_StringData"),
                &vec![b'x'; length as usize],
            );
            put(
                file,
                &packed_name("_Columns"),
                &words(&vec![1; columns * 4]),
            );
        })
    };
    assert!(matches!(
        long(8 * 1024 * 1024 + 1, 0),
        Err(ReadError::TooLarge)
    ));
    assert!(matches!(
        long(4 * 1024 * 1024, 1000),
        Err(ReadError::TooLarge)
    ));
}

#[test]
fn a_validation_table_cannot_repeat_a_long_text() {
    let read = |rows: usize| {
        crafted(|file| {
            // The third text is a long list of short values.
            let texts = ["T", "C", &"a;".repeat(20_000)];
            let mut pool = 1252_u32.to_le_bytes().to_vec();
            for text in texts {
                pool.extend(words(&vec![text.len() as u16, 1]));
            }
            put(file, &packed_name("_StringPool"), &pool);
            put(file, &packed_name("_StringData"), texts.concat().as_bytes());
            // Two references, a text, two long numbers, and the list.
            let cells = [2, 2, 2, 4, 4, 2, 2, 2, 2, 2];
            let values = [1, 2, 0, 0, 0, 0, 0, 0, 3, 0];
            let mut table = vec![];
            for (width, value) in cells.into_iter().zip(values) {
                let mut cell = vec![0; width];
                cell[0] = value;
                table.extend(cell.repeat(rows));
            }
            put(file, &packed_name("_Validation"), &table);
        })
    };
    assert!(matches!(read(1000), Err(ReadError::TooLarge)));
    assert!(!matches!(read(1), Err(ReadError::TooLarge)));
}

#[test]
fn a_summary_with_a_rare_code_page_is_not_called_damaged() {
    let found = crafted(|file| {
        let name = "\u{5}SummaryInformation";
        let mut bytes = vec![];
        file.open_stream(name)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        // The property 1 is a short number of type 2.
        let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        // The section begins here, and its list of properties after 8 bytes.
        let section = number(44);
        let mut entries = (section + 8..).step_by(8);
        let page = entries.find(|at| number(*at) == 1).unwrap();
        let at = section + number(page + 4) + 4;
        let mut changed = bytes.clone();
        changed[at..at + 2].copy_from_slice(&874_u16.to_le_bytes());
        put(file, name, &changed);
    });
    assert!(
        matches!(found, Err(ReadError::Unsupported(_))),
        "{:?}",
        found.err()
    );
}

#[test]
fn a_stream_of_a_table_that_does_not_exist_is_listed() {
    let found = crafted(|file| put(file, &packed_name("Ghost"), b"data"));
    let streams = found.unwrap().package.streams;
    assert_eq!(streams["!Ghost"].bytes, 4);
}

#[test]
fn storages_inside_each_other_end_at_a_known_depth() {
    let nested = |depth: usize| {
        crafted(|file| {
            let path = "/Inner".repeat(depth);
            file.create_storage_all(&path).unwrap();
            put(file, &format!("{path}/Data"), b"text");
        })
    };
    assert_eq!(nested(10).unwrap().package.storages["Inner"].bytes, 4);
    assert!(matches!(nested(40), Err(ReadError::TooLarge)));
}

#[test]
fn a_stream_of_another_program_does_not_hide_the_package() {
    let found = crafted(|file| {
        put(file, "Notes", b"plain");
        put(file, &packed_name("Notes")[3..], b"packed");
        put(file, "Notes (2)", b"own");
    });
    let streams = found.unwrap().package.streams;
    assert_eq!(
        streams.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Notes", "Notes (2)", "Notes (2) (2)"]
    );
    assert_eq!(streams["Notes"].bytes, 6);
    assert_eq!(streams["Notes (2)"].bytes, 5);
    assert_eq!(streams["Notes (2) (2)"].bytes, 3);
}

#[test]
fn a_hidden_property_is_hidden_in_the_window_too() {
    let mut db = database(&OLD);
    add(
        &mut db,
        "ControlEvent",
        "Dialog_* Control_* Event* Argument* Condition* Ordering#",
        &[
            "Dlg¦Next¦[TOKEN]¦leak one¦1¦1",
            "Dlg¦Next¦[PORT]¦8080¦1¦2",
            "Dlg¦Next¦[OTHER]¦[PORT]¦1¦3",
        ],
    );
    add(
        &mut db,
        "CheckBox",
        "Property* Value",
        &["TOKEN¦leak two", "PORT¦1"],
    );
    let rows = &["OTHER¦1¦leak three¦Name", "PORT¦1¦8080¦Name"];
    add(&mut db, "ComboBox", "Property* Order*# Value Text", rows);
    let row = vec![text("Esc"), Raw::Int(51), text("TOKEN"), text("[\\l][\\e]")];
    db.insert_rows(Insert::into("CustomAction").row(row))
        .unwrap();
    let folder = TempDir::new().unwrap();
    let contents = open(&save(&folder, "hidden.msi", db)).unwrap();
    let texts = format!("{:?}", show(&contents));
    for leak in ["leak one", "leak two", "leak three", "[\\\\l]"] {
        assert!(!texts.contains(leak), "{leak}");
    }
    let events = contents.table("ControlEvent");
    assert!(
        events
            .iter()
            .any(|item| shown(&item.title).contains("8080"))
    );
    assert!(
        contents
            .table("CheckBox")
            .iter()
            .any(|item| fact_named(item, "Value") == "1")
    );
}

/// Everything that leaves the reader, as the window and the report get it.
fn show(contents: &Contents) -> Vec<String> {
    let tables = contents.tables().into_iter();
    let rows = tables.flat_map(|(name, _)| contents.table(&name));
    let sections = contents.sections.iter().flat_map(|s| s.items.clone());
    rows.chain(sections)
        .map(|item| {
            let facts: Vec<_> = item.facts.iter().map(|fact| shown(&fact.value)).collect();
            format!("{} {} {facts:?}", shown(&item.title), item.source.key)
        })
        .collect()
}

fn fact_named(item: &Item, name: &str) -> String {
    let named = |label: &Label| matches!(label, Label::Name(found) if &**found == name);
    let found = item.facts.iter().find(|fact| named(&fact.label));
    found.map(|fact| shown(&fact.value)).unwrap_or_default()
}

#[test]
fn a_text_of_the_summary_cannot_claim_more_than_the_summary_holds() {
    const SUMMARY: &str = "\u{5}SummaryInformation";
    let claiming = |length: u32| {
        crafted(|file| {
            let mut bytes = vec![];
            let mut stream = file.open_stream(SUMMARY).unwrap();
            stream.read_to_end(&mut bytes).unwrap();
            drop(stream);
            let at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
            let section = at(44);
            let places = (0..at(section + 4)).map(|i| section + at(section + 12 + i * 8));
            let text = places.clone().find(|place| at(*place) == 30).unwrap();
            if length > 0 {
                bytes[text + 4..text + 8].copy_from_slice(&length.to_le_bytes());
            }
            put(file, SUMMARY, &bytes);
        })
    };
    assert!(claiming(0).is_ok());
    let found = claiming(u32::MAX).unwrap_err().to_string();
    assert!(found.contains("longer than the summary"), "{found}");
}

#[test]
fn an_allocation_table_cannot_be_listed_twice() {
    let db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    let whole = db.into_inner().unwrap().into_inner();
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("listed.msi");
    let read = |bytes: &[u8]| {
        std::fs::write(&path, bytes).unwrap();
        open(&path).map_err(|e| e.to_string())
    };
    assert!(read(&whole).is_ok());
    // The list starts at 76. Its second place names the first table again.
    let mut twice = whole.clone();
    twice.copy_within(76..80, 80);
    let found = read(&twice).unwrap_err();
    assert!(found.contains("listed twice"), "{found}");
    // The next part of the list is the sector that holds it.
    let mut endless = whole.clone();
    endless[68..72].copy_from_slice(&u32::MAX.wrapping_sub(5).to_le_bytes());
    assert!(read(&endless).is_err());
}

#[test]
fn empty_texts_and_repeated_keys_have_a_limit_too() {
    let entries =
        |count: usize| crafted(|file| put(file, &packed_name("_StringPool"), &vec![0; count * 4]));
    assert!(matches!(
        entries(2 * 1024 * 1024 + 1),
        Err(ReadError::TooLarge)
    ));
    // The rows share one text in memory, but every row spells out its key.
    let repeated = |rows: usize| {
        let mut package = contents(&OLD).package;
        let key: std::sync::Arc<str> = "k".repeat(1024 * 1024).into();
        let table = package.tables.get_mut("Property").unwrap();
        let row = || vec![Cell::Text(key.clone()), Cell::Text("value".into())];
        table.rows.extend((0..rows).map(|_| row()));
        Contents::new(package)
    };
    assert!(repeated(1).is_ok());
    assert!(matches!(repeated(33), Err(ReadError::TooLarge)));
}
