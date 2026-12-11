use super::*;

fn write_nicnt(root: &Path, registration: &str, artwork_name: &str, tile: [u8; 3], logo: [u8; 3]) {
    std::fs::create_dir_all(root).unwrap();
    let mtd = b"/\\ NI FC MTD  /\\";
    let toc = b"/\\ NI FC TOC  /\\";
    let mut bytes = vec![0; 515_072];
    bytes[..16].copy_from_slice(mtd);
    bytes[512_256..512_272].copy_from_slice(mtd);
    bytes[512_512] = 1;
    bytes[512_520..512_528].fill(0xf0);
    bytes[512_528] = 2;
    bytes[512_544..512_560].copy_from_slice(toc);
    let hints = format!("<ProductHints><Product><Name>{artwork_name}</Name><RegKey>{registration}</RegKey></Product></ProductHints>");
    bytes[256..256 + hints.len()].copy_from_slice(hints.as_bytes());
    for (index, (file, color)) in [("MST_artwork.png", tile), ("MST_logo.png", logo)].into_iter().enumerate() {
        let record = 513_152 + index * 640;
        let offset = (bytes.len() - 515_072) as u64;
        bytes[record..record + 8].copy_from_slice(&offset.to_le_bytes());
        bytes[record + 8] = index as u8 + 1;
        let path = format!(".PAResources|image|{artwork_name}|{file}");
        for (pair, ch) in bytes[record + 32..record + 640].chunks_exact_mut(2).zip(path.encode_utf16()) {
            pair.copy_from_slice(&ch.to_le_bytes());
        }
        let mut png = png::Encoder::new(&mut bytes, 1, 1);
        png.set_color(png::ColorType::Rgb);
        png.write_header().unwrap().write_image_data(&color).unwrap();
    }
    let length = (bytes.len() - 515_072) as u64;
    bytes[512_536..512_544].copy_from_slice(&length.to_le_bytes());
    bytes[514_432..514_440].copy_from_slice(&length.to_le_bytes());
    bytes[514_440..514_448].fill(0xf1);
    bytes[514_464..514_480].copy_from_slice(toc);
    std::fs::write(root.join("product.nicnt"), bytes).unwrap();
}

fn registered(root: &Path, name: &str) -> deckard_ni_content::Installation {
    deckard_ni_content::Installation::registered("fixture", name, Some(root.to_owned()), None)
}

fn browser_colors(ni: &NiPictures, name: &str) -> [Option<[u8; 4]>; 2] {
    ni.browser_images(name).map(|image| image.map(|(_, _, pixels)| pixels[0]))
}

#[test]
fn browser_embedded_artwork_fills_each_missing_role_after_exact_loose() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let [embedded_tile, embedded_logo, loose_tile, loose_logo] = [[60, 2, 1], [70, 2, 1], [80, 2, 1], [90, 2, 1]];
    let rgba = |rgb: [u8; 3]| Some([rgb[0], rgb[1], rgb[2], 255]);
    let shared = root.join("shared");
    let cases = [
        ("No Loose", [rgba(embedded_tile), rgba(embedded_logo)]),
        ("Loose Tile", [rgba(loose_tile), rgba(embedded_logo)]),
        ("Loose Logo", [rgba(embedded_tile), rgba(loose_logo)]),
        ("Both Loose", [rgba(loose_tile), rgba(loose_logo)]),
        ("Unrelated Registration", [None, None]),
    ];
    let installations: Vec<_> = cases
        .iter()
        .map(|(name, _)| {
            let install = root.join(name);
            let registration = if *name == "Unrelated Registration" { "Other" } else { name };
            write_nicnt(&install, registration, name, embedded_tile, embedded_logo);
            registered(&install, name)
        })
        .collect();
    write_picture(&shared, "Loose Tile/MST_artwork.png", loose_tile);
    write_picture(&shared, "Loose Logo/MST_logo.png", loose_logo);
    write_picture(&shared, "Both Loose/MST_artwork.png", loose_tile);
    write_picture(&shared, "Both Loose/MST_logo.png", loose_logo);
    let mut ni = catalog_pictures(1, &[shared], &[]);
    ni.add_installation_resources(&installations, &Default::default());
    for (name, expected) in cases {
        assert_eq!(browser_colors(&ni, name), expected, "{name}");
    }
}

#[test]
fn kontakt_browser_uses_the_installed_factory_library_thumbnail_as_a_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let shared = tmp.path().join("shared");
    write_picture(&shared, "Kontakt Factory Library 2/MST_artwork.png", [40, 4, 0]);
    write_picture(&shared, "Kontakt Factory Library 2/MST_logo.png", [41, 4, 0]);
    let ni = catalog_pictures(1, std::slice::from_ref(&shared), &[]);
    assert_eq!(browser_colors(&ni, "Kontakt"), [Some([40, 4, 0, 255]), None]);
    assert!(ni.lookup("Kontakt").is_none());

    write_picture(&shared, "Kontakt/MST_artwork.png", [60, 2, 1]);
    write_picture(&shared, "Kontakt/MST_logo.png", [70, 2, 1]);
    let ni = catalog_pictures(2, &[shared], &[]);
    assert_eq!(browser_colors(&ni, "Kontakt"), [Some([60, 2, 1, 255]), Some([70, 2, 1, 255])]);
}

#[test]
fn verified_registration_alias_uses_exact_loose_and_embedded_before_compatibility() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("shared");
    let install = tmp.path().join("registered");
    write_nicnt(&install, "Synthesis 8", "Synthesis VIII", [12, 3, 0], [13, 3, 0]);
    write_picture(&primary, "Synthesis/MST_artwork.png", [40, 4, 0]);
    write_picture(&primary, "Synthesis/MST_logo.png", [41, 4, 0]);
    write_picture(&primary, "Synthesis VIII/MST_artwork.png", [30, 2, 0]);
    let mut ni = catalog_pictures(1, &[primary], &[]);
    ni.add_installation_resources(&[registered(&install, "Synthesis 8")], &Default::default());
    let expected = [Some([30, 2, 0, 255]), Some([13, 3, 0, 255])];
    assert_eq!(browser_colors(&ni, "Synthesis 8"), expected);
    assert_eq!(browser_colors(&ni, "Synthesis VIII"), expected);
}

#[test]
fn exact_embedded_name_precedes_lossy_loose_picture_key() {
    let tmp = tempfile::tempdir().unwrap();
    let shared = tmp.path().join("shared");
    let install = tmp.path().join("registered");
    write_nicnt(&install, "Atlas (Deluxe)", "Atlas (Deluxe)", [12, 3, 0], [13, 3, 0]);
    write_picture(&shared, "Atlas/MST_artwork.png", [40, 4, 0]);
    write_picture(&shared, "Atlas/MST_logo.png", [41, 4, 0]);
    let mut ni = catalog_pictures(1, &[shared], &[]);
    ni.add_installation_resources(&[registered(&install, "Atlas (Deluxe)")], &Default::default());
    assert_eq!(browser_colors(&ni, "Atlas (Deluxe)"), [Some([12, 3, 0, 255]), Some([13, 3, 0, 255])]);
    assert_eq!(browser_colors(&ni, "Atlas (VST3)"), [Some([40, 4, 0, 255]), Some([41, 4, 0, 255])]);
}

#[test]
fn ambiguous_embedded_alias_has_no_artwork() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("first");
    let b = tmp.path().join("second");
    write_nicnt(&a, "First Registration", "Atlas", [12, 3, 0], [13, 3, 0]);
    write_nicnt(&b, "Second Registration", "Atlas", [22, 3, 0], [23, 3, 0]);
    let mut ni = catalog_pictures(1, &[], &[]);
    ni.add_installation_resources(&[registered(&a, "First Registration"), registered(&b, "Second Registration")], &Default::default());
    assert_eq!(browser_colors(&ni, "Atlas"), [None, None]);
    assert_eq!(browser_colors(&ni, "First Registration"), [Some([12, 3, 0, 255]), Some([13, 3, 0, 255])]);
    assert_eq!(browser_colors(&ni, "Second Registration"), [Some([22, 3, 0, 255]), Some([23, 3, 0, 255])]);
}

#[test]
fn replaced_installation_and_modified_archive_refresh_the_picture_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let first = tmp.path().join("first");
    let next = tmp.path().join("next");
    write_nicnt(&first, "Atlas", "Atlas", [12, 3, 0], [13, 3, 0]);
    write_nicnt(&next, "Atlas", "Atlas", [22, 3, 0], [23, 3, 0]);
    let mut ni = catalog_pictures(1, &[], &[]);
    ni.add_installation_resources(&[registered(&first, "Atlas")], &Default::default());
    let mut replacement = catalog_pictures(2, &[], &[]);
    replacement.add_installation_resources(&[registered(&next, "Atlas")], &ni.embedded);
    assert_eq!(browser_colors(&replacement, "Atlas"), [Some([22, 3, 0, 255]), Some([23, 3, 0, 255])]);

    write_nicnt(&next, "Atlas", "Atlas", [32, 3, 0], [33, 3, 0]);
    std::fs::OpenOptions::new()
        .write(true)
        .open(next.join("product.nicnt"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
        .unwrap();
    let mut refreshed = catalog_pictures(3, &[], &[]);
    refreshed.add_installation_resources(&[registered(&next, "Atlas")], &replacement.embedded);
    assert_eq!(browser_colors(&refreshed, "Atlas"), [Some([32, 3, 0, 255]), Some([33, 3, 0, 255])]);

    let mut removed = catalog_pictures(4, &[], &[]);
    removed.add_installation_resources(&[], &refreshed.embedded);
    assert_eq!(browser_colors(&removed, "Atlas"), [None, None]);
}

#[test]
#[ignore = "requires a local Native Access index and installed content"]
fn installed_factory_instrument_artwork_audit() {
    let index = std::env::var_os("DECKARD_TEST_ARTWORK_INDEX").expect("set DECKARD_TEST_ARTWORK_INDEX");
    let db = rusqlite::Connection::open_with_flags(PathBuf::from(index), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = db
        .prepare(
            "SELECT DISTINCT json_extract(n.item,'$.product'), p.name, i.id FROM native_items n
         JOIN native_products p ON p.product=n.product
         JOIN native_selection s ON s.product=n.product
         JOIN native_installations i ON i.id=s.installation
         WHERE json_extract(n.item,'$.kind')='Instrument' AND json_extract(n.item,'$.user')=0
         AND json_extract(n.item,'$.product') IS NOT NULL AND i.available=1 ORDER BY 1, 2, 3",
        )
        .unwrap();
    let products =
        statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))).unwrap();
    let explicit = std::env::var_os("DECKARD_TEST_WINE_PREFIX").map(PathBuf::from).into_iter().collect();
    let request = deckard_ni_content::DiscoveryRequest::from_environment(explicit).unwrap();
    let report = deckard_ni_content::discover(&request);
    let installations = deckard_ni_content::select_installations(&report);
    let ni = catalog_installations(1, &installations, &Default::default());
    let surface = deckard_surface::Surface::new();
    for (product, registered_name, id) in products.map(Result::unwrap) {
        let install = installations.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("missing selected installation {id}"));
        let key = format!("artwork:{}", product.trim().to_lowercase());
        ni.load_browser_product(&surface, &product, &key);
        let entry = ni.lookup(&product).unwrap_or_default();
        eprintln!(
            "{product}\t{registered_name}\t{}\t{}\t{:?}\t{:?}\t{:?}\t{:?}",
            surface.has_picture(&key, true),
            surface.has_picture(&key, false),
            entry.artwork,
            entry.logo,
            entry.plugin,
            install.root
        );
    }
    assert!(surface.has_picture("artwork:kontakt", true), "Kontakt should have a Browser thumbnail");

    let cases = ["Hypha", "Reaktor Prism", "Reaktor Spark R2", "The Finger R2"];
    let verify: Vec<_> = installations.into_iter().filter(|i| cases.contains(&i.name.as_str())).collect();
    let mut archived = catalog_pictures(1, &[], &[]);
    archived.add_installation_resources(&verify, &Default::default());
    for (registration, display) in [("Reaktor Prism", "Prism"), ("Reaktor Spark R2", "Spark")] {
        let install = verify.iter().find(|i| i.name == registration).unwrap();
        let bytes = std::fs::read(install.root.as_ref().unwrap().join(format!("{display}.nicnt"))).unwrap();
        let artwork = deckard_ni_content::resources::nicnt_artwork(&bytes, registration).unwrap();
        let loose = ni.lookup(display).unwrap().artwork.unwrap();
        let loose = loose.parent().unwrap();
        for (role, names) in [(artwork.thumbnail, ["MST_artwork.png", "VB_artwork.png"]), (artwork.logo, ["MST_logo.png", "VB_logo.png"])] {
            for (image, name) in role.into_iter().zip(names) {
                assert_eq!(image.unwrap(), std::fs::read(loose.join(name)).unwrap(), "{display} {name}");
            }
        }
    }
    for product in cases.into_iter().chain(["Prism", "Spark"]) {
        assert_mk3_browser_artwork(&archived, product);
        assert_mk3_browser_artwork(&ni, product);
    }
    assert_mk3_browser_artwork(&ni, "FM8");
}

fn assert_mk3_browser_artwork(ni: &NiPictures, product: &str) {
    use deckard_mk3::Event;
    use deckard_surface::{BrowserView, Surface, View};
    let key = format!("artwork:{}", product.to_lowercase());
    let mut surface = Surface::new();
    let view = View {
        browser_open: true,
        browser: BrowserView { kind: 3, products: vec![product.into()], product: Some(0), ..Default::default() },
        ..Default::default()
    };
    let now = std::time::Instant::now();
    surface.event(&Event::Button("BUTTON_BROWSE", true), &view, now);
    surface.event(&Event::Button("BUTTON_BROWSE", false), &view, now);
    assert_eq!(surface.page(), "browse");
    let before = surface.picture(&view);
    ni.load_browser_product(&surface, product, &key);
    let after = surface.picture(&view);
    for (thumb, x0, x1, y0, y1) in [(true, 21, 155, 42, 108), (false, 480, 720, 36, 232)] {
        assert!(surface.has_picture(&key, thumb), "{product}, thumbnail={thumb}");
        assert!(
            (y0..y1).any(|y| before[y * 960 + x0..y * 960 + x1] != after[y * 960 + x0..y * 960 + x1]),
            "{product}, thumbnail={thumb} did not render"
        );
    }
}

fn write_picture(root: &Path, file: &str, rgb: [u8; 3]) -> PathBuf {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut png = png::Encoder::new(std::fs::File::create(&path).unwrap(), 1, 1);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&rgb).unwrap();
    path
}

#[test]
fn refresh_reuses_loose_artwork_in_both_roots_and_rechecks_replacements() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("primary");
    let fallback = tmp.path().join("fallback");
    let mut install = registered(tmp.path(), "Refresh fixture");
    install.image_roots.push(primary.clone());
    install.fallback_image_roots.push(fallback.clone());
    let installs = [install];
    let tile = write_picture(&primary, "Refresh fixture/MST_artwork.png", [1, 2, 3]);
    write_picture(&fallback, "Refresh fixture/VB_artwork.png", [4, 5, 6]);
    let logo = write_picture(&fallback, "Refresh fixture/MST_logo.png", [7, 8, 9]);
    write_picture(&fallback, "Refresh fixture/VB_logo.png", [10, 11, 12]);
    let first = catalog_installations(1, &installs, &Default::default());
    let second = catalog_installations(2, &installs, &first);
    for (before, after) in first.browser_images("Refresh fixture").into_iter().zip(second.browser_images("Refresh fixture")) {
        assert_eq!(before.unwrap().2.as_ptr(), after.unwrap().2.as_ptr(), "reuse decoded pixels from both roots");
    }

    std::fs::remove_file(tile).unwrap();
    std::fs::write(&logo, b"broken PNG").unwrap();
    let third = catalog_installations(3, &installs, &second);
    assert_eq!(browser_colors(&third, "Refresh fixture"), [Some([4, 5, 6, 255]), Some([10, 11, 12, 255])]);

    let fourth = catalog_installations(4, &installs, &third);
    assert!(Arc::ptr_eq(&third.decoded[&logo], &fourth.decoded[&logo]), "reuse an unchanged decode failure");

    write_picture(&fallback, "Refresh fixture/MST_logo.png", [13, 14, 15]);
    let repaired = catalog_installations(5, &installs, &fourth);
    assert_eq!(browser_colors(&repaired, "Refresh fixture"), [Some([4, 5, 6, 255]), Some([13, 14, 15, 255])]);
}

#[test]
fn refresh_decodes_same_length_replacement_with_new_timestamp() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("primary");
    let file = "Refresh fixture/MST_artwork.png";
    let path = write_picture(&primary, file, [1, 2, 3]);
    let mut install = registered(tmp.path(), "Refresh fixture");
    install.image_roots.push(primary.clone());
    let installs = [install];
    let first = catalog_installations(1, &installs, &Default::default());
    let length = std::fs::metadata(&path).unwrap().len();

    write_picture(&primary, file, [4, 5, 6]);
    let new_time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(new_time).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), length);
    let refreshed = catalog_installations(2, &installs, &first);
    assert_eq!(browser_colors(&refreshed, "Refresh fixture")[0], Some([4, 5, 6, 255]));
}

#[test]
fn fm8_uses_its_host_artwork_before_shared_fm4() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("shared");
    let host = tmp.path().join("host");
    let [fm4_color, artwork_color, plugin_color, logo_color] = [[31, 144, 45], [38, 90, 153], [164, 58, 90], [25, 182, 170]];
    let fm4 = write_picture(&primary, "reaktor/FM4/MST_plugin.png", fm4_color);
    write_picture(&primary, "FM/MST_artwork.png", fm4_color);
    write_picture(&primary, "FM/MST_logo.png", fm4_color);
    let artwork = write_picture(&host, "FM8/MST_artwork.png", artwork_color);
    let plugin = write_picture(&host, "FM8/MST_plugin.png", plugin_color);
    let logo = write_picture(&host, "FM8/MST_logo.png", logo_color);

    let ni = catalog_pictures(1, &[primary], &[host]);
    assert_eq!(ni.lookup("FM4").unwrap().plugin.as_ref(), Some(&fm4));
    let fm8 = ni.lookup("FM8").unwrap();
    assert_eq!(fm8.plugin.as_ref(), Some(&plugin), "FM8 must not resolve to the shared FM4 thumbnail");
    assert_eq!(fm8.artwork.as_ref(), Some(&artwork));
    assert_eq!(fm8.logo.as_ref(), Some(&logo));

    let scripts = tmp.path().join("scripts");
    std::fs::create_dir_all(scripts.join("pages")).unwrap();
    std::fs::write(
        scripts.join("pages/control.lua"),
        r#"return { draw = function(screen)
            screen:image(10, 40, 10, 10, "artwork:fm8", true, true)
            screen:image(30, 40, 10, 10, "artwork:fm8", false, true)
            screen:image(50, 40, 10, 10, "fm8", true, true)
            screen:image(70, 40, 10, 10, "fm8", false, true)
        end }"#,
    )
    .unwrap();
    let surface = deckard_surface::Surface::with_user_dir(Some(scripts));
    assert!(ni.load_browser_product(&surface, "fm8", "artwork:fm8"));
    assert!(ni.load_slot(&surface, "FM8", "fm8"));
    let pixels = surface.picture(&deckard_surface::View::default());
    let expected = [&artwork_color[..], &logo_color[..], &plugin_color[..], &logo_color[..]];
    assert_eq!([15, 35, 55, 75].map(|x| &pixels[45 * 960 + x][..3]), expected);
}

#[test]
fn fm8_does_not_borrow_fm4_when_fm8_is_absent() {
    let tmp = tempfile::tempdir().unwrap();
    write_picture(tmp.path(), "reaktor/FM4/MST_plugin.png", [31, 144, 45]);
    let ni = catalog_pictures(1, &[tmp.path().into()], &[]);
    assert!(ni.lookup("FM8").is_none());
    assert!(ni.lookup("FM").is_none());
}

#[test]
fn host_fm8_fills_missing_roles_without_overwriting_primary_fm8() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("shared");
    let host = tmp.path().join("host");
    write_picture(&primary, "reaktor/FM4/MST_plugin.png", [31, 144, 45]);
    let logo = write_picture(&primary, "FM8/MST_logo.png", [25, 182, 170]);
    let artwork = write_picture(&host, "FM8/MST_artwork.png", [38, 90, 153]);
    let plugin = write_picture(&host, "FM8/MST_plugin.png", [164, 58, 90]);
    write_picture(&host, "FM8/MST_logo.png", [93, 92, 178]);
    let ni = catalog_pictures(1, &[primary], &[host]);
    let fm8 = ni.lookup("FM8").unwrap();
    assert_eq!(fm8.artwork, Some(artwork));
    assert_eq!(fm8.plugin, Some(plugin));
    assert_eq!(fm8.logo, Some(logo));
}

#[test]
fn full_resource_names_win_over_compatibility_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let primary = tmp.path().join("shared");
    let host = tmp.path().join("host");
    let kontakt = write_picture(&primary, "Kontakt/MST_artwork.png", [38, 90, 153]);
    let prism = write_picture(&primary, "Prism/MST_artwork.png", [164, 58, 90]);
    let prism_fx_dir = "Prism FX_0123456789abcdef0123456789abcdef";
    let prism_fx = write_picture(&host, &format!("{prism_fx_dir}/MST_artwork.png"), [25, 182, 170]);
    let prism_fx_logo = write_picture(&host, &format!("{prism_fx_dir}/MST_logo.png"), [55, 14, 127]);
    write_picture(&host, &format!("{prism_fx_dir}/VB_artwork.png"), [31, 144, 45]);
    write_picture(&host, &format!("{prism_fx_dir}/VB_logo.png"), [10, 12, 49]);

    let ni = catalog_pictures(1, &[primary.clone()], &[host]);
    let full = ni.lookup("PRISM   FX (VST3)").unwrap();
    assert_eq!(full.artwork, Some(prism_fx));
    assert_eq!(full.logo, Some(prism_fx_logo));
    assert_eq!(ni.lookup("Kontakt 7").unwrap().artwork, Some(kontakt));
    let without_host = catalog_pictures(2, &[primary], &[]);
    assert_eq!(without_host.lookup("Prism FX").unwrap().artwork, Some(prism));
}
