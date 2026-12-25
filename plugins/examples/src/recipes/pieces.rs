//! Recipe: a list too long for one fetch, read a piece at a time and kept only in part.
use lounge_plugin_sdk::{self as sdk, host, HttpRequest, Item, ItemKind, Kind, Manifest, RefreshContext, RowSpec, RowStyle};
use std::io::{BufRead, BufReader};

pub struct Mine;

const ROW: &str = "films";
const LIST: &str = "https://example.com/films.tsv";
/// The year whose films the row shows, and how many of them.
const YEAR: &str = "2026";
const MOST: usize = 40;

impl sdk::Plugin for Mine {
    fn manifest() -> Manifest {
        Manifest {
            id: "local.long-list".into(),
            name: "Films".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "This year's films out of a list of every year's.".into(),
            publisher_name: "Me".into(),
            kinds: vec![Kind::Content],
            fetch_hosts: vec!["example.com".into()],
            refresh_minutes: 720,
            rows: vec![RowSpec { id: ROW.into(), title: "Films on Example".into(), style: RowStyle::Poster }],
            ..Default::default()
        }
    }

    fn refresh(_ctx: &RefreshContext) -> Result<Vec<Item>, String> {
        let answer = host::fetch_in_pieces(&HttpRequest::get(LIST))?;
        if !answer.ok() {
            return Err(format!("Example answered with error {}. Try again later.", answer.status));
        }
        let mut items = Vec::new();
        // Each line is a film: its year, a tab and its title.
        for line in BufReader::new(answer).lines() {
            // A list that stops short says why in a sentence.
            let line = line.map_err(|e| e.to_string())?;
            let Some((year, title)) = line.split_once('\t') else { continue };
            if year == YEAR {
                items.push(tile(items.len(), title));
            }
            // The rest of the list is never asked for.
            if items.len() == MOST {
                break;
            }
        }
        Ok(items)
    }
}

fn tile(n: usize, title: &str) -> Item {
    Item { id: format!("film:{n}"), kind: ItemKind::Program, title: title.into(), row: Some(ROW.into()), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::Plugin;

    /// A list of `films` films, every tenth of them from the year the row shows.
    fn list(films: usize) -> String {
        (0..films).map(|n| format!("{}\tFilm number {n} of a long list of films\n", if n % 10 == 0 { YEAR } else { "1999" })).collect()
    }

    #[test]
    fn a_list_larger_than_a_fetch_returns_is_read_and_only_what_is_wanted_is_kept() {
        let tv = sdk::testing::Host::of::<Mine>();
        let long = list(250_000);
        assert!(long.len() > 8 * 1024 * 1024);
        tv.answer(LIST, &long);
        let items = Mine::refresh(&RefreshContext::default()).unwrap();
        assert_eq!((items.len(), items[1].title.as_str()), (MOST, "Film number 10 of a long list of films"));
    }

    #[test]
    fn an_older_lounge_reads_what_fits_a_fetch_and_refuses_the_rest() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.whole_answers().answer(LIST, &list(55)).answer(LIST, &list(250_000));
        assert_eq!(Mine::refresh(&RefreshContext::default()).unwrap().len(), 6);
        assert_eq!(Mine::refresh(&RefreshContext::default()).unwrap_err(), host::TOO_LARGE);
    }

    #[test]
    fn a_list_that_stops_short_fails_in_a_sentence() {
        let tv = sdk::testing::Host::of::<Mine>();
        tv.answer(LIST, &list(100)).stop_pieces_after(500, sdk::testing::SPENT);
        assert_eq!(Mine::refresh(&RefreshContext::default()).unwrap_err(), host::BUDGET_SPENT);
    }
}
