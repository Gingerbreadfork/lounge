use super::*;

#[test]
fn a_met_object_becomes_a_painting() {
    let o: MetObject = serde_json::from_str(r#"{"objectID": 436535, "isHighlight": true, "isPublicDomain": true, "primaryImage": "https://images.metmuseum.org/CRDImages/ep/original/DP-42549-001.jpg",
            "primaryImageSmall": "https://images.metmuseum.org/CRDImages/ep/web-large/DP-42549-001.jpg", "department": "European Paintings", "objectName": "Painting",
            "title": "Wheat Field with Cypresses", "artistDisplayName": "Vincent van Gogh", "objectDate": "1889", "classification": "Paintings"}"#).unwrap();
    let mut small = |_: &str| false;
    let p = met_painting(o, &mut small).unwrap();
    assert_eq!(p.id, "met:436535");
    assert_eq!(p.line, "Vincent van Gogh, 1889, The Met");
    assert!(p.url.contains("web-large"));
    let o: MetObject = serde_json::from_str(r#"{"objectID": 436535, "isPublicDomain": true, "primaryImage": "https://images.metmuseum.org/CRDImages/ep/original/DP-42549-001.jpg",
            "primaryImageSmall": "https://images.metmuseum.org/CRDImages/ep/web-large/DP-42549-001.jpg", "title": "Wheat Field with Cypresses", "classification": "Paintings"}"#).unwrap();
    let mut large = |u: &str| u.contains("original");
    assert!(met_painting(o, &mut large).unwrap().url.contains("/original/"));
    let item = p.to_item(3);
    assert_eq!(item.kind, ItemKind::Wallpaper);
    assert!(item.framed);
    assert_eq!(item.subtitle.as_deref(), Some("Vincent van Gogh, 1889, The Met"));

    let drawing: MetObject = serde_json::from_str(r#"{"objectID": 1, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/x.jpg", "title": "Study", "classification": "Drawings"}"#).unwrap();
    assert!(met_painting(drawing, &mut small).is_none());
    let copyrighted: MetObject = serde_json::from_str(r#"{"objectID": 2, "isPublicDomain": false, "primaryImageSmall": "https://images.metmuseum.org/x.jpg", "title": "Late", "classification": "Paintings"}"#).unwrap();
    assert!(met_painting(copyrighted, &mut small).is_none());
    let anonymous: MetObject = serde_json::from_str(r#"{"objectID": 3, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/x.jpg", "title": "Saint", "objectDate": "ca. 1300", "classification": "Paintings"}"#).unwrap();
    assert_eq!(met_painting(anonymous, &mut small).unwrap().line, "ca. 1300, The Met");
}

#[test]
fn a_cleveland_work_becomes_a_painting() {
    let page: CmaPage = serde_json::from_str(r#"{"info": {"total": 3907}, "data": [
            {"id": 94979, "title": "Nathaniel Hurd", "creation_date": "c. 1765",
             "images": {"web": {"url": "https://openaccess-cdn.clevelandart.org/1915.534/1915.534_web.jpg", "width": "748", "height": "893", "filesize": "402404"},
                        "print": {"url": "https://openaccess-cdn.clevelandart.org/1915.534/1915.534_print.jpg", "width": "2849", "height": "3400", "filesize": "5904910"}},
             "creators": [{"description": "John Singleton Copley (American, born The Thirteen Colonies, 1738–1815)", "role": "artist"}]},
            {"id": 2, "title": "Huge print", "images": {"web": {"url": "https://openaccess-cdn.clevelandart.org/w.jpg"}, "print": {"url": "https://openaccess-cdn.clevelandart.org/p.jpg", "width": "6000", "height": "4000", "filesize": "9000000"}}},
            {"id": 1, "title": "No picture", "creators": []}
        ]}"#).unwrap();
    assert_eq!(page.info.total, 3907);
    let paintings: Vec<Painting> = page.data.into_iter().filter_map(cma_painting).collect();
    assert_eq!(paintings.len(), 2);
    assert_eq!(paintings[0].id, "cma:94979");
    assert!(paintings[0].url.ends_with("_print.jpg"));
    assert_eq!(paintings[0].line, "John Singleton Copley, c. 1765, Cleveland Museum of Art");
    assert!(paintings[1].url.ends_with("/w.jpg"));
}

fn painting(id: &str) -> Painting {
    Painting { id: id.into(), title: id.into(), line: String::new(), url: format!("https://images.metmuseum.org/{id}.jpg"), museum: MET.into() }
}

#[test]
fn the_wall_changes_a_little_each_time_and_the_gallery_keeps_its_cap() {
    let mut g = Gallery::default();
    g.hang((0..9).map(|i| painting(&format!("met:{i}"))).collect(), GALLERY_CAP);
    g.hang(vec![painting("met:0"), painting("met:9")], GALLERY_CAP);
    assert_eq!(g.paintings.len(), 10);
    assert_eq!(g.paintings[0].id, "met:9");
    let first: Vec<String> = g.show(6).into_iter().map(|p| p.id).collect();
    let second: Vec<String> = g.show(6).into_iter().map(|p| p.id).collect();
    assert_eq!(first.len(), 6);
    assert_ne!(first, second);
    assert_eq!(first[2..], second[..4]);
    assert_eq!(g.show(50).len(), 10);
    g.hang((0..400).map(|i| painting(&format!("cma:{i}"))).collect(), GALLERY_CAP);
    assert_eq!(g.paintings.len(), GALLERY_CAP);
}

#[test]
fn the_museums_take_turns_on_the_wall() {
    let mut g = Gallery::default();
    g.hang((0..3).map(|i| painting(&format!("met:{i}"))).collect(), GALLERY_CAP / 2);
    g.hang((0..3).map(|i| Painting { museum: CMA.into(), ..painting(&format!("cma:{i}")) }).collect(), GALLERY_CAP / 2);
    let ids: Vec<String> = g.show(6).into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["cma:0", "met:0", "cma:1", "met:1", "cma:2", "met:2"]);
}

#[test]
fn each_museum_keeps_its_share_of_the_gallery() {
    let mut g = Gallery::default();
    g.hang((0..20).map(|i| painting(&format!("met:{i}"))).collect(), GALLERY_CAP / 2);
    for round in 0..5 {
        g.hang((0..60).map(|i| Painting { museum: CMA.into(), ..painting(&format!("cma:{round}:{i}")) }).collect(), GALLERY_CAP / 2);
    }
    assert_eq!(g.paintings.iter().filter(|p| p.museum == MET).count(), 20);
    assert_eq!(g.paintings.iter().filter(|p| p.museum == CMA).count(), GALLERY_CAP / 2);
}

#[test]
fn a_jpeg_tells_its_size_from_its_frame_header() {
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
    jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x0D, 0x5D, 0x0F, 0xA0, 0x03]);
    assert_eq!(jpeg_size(&jpeg), Some((4000, 3421)));
    assert_eq!(jpeg_size(&jpeg[..12]), None);
    assert_eq!(jpeg_size(b"GIF89a"), None);
}

#[test]
fn american_paintings_count_as_paintings() {
    let o = |classification: &str, name: &str| MetObject {
        object_id: 1,
        title: "The Gulf Stream".into(),
        image: "https://images.metmuseum.org/web-large/x.jpg".into(),
        public_domain: true,
        classification: classification.into(),
        object_name: name.into(),
        ..Default::default()
    };
    assert!(met_painting(o("", "Painting"), &mut |_| false).is_some());
    assert!(met_painting(o("", "Vase"), &mut |_| false).is_none());
    assert!(met_painting(o("Paintings", ""), &mut |_| false).is_some());
}

#[test]
fn a_search_that_finds_nothing_leaves_the_gallery_of_the_search_before() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Art>();
    tv.set("cleveland", "false").set("query", "monet");
    let search = |query: &str, offset: usize| format!("https://collectionapi.metmuseum.org/public/collection/v1.1/search?q={query}&hasImages=true&limit={MET_PAGE}&offset={offset}");
    let object = |id: u64| format!("https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}");
    let painting = |id: u64| format!(r#"{{"objectID": {id}, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/{id}.jpg", "title": "Painting {id}", "classification": "Paintings"}}"#);
    tv.answer(&search("monet", 0), r#"{"total": 1, "objectIDs": [1]}"#).answer(&object(1), &painting(1));
    assert_eq!(Art::refresh(&RefreshContext::default()).unwrap().len(), 1);
    let kept = tv.kept(GALLERY_KEY);

    // Another search finds nothing on its first page. The first search's gallery stays,
    // and the new search is still looked further into at the next refresh.
    tv.set("query", "zzz");
    tv.answer(&search("zzz", 0), r#"{"total": 80, "objectIDs": []}"#).answer(&search("zzz", 40), r#"{"total": 80, "objectIDs": [3]}"#).answer(&object(3), &painting(3));
    assert!(Art::refresh(&RefreshContext::default()).is_err());
    assert_eq!(tv.kept(GALLERY_KEY), kept);
    // Changed back, the first search has the wall it had, with nothing asked of the museum again.
    tv.set("query", "monet");
    let asked = tv.requests().len();
    let wall = Art::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(wall.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["met:1"]);
    assert!(tv.requests()[asked..].iter().all(|r| !r.url.contains("/objects/1")));
    // Once the other search has something to hang, the gallery is its own.
    tv.set("query", "zzz");
    assert_eq!(Art::refresh(&RefreshContext::default()).unwrap().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["met:3"]);
    assert_eq!(tv.kept(SEEKING_KEY), None);
}

#[test]
fn a_page_with_nothing_to_hang_is_passed_over_next_time() {
    let tv = sdk::testing::Host::of::<Art>();
    tv.set("cleveland", "false").set("query", "landscape");
    let search = |offset: usize| format!("https://collectionapi.metmuseum.org/public/collection/v1.1/search?q=landscape&hasImages=true&limit={MET_PAGE}&offset={offset}");
    let object = |id: u64| format!("https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}");
    tv.answer(&search(0), r#"{"total": 80, "objectIDs": [1, 2]}"#)
        .answer(&search(40), r#"{"total": 80, "objectIDs": [3]}"#)
        .answer(&object(1), r#"{"objectID": 1, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/1.jpg", "title": "Study", "classification": "Drawings"}"#)
        .answer(&object(2), r#"{"objectID": 2, "isPublicDomain": false, "primaryImageSmall": "https://images.metmuseum.org/2.jpg", "title": "Late", "classification": "Paintings"}"#)
        .answer(&object(3), r#"{"objectID": 3, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/3.jpg", "title": "The Valley", "classification": "Paintings"}"#);

    use sdk::Plugin;
    let empty = Art::refresh(&RefreshContext::default()).unwrap_err();
    assert!(empty.contains("landscape"), "{empty}");
    let items = Art::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["met:3"]);
    let searched: Vec<String> = tv.requests().into_iter().map(|r| r.url).filter(|u| u.contains("/search?")).collect();
    assert_eq!(searched, [search(0), search(40)]);
}

#[test]
fn objects_turned_down_are_not_fetched_again() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Art>();
    tv.set("cleveland", "false").set("query", "landscape");
    let search = |query: &str| format!("https://collectionapi.metmuseum.org/public/collection/v1.1/search?q={query}&hasImages=true&limit={MET_PAGE}&offset=0");
    let object = |id: u64| format!("https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}");
    let page = (1..=MET_PAGE as u64).map(|id| id.to_string()).collect::<Vec<_>>().join(", ");
    tv.answer(&search("landscape"), &format!(r#"{{"total": {MET_PAGE}, "objectIDs": [{page}]}}"#));
    tv.answer(&search("valley"), &format!(r#"{{"total": {MET_PAGE}, "objectIDs": [{page}]}}"#));
    for id in 1..=MET_PER_REFRESH as u64 {
        tv.answer(&object(id), &format!(r#"{{"objectID": {id}, "isPublicDomain": false, "primaryImageSmall": "https://images.metmuseum.org/{id}.jpg", "title": "Late", "classification": "Paintings"}}"#));
    }
    let next = MET_PER_REFRESH as u64 + 1;
    tv.answer(&object(next), &format!(r#"{{"objectID": {next}, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/{next}.jpg", "title": "The Valley", "classification": "Paintings"}}"#));

    assert!(Art::refresh(&RefreshContext::default()).is_err());
    // The same page again passes over what it turned down and reaches the rest.
    let asked = tv.requests().len();
    let items = Art::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), [format!("met:{next}")]);
    let fetched: Vec<String> = tv.requests()[asked..].iter().map(|r| r.url.clone()).filter(|u| u.contains("/objects/")).collect();
    assert_eq!(fetched[0], object(next));
    // Another search forgets them.
    tv.set("query", "valley");
    let asked = tv.requests().len();
    assert!(Art::refresh(&RefreshContext::default()).is_err());
    assert!(tv.requests()[asked..].iter().any(|r| r.url == object(1)));
}

#[test]
fn the_turned_down_are_bounded() {
    let mut turned_down = TurnedDown::default();
    for id in 0..TURNED_DOWN_CAP as u64 + 10 {
        turned_down.add(id);
    }
    assert_eq!((turned_down.ids.len(), turned_down.ids.front()), (TURNED_DOWN_CAP, Some(&10)));
    // Within one key of the store.
    let all = TurnedDown { query: "q".repeat(200), ids: (0..TURNED_DOWN_CAP as u64).map(|i| 900_000_000 + i).collect() };
    assert!(serde_json::to_vec(&all).unwrap().len() < 256 * 1024);
}

#[test]
fn the_number_on_the_wall_is_read_whole_and_bounded() {
    use sdk::Plugin;
    let manifest = Art::manifest();
    let spec = manifest.settings.iter().find(|s| s.key == "max").unwrap();
    assert_eq!((spec.min, spec.max), (Some(4.0), Some(200.0)));
    let tv = sdk::testing::Host::of::<Art>();
    tv.set("met", "false");
    let gallery = Gallery { paintings: (0..250).map(|i| Painting { museum: CMA.into(), ..painting(&format!("cma:{i}")) }).collect(), ..Default::default() };
    tv.keep(GALLERY_KEY, serde_json::to_vec(&gallery).unwrap());
    let shown = |max: &str| {
        tv.set("max", max).fail("GET", &format!("https://openaccess-api.clevelandart.org/api/artworks/?type=Painting&has_image=1&cc0=1&limit={CMA_PAGE}&skip=0&fields=id,title,creators,creation_date,images"), "no network");
        Art::refresh(&RefreshContext::default()).unwrap().len()
    };
    assert_eq!((shown("80.5"), shown("500"), shown("1")), (80, 200, 4));
    // An older Lounge keeps whatever was typed, and the plugin still shows a sound number.
    tv.set_as_typed("max", "words");
    assert_eq!(Art::refresh(&RefreshContext::default()).unwrap().len(), 60);
}

#[test]
fn lines_leave_out_what_is_unknown() {
    assert_eq!(line("Monet", "", CMA), "Monet, Cleveland Museum of Art");
    assert_eq!(line("", "", MET), "The Met");
    assert_eq!(clip("a".repeat(100).as_str(), 10).chars().count(), 10);
}

#[test]
fn a_new_gallery_forgets_any_search_still_looking() {
    use sdk::Plugin;
    let tv = sdk::testing::Host::of::<Art>();
    tv.set("cleveland", "false");
    let search = |query: &str| format!("https://collectionapi.metmuseum.org/public/collection/v1.1/search?q={query}&hasImages=true&limit={MET_PAGE}&offset=0");
    let object = |id: u64| format!("https://collectionapi.metmuseum.org/public/collection/v1/objects/{id}");
    let painting = |id: u64| format!(r#"{{"objectID": {id}, "isPublicDomain": true, "primaryImageSmall": "https://images.metmuseum.org/{id}.jpg", "title": "Painting {id}", "classification": "Paintings"}}"#);
    tv.answer(&search("monet"), r#"{"total": 1, "objectIDs": [1]}"#).answer(&object(1), &painting(1));
    tv.answer(&search("zzz"), r#"{"total": 80, "objectIDs": []}"#);
    tv.answer(&search("degas"), r#"{"total": 1, "objectIDs": [2]}"#).answer(&object(2), &painting(2));
    tv.set("query", "monet");
    Art::refresh(&RefreshContext::default()).unwrap();
    tv.set("query", "zzz");
    assert!(Art::refresh(&RefreshContext::default()).is_err());
    assert!(tv.kept(SEEKING_KEY).is_some());
    tv.set("query", "degas");
    Art::refresh(&RefreshContext::default()).unwrap();
    assert_eq!(tv.kept(SEEKING_KEY), None);
}
