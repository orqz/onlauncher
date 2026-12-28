//! The whole store of Steam, page by page, filtered and sorted by the store itself.
//!
//! Steam's own store pages use the same service. It needs no key, and Valve does not document it. It has no filter for
//! a highest price, so that goes through the search of the store, which its robots.txt allows.
use super::*;
use serde_json::json;

const QUERY: &str = "https://api.steampowered.com/IStoreQueryService/Query/v1/";
const PAGE: usize = 100;
/// The search tells little about its games, so the details need another request.
const SEARCH_PAGE: usize = 50;
/// The search can't sort by the end of a sale, so this many are sorted here.
const POOL: usize = 1000;
/// Games may leave the store between two requests, which moves the others up.
const OVERLAP: usize = 4;
/// After this many pages without a match, the user decides whether to go on.
const FRUITLESS_PAGES: usize = 12;
/// With fewer reviews than this, a rating means little.
const FEW: u32 = 10;
const NEW: u64 = 60 * 24 * 60 * 60;
const ODD: &str = "Steam's answer could not be read.";

/// A part of the store, most popular first unless noted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    Sale,
    /// Everything that is out, on sale or not.
    All,
    /// Out for two months at most.
    New,
    Coming,
    /// The sale is over within two days.
    Ending,
    /// On sale for less than so many units of the currency.
    Under(u64),
    /// Best rated first.
    Rated,
    /// For several people on one screen.
    Couch,
    /// Few reviews, but very good ones.
    Gems,
}

/// Goes through a shelf from the start to the end.
#[derive(Clone, Debug)]
pub struct Pages {
    shelf: Shelf,
    filter: Filter,
    mine: Mine,
    country: String,
    /// Some orders need several steps, see [`Pages::steps`].
    step: usize,
    start: usize,
    /// How many there are in this step, once that is known.
    total: Option<usize>,
    known: HashSet<u32>,
    /// Pages in a row without a match.
    fruitless: usize,
    /// Waiting to be sorted.
    pool: Vec<Item>,
    over: bool,
}

struct Page {
    /// Entries on the page, including unreadable ones. The next page starts after them.
    count: usize,
    items: Vec<Item>,
    total: usize,
}

impl Pages {
    pub fn new(shelf: Shelf, filter: Filter, mine: Mine, country: &str) -> Self {
        Self {
            shelf,
            filter,
            mine,
            country: country.into(),
            step: 0,
            start: 0,
            total: None,
            known: HashSet::new(),
            fruitless: 0,
            pool: Vec::new(),
            over: false,
        }
    }

    pub fn is_over(&self) -> bool {
        self.over
    }

    /// The store's own count, before the filters that only this app has.
    pub fn total(&self) -> Option<usize> {
        self.total.filter(|_| self.steps().len() == 1 && self.shelf != Shelf::Gems)
    }

    /// Whether so many games were looked at without a match that the user should decide.
    pub fn found_nothing(&self) -> bool {
        self.fruitless >= FRUITLESS_PAGES
    }

    /// The next games, each only once, or none when nothing on the next page fits. After an error the same page can be
    /// asked for again. Blocking.
    pub fn more(&mut self) -> Result<Vec<Item>, String> {
        if self.over {
            return Ok(Vec::new());
        }
        if self.found_nothing() {
            self.fruitless = 0;
        }
        let page = self.ask(&steam::currency(&self.country)?)?;
        // An empty page in the middle would end the list too early.
        if page.count == 0 && self.start + OVERLAP < page.total {
            return Err(ODD.into());
        }
        Ok(self.turn(page))
    }

    /// Takes in a page, and returns what is new and fits.
    fn turn(&mut self, page: Page) -> Vec<Item> {
        self.total = Some(page.total);
        self.start += page.count.saturating_sub(OVERLAP).max(1);
        if page.count == 0 || self.start + OVERLAP >= page.total {
            (self.step, self.start) = (self.step + 1, 0);
            self.over = self.step >= self.steps().len();
        }
        let time = now();
        let found: Vec<Item> =
            page.items.into_iter().filter(|item| self.fits(item, time) && self.known.insert(item.id)).collect();
        self.fruitless = if found.is_empty() { self.fruitless + 1 } else { 0 };
        if self.shelf != Shelf::Ending || self.filter.order != Order::Price {
            return found;
        }
        self.pool.extend(found);
        if !self.over && !self.found_nothing() && self.pool.len() < POOL {
            return Vec::new();
        }
        self.pool.sort_by_key(|item| item.price.as_ref().map_or(0, |price| price.now.cents));
        std::mem::take(&mut self.pool)
    }

    /// Checks everything again, as the store is less strict with some filters.
    fn fits(&self, item: &Item, now: u64) -> bool {
        let facts = &item.facts;
        let kind = facts.kind == Kind::Game || facts.kind == Kind::Dlc && self.with_extras();
        // Facts can be missing for new and cheap games, so these stay.
        let unknown = matches!(self.filter.order, Order::Price | Order::Newest) && facts.reviews < FEW && !item.coming;
        let on_sale = item.price.as_ref().is_some_and(|price| price.percent > 0);
        let price = |most: u64| item.free || item.price.as_ref().is_some_and(|price| price.now.cents <= most);
        kind && !item.title.is_empty()
            && !facts.adult
            && !unknown
            && self.most().is_none_or(price)
            && self.filter.fits(&item.listed(), &self.mine)
            && match self.shelf {
                Shelf::All => !item.coming,
                Shelf::New => !item.coming && facts.released.is_some_and(|day| now.saturating_sub(day) <= NEW),
                Shelf::Coming => item.coming,
                Shelf::Gems => on_sale && (50..3000).contains(&facts.reviews),
                _ => on_sale,
            }
    }

    fn with_extras(&self) -> bool {
        !self.filter.hide_dlc && matches!(self.shelf, Shelf::Sale | Shelf::Ending | Shelf::Under(_))
    }

    fn most(&self) -> Option<u64> {
        let shelf = if let Shelf::Under(units) = self.shelf { Some(units * 100 - 1) } else { None };
        shelf.into_iter().chain(self.filter.most).min()
    }

    fn is_sale(&self) -> bool {
        !matches!(self.shelf, Shelf::All | Shelf::New | Shelf::Coming)
    }

    /// The store does not sort by discount or by when a sale ends, but it can leave out all with less. So the best are
    /// asked for first, then more and more of the others.
    fn steps(&self) -> &'static [u32] {
        match self.filter.order {
            _ if self.by_search() => &[0],
            Order::Saving => &[90, 80, 70, 60, 50, 40, 25, 0],
            Order::EndingSoon if self.shelf == Shelf::Ending => &[12, 24, 48],
            Order::EndingSoon => &[12, 24, 48, 96, 168, 0],
            _ => &[0],
        }
    }

    /// The search does not know games that are not out or when a sale ends, and has no steps.
    fn by_search(&self) -> bool {
        let limited = self.most().is_some() && !matches!(self.filter.order, Order::Saving | Order::EndingSoon);
        !matches!(self.shelf, Shelf::Coming | Shelf::Ending) && (limited || self.filter.order == Order::Price)
    }

    fn ask(&self, currency: &str) -> Result<Page, String> {
        if !self.by_search() {
            let bytes = polite::fetch_soon(&self.query(), JSON_LIMIT)?;
            let raw: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            // The covers are needed next, and this answer has their addresses.
            for item in list(&raw["response"]["store_items"]) {
                if let Some(id) = item["appid"].as_u64().filter(|_| item["assets"].is_object()) {
                    browse::keep(id as u32, "art", &item["assets"]);
                }
            }
            return read_page(&raw, currency);
        }
        let bytes = polite::fetch_soon(&self.search(), JSON_LIMIT)?;
        let raw: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let (count, ids, total) = read_search(&raw)?;
        let mut items = HashMap::new();
        for ids in ids.chunks(browse::AT_ONCE) {
            items.extend(steam::fetch(ids, &self.country, currency)?.into_iter().map(|item| (item.id, item)));
        }
        Ok(Page { count, items: ids.iter().filter_map(|id| items.remove(id)).collect(), total })
    }

    fn query(&self) -> String {
        let filter = &self.filter;
        let step = self.steps()[self.step.min(self.steps().len() - 1)];
        let mut wanted = json!({
            "type_filters": { "include_games": true, "include_dlc": self.with_extras() },
            // The two kinds of sexual content that are left out everywhere.
            "content_descriptors_excluded": [3, 4],
        });
        wanted[if self.shelf == Shelf::Coming { "coming_soon_only" } else { "released_only" }] = true.into();
        let mut saving = filter.least_saving.unwrap_or(0).max(self.is_sale().into());
        if filter.order == Order::Saving {
            saving = saving.max(step);
        }
        if saving > 0 {
            wanted["price_filters"] = json!({ "min_discount_percent": saving });
        }
        let hours = match filter.order {
            Order::EndingSoon if step > 0 => Some(step),
            _ if self.shelf == Shelf::Ending => Some(48),
            _ => None,
        };
        if let Some(hours) = hours {
            wanted["discount_ends_within_hours"] = hours.into();
        }
        if self.shelf == Shelf::New {
            let now = now();
            wanted["release_date_filter"] = json!({ "release_date_type": 1, "start_date": now - NEW, "end_date": now });
        }
        // Steam's words for ratings, from "Mixed" to "Positive". `fits` does the exact check.
        let score = match filter.least_rating {
            Some(80..) => Some(7),
            Some(70..) => Some(6),
            Some(_) => Some(5),
            None if self.shelf == Shelf::Gems => Some(8),
            None if filter.order == Order::Newest => Some(1),
            None => None,
        };
        if let Some(score) = score.filter(|_| self.shelf != Shelf::Coming) {
            wanted["review_score_filter"] = json!({ "min_score": score });
        }
        if let Some(tag) = filter.genre {
            wanted["tagids_must_match"] = json!([{ "tagids": [tag] }]);
        }
        // Any of a group, and one of every group.
        let mut groups = Vec::new();
        if filter.couch || self.shelf == Shelf::Couch {
            groups.push(json!({ "categoryids": [24, 37, 39] }));
        }
        if filter.controller {
            groups.push(json!({ "categoryids": [28] }));
        }
        wanted["categoryids_must_match"] = groups.into();
        let sort = match filter.order {
            Order::Rating => 21,
            Order::Newest => 40,
            Order::Best if matches!(self.shelf, Shelf::Rated | Shelf::Gems) => 21,
            _ => 12,
        };
        let mut data = steam::wanted(false);
        data["include_assets"] = true.into();
        let input = json!({
            "query": { "start": self.start, "count": PAGE, "sort": sort, "filters": wanted },
            "context": { "language": "english", "country_code": self.country, "steam_realm": 1 },
            "data_request": data,
        });
        format!("{QUERY}?input_json={}", encode(&input.to_string()))
    }

    fn search(&self) -> String {
        let filter = &self.filter;
        let kinds = if self.with_extras() { "998%2C21" } else { "998" };
        let mut url = format!(
            "{STEAM}/search/results/?start={}&count={SEARCH_PAGE}&infinite=1&cc={}&l=english&ndl=1&ignore_preferences=1&category1={kinds}",
            self.start, self.country
        );
        if let Some(most) = self.most() {
            url += &format!("&maxprice={}", most.div_ceil(100));
        }
        if self.is_sale() || filter.least_saving.is_some() {
            url += "&specials=1";
        }
        let order = match filter.order {
            Order::Price => "Price_ASC",
            Order::Rating => "Reviews_DESC",
            Order::Newest => "Released_DESC",
            _ if self.shelf == Shelf::New => "Released_DESC",
            _ if matches!(self.shelf, Shelf::Rated | Shelf::Gems) => "Reviews_DESC",
            _ => "_ASC",
        };
        url += &format!("&sort_by={order}");
        if self.shelf == Shelf::New {
            url += "&filter=popularnew";
        }
        if let Some(tag) = filter.genre {
            url += &format!("&tags={tag}");
        }
        let couch = filter.couch || self.shelf == Shelf::Couch;
        let categories: Vec<&str> =
            [(couch, "24"), (filter.controller, "28")].into_iter().filter(|(on, _)| *on).map(|(_, id)| id).collect();
        if !categories.is_empty() {
            url += &format!("&category2={}", categories.join("%2C"));
        }
        url
    }
}

fn read_page(raw: &Value, currency: &str) -> Result<Page, String> {
    let answer = &raw["response"];
    let total = answer["metadata"]["total_matching_records"].as_u64().ok_or(ODD)? as usize;
    let time = now();
    let items = list(&answer["store_items"]);
    Ok(Page {
        count: items.len(),
        items: items.iter().filter_map(|item| steam::parse(item, currency, time)).collect(),
        total,
    })
}

/// How many entries a page of the search has, the games among them in its order, and how many there are in all.
/// Bundles have several numbers and are left out.
fn read_search(raw: &Value) -> Result<(usize, Vec<u32>, usize), String> {
    let total = raw["total_count"].as_u64().ok_or(ODD)? as usize;
    let page = raw["results_html"].as_str().ok_or(ODD)?;
    let ids = page.split("data-ds-appid=\"").skip(1).filter_map(|rest| rest.split_once('"')?.0.parse().ok());
    Ok((page.matches("class=\"search_result_row").count(), ids.collect(), total))
}

#[cfg(test)]
mod tests {
    use super::super::steam::tests::{item, price};
    use super::*;

    fn game(id: u32) -> Item {
        let mut game = item(id, "Cake", Some(price(500, 1000)));
        (game.facts.kind, game.facts.reviews, game.positive) = (Kind::Game, 100, Some(90));
        game
    }

    fn pages(shelf: Shelf, filter: Filter) -> Pages {
        Pages::new(shelf, filter, Mine::default(), "PT")
    }

    #[test]
    fn pages_that_shift_bring_nothing_twice_and_skip_nothing() {
        let mut pages = pages(Shelf::Sale, Filter::default());
        // One game leaves the store after the first page.
        let mut store: Vec<u32> = (1..=250).collect();
        let mut found = vec![];
        while !pages.is_over() {
            let items: Vec<Item> = store.iter().skip(pages.start).take(PAGE).map(|id| game(*id)).collect();
            let page = Page { count: items.len(), items, total: store.len() };
            found.extend(pages.turn(page).into_iter().map(|item| item.id));
            store.retain(|id| *id != 3);
        }
        assert_eq!(found, (1..=250).collect::<Vec<_>>());
        assert_eq!(pages.total(), Some(249));
    }

    #[test]
    fn a_shelf_holds_only_what_belongs_there() {
        let fits = |shelf, filter, item: &Item| pages(shelf, filter).fits(item, 1_000_000_000);
        let plain = Filter::default;
        let good = game(1);
        assert!(fits(Shelf::Sale, plain(), &good) && fits(Shelf::All, plain(), &good));
        let mut adult = game(1);
        adult.facts.adult = true;
        let full = Item { price: Some(price(1000, 1000)), ..game(1) };
        let free = Item { price: None, free: true, ..game(1) };
        for (item, sale) in [(&adult, false), (&full, false), (&free, false)] {
            assert_eq!(fits(Shelf::Sale, plain(), item), sale);
        }
        assert!(
            !fits(Shelf::All, plain(), &adult) && fits(Shelf::All, plain(), &full) && fits(Shelf::All, plain(), &free)
        );
        let coming = Item { coming: true, price: None, ..game(1) };
        assert!(fits(Shelf::Coming, plain(), &coming) && !fits(Shelf::All, plain(), &coming));
        // Its price is not known yet.
        assert!(!fits(Shelf::Coming, Filter { most: Some(500), ..plain() }, &coming));
        assert!(fits(Shelf::Under(10), plain(), &good) && !fits(Shelf::Under(5), plain(), &good));
        let mut unknown = game(1);
        unknown.facts.reviews = 2;
        assert!(fits(Shelf::Sale, plain(), &unknown));
        assert!(!fits(Shelf::Sale, Filter { order: Order::Price, ..plain() }, &unknown));
    }

    #[test]
    fn the_store_is_asked_for_what_the_filters_say() {
        let filter = Filter {
            least_saving: Some(50),
            least_rating: Some(80),
            genre: Some(19),
            controller: true,
            ..Filter::default()
        };
        let url = pages(Shelf::All, filter.clone()).query();
        for part in ["%22min_discount_percent%22%3A50", "%22min_score%22%3A7", "%22tagids%22%3A%5B19%5D", "%5B28%5D"] {
            assert!(url.contains(part), "{part} is not in {url}");
        }
        // Only the search knows a price limit.
        let cheap = pages(Shelf::Sale, Filter { most: Some(1500), order: Order::Price, ..filter });
        assert!(cheap.by_search());
        let url = cheap.search();
        for part in ["&maxprice=15&", "&specials=1", "sort_by=Price_ASC", "&tags=19", "&category2=28"] {
            assert!(url.contains(part), "{part} is not in {url}");
        }
        assert!(pages(Shelf::Under(5), Filter::default()).search().contains("maxprice=5&"));
    }

    #[test]
    fn the_biggest_savings_come_first() {
        let mut pages = pages(Shelf::Sale, Filter { order: Order::Saving, ..Filter::default() });
        assert!(pages.query().contains("min_discount_percent%22%3A90"));
        let page = || Page { count: 1, items: vec![game(1)], total: 1 };
        pages.turn(page());
        assert!(pages.query().contains("min_discount_percent%22%3A80") && !pages.is_over());
        // The count of a step is not that of the list.
        assert_eq!(pages.total(), None);
        while !pages.is_over() {
            assert!(pages.turn(page()).is_empty());
        }
    }

    #[test]
    fn sales_that_end_soon_are_put_in_order_here() {
        let filter = Filter { order: Order::Price, ..Filter::default() };
        let mut pages = pages(Shelf::Ending, filter);
        assert!(!pages.by_search() && pages.query().contains("discount_ends_within_hours%22%3A48"));
        let page = |items: Vec<Item>| Page { count: 100, items, total: 150 };
        let costs = |id, cents| Item { price: Some(price(cents, 1000)), ..game(id) };
        assert!(pages.turn(page(vec![costs(1, 700), costs(2, 300)])).is_empty());
        let found: Vec<u32> = pages.turn(page(vec![costs(3, 500)])).iter().map(|item| item.id).collect();
        assert!(pages.is_over());
        assert_eq!(found, [2, 3, 1]);
    }

    #[test]
    fn reads_both_kinds_of_pages() {
        let raw = ["7", "8,9", "10"].map(|ids| format!("<a data-ds-appid=\"{ids}\" class=\"search_result_row big\">"));
        let raw = json!({"results_html": raw.concat(), "total_count": 3});
        assert_eq!(read_search(&raw), Ok((3, vec![7, 10], 3)));
        assert!(read_search(&json!({"success": 1})).is_err());
        let raw = json!({"response": {"metadata": {"total_matching_records": 70}, "store_items": [
            {"item_type": 0, "id": 7, "success": 1, "name": "Cake"}, null]}});
        let page = read_page(&raw, "EUR").unwrap();
        assert_eq!((page.count, page.items.len(), page.items[0].title.as_str(), page.total), (2, 1, "Cake", 70));
        assert!(read_page(&json!({}), "EUR").is_err());
    }
}
