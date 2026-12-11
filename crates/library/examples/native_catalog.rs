//! Read-only installed-content acceptance check. Writes only a temporary Deckard index.
use deckard_library::*;
use std::io::Write;
fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let t = tempfile::tempdir().unwrap();
    let index = t.path().join("index.db");
    if args.next_if(|arg| arg == "--browser-index").is_some() {
        let path = args.next().expect("--browser-index requires a refreshed Deckard database");
        assert!(args.next().is_none(), "--browser-index takes one path");
        let source = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        source.execute("VACUUM INTO ?1", [index.to_str().unwrap()]).unwrap();
        let library = Library::new(ni::default_path(), &index).unwrap();
        export_catalogs(&library);
        return;
    }
    let export = args.next_if(|arg| arg == "--browser-jsonl").is_some();
    let request = deckard_ni_content::DiscoveryRequest::from_environment(args.map(Into::into).collect()).unwrap();
    let discovery = deckard_ni_content::discover(&request);
    let mut library = Library::new(None, &index).unwrap();
    library.begin_scan(ScanRequest { generation: 1, discovery, manual: vec![] }).unwrap();
    loop {
        let p = library.scan_step(64).unwrap();
        if p.finished {
            eprintln!("{} indexed; {} issues", p.processed, p.issues.len());
            for issue in p.issues.iter().take(10) {
                eprintln!("{issue}");
            }
            break;
        }
    }
    if export {
        library.prepare_browser_catalogs().unwrap();
        export_catalogs(&library);
        return;
    }
    for kind in Kind::ALL {
        let r = library.query(&Query { kind, ..Default::default() });
        let mut products = std::collections::BTreeMap::<String, usize>::new();
        for i in r.items {
            if std::env::var_os("DECKARD_INDEX_ITEMS").is_some() {
                println!("ITEM\t{kind:?}\t{}", i.path.display());
            }
            *products.entry(i.product.unwrap_or_default()).or_default() += 1;
        }
        for (product, count) in products {
            println!("{product}\t{kind:?}\t{count}");
        }
    }
}

fn export_catalogs(library: &Library) {
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    for kind in Kind::ALL {
        for user in [false, true] {
            let catalog = library.ready_browser_catalog(BrowserContext { kind, user }).expect("current Browser catalog");
            let projection = catalog.project(&Default::default(), &Default::default());
            for row in projection.results.items.iter() {
                serde_json::to_writer(&mut output, row).unwrap();
                output.write_all(b"\n").unwrap();
            }
        }
    }
    output.flush().unwrap();
}
