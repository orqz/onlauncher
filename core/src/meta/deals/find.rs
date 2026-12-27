//! Finding a game to buy, and everything there is to know about its price.
use super::*;
use crate::files::hash;

/// Games a search looks at.
const RESULTS: usize = 20;
/// Pictures are only fetched for the first ones.
const PICTURES: usize = 12;

/// A game that a search found.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub title: String,
    pub steam_appid: Option<u32>,
    /// What it costs here.
    pub local: Option<Deal>,
    /// What it costs in the United States, cheapest first, for someone elsewhere.
    pub abroad: Vec<Deal>,
    pub coming: bool,
    pub free: bool,
    pub image: Option<PathBuf>,
    /// What Steam says about it.
    pub facts: Option<StoreFacts>,
}

/// Looks a game up in all stores at once. Blocking; ask when the user pauses typing.
pub fn search(term: &str, country: &str) -> Result<Vec<Found>, String> {
    let term = term.trim();
    if match_key(term).is_empty() {
        return Ok(Vec::new());
    }
    let local = search_steam(term, country);
    let abroad = search_stores(term);
    if let (Err(error), Err(_)) = (&local, &abroad) {
        return Err(error.clone());
    }
    let mut found = join(term, local.unwrap_or_default(), abroad.unwrap_or_default(), country == "US");
    if let (Ok(currency), Ok(rates)) = (steam::currency(country), rates()) {
        found.iter_mut().for_each(|found| rates::fill(&mut found.abroad, &currency, &rates));
    }
    let art = |found: &Found| {
        let header = found.steam_appid.map(|id| format!("{STEAM_ART}/{id}/header.jpg"));
        header.into_iter().collect::<Vec<_>>()
    };
    let wanted: Vec<Vec<String>> = found.iter().take(PICTURES).map(art).collect();
    for (found, image) in found.iter_mut().zip(download_all(&wanted)) {
        found.image = image;
    }
    Ok(found)
}

fn search_steam(term: &str, country: &str) -> Result<Vec<Item>, String> {
    let url = format!("{STEAM}/api/storesearch/?term={}&cc={country}&l=en", encode(term));
    let name = format!("find-{country}-{:016x}.json", hash(term));
    let raw = cached_json(&name, HOUR, &url, |v| v["items"].is_array())?;
    let ids: Vec<u32> = list(&raw["items"])
        .iter()
        .filter(|item| item["type"] == "app")
        .filter_map(|item| item["id"].as_u64()?.try_into().ok())
        .take(RESULTS)
        .collect();
    let mut answer = ask(&ids, country, HOUR);
    match answer.problem {
        Some(problem) if answer.items.is_empty() && !ids.is_empty() => Err(problem),
        // In the order of the store.
        _ => Ok(ids.iter().filter_map(|id| answer.items.remove(id)).filter(|item| !item.title.is_empty()).collect()),
    }
}

fn search_stores(term: &str) -> Result<Vec<Deal>, String> {
    let url = format!("{CHEAPSHARK}/api/1.0/deals?title={}&pageSize=60", encode(term));
    let name = format!("find-stores-{:016x}.json", hash(term));
    let raw = cached_json(&name, HOUR, &url, Value::is_array)?;
    let (stores, seen) = (stores()?, saved_at(&name));
    let deal = |item: &Value| parse_deal(item, &text(&item["title"]), "salePrice", "normalPrice", &stores);
    Ok(list(&raw).iter().filter_map(deal).map(|deal| Deal { seen, ..deal }).collect())
}

/// Words that only stand in the names of things that are no games.
const EXTRAS: [&str; 6] = ["soundtrack", "ost", "artbook", "dlc", "season pass", "art book"];

/// Whether this is something for a game, or music, and not a game. By its name where Steam says nothing.
pub(super) fn is_extra(title: &str, facts: Option<&StoreFacts>) -> bool {
    if let Some(facts) = facts {
        return facts.kind != Kind::Game;
    }
    let words: Vec<String> =
        title.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    let words = format!(" {} ", words.join(" "));
    EXTRAS.iter().any(|extra| words.contains(&format!(" {extra} ")))
}

/// One entry per game: those with the title that was typed, then those that start with it, then
/// the rest as the stores order them. Music and extras stand behind the games, unless they were asked for.
fn join(term: &str, local: Vec<Item>, mut abroad: Vec<Deal>, home: bool) -> Vec<Found> {
    abroad.sort_by(|a, b| a.price.total_cmp(&b.price));
    let mut found: Vec<Found> = local
        .into_iter()
        .map(|item| Found {
            local: item.deal(),
            title: item.title,
            steam_appid: Some(item.id),
            coming: item.coming,
            free: item.free,
            facts: Some(item.facts),
            ..Found::default()
        })
        .collect();
    // A remake has the title of the old game, and one that is not out has no price in any store.
    let out = found.iter().enumerate().filter(|(_, found)| !found.coming);
    let mut places: HashMap<String, usize> = out.map(|(at, found)| (match_key(&found.title), at)).collect();
    for mut deal in abroad {
        let same = |found: &Found| deal.steam_appid.is_some() && found.steam_appid == deal.steam_appid;
        let key = match_key(&deal.title);
        let other = |at: &usize| deal.steam_appid.is_some() && found[*at].steam_appid.is_some();
        let named = places.get(&key).copied().filter(|at| !other(at));
        let at = found.iter().position(same).or(named).unwrap_or_else(|| {
            places.insert(key, found.len());
            found.push(Found { title: deal.title.clone(), steam_appid: deal.steam_appid, ..Found::default() });
            found.len() - 1
        });
        deal.us_only = !home;
        if let Some(local) = found[at].local.as_mut().filter(|_| deal.store == "Steam") {
            // The same store, so its price here is the one that counts. The link is CheapShark's,
            // as it asks for.
            local.url = deal.url;
        } else {
            found[at].abroad.push(deal);
        }
    }
    let wanted = match_key(term);
    let extras = is_extra(term, None);
    found.sort_by_key(|found| {
        let key = match_key(&found.title);
        let place = if key == wanted {
            0
        } else if key.starts_with(&wanted) {
            1
        } else {
            2
        };
        (place > 0 && !extras && is_extra(&found.title, found.facts.as_ref()), place)
    });
    found.truncate(RESULTS * 2);
    found
}

// ---- One game ----

/// All there is to know about the price of a game.
#[derive(Clone, Debug, Default)]
pub struct Prices {
    /// Official offers: those that can be paid here, cheapest first, then those with `us_only`. The
    /// latter are what people pay in the United States, and have to say so.
    pub offers: Vec<Deal>,
    /// What GG.deals knows. None without the user's own key for it.
    pub key_sites: Option<KeySites>,
    /// Official shops to look in by hand, because nobody gives their prices.
    pub links: Vec<Link>,
    /// The best sources first.
    pub lowest: Vec<Lowest>,
    /// How the local price compares to the lowest one.
    pub mark: Option<Mark>,
    /// None when too little is known.
    pub advice: Option<Advice>,
    pub history: History,
    /// Editions and bundles, as Steam sells them.
    pub choices: Vec<Choice>,
    /// Bundles of other shops that the game is in.
    pub bundles: Vec<Bundle>,
    /// Has to be shown when an offer says "about".
    pub rates_note: Option<String>,
    /// One sentence when a source could not be asked.
    pub problem: Option<String>,
}

impl Prices {
    /// The best official price that can be paid here.
    pub fn best(&self) -> Option<&Deal> {
        self.offers.iter().find(|deal| !deal.us_only)
    }
}

/// Everything about the price of one game. Blocking.
pub fn prices_of(title: &str, appid: Option<u32>, config: &Config) -> Result<Prices, String> {
    let country = price_country(config);
    let mut problem = None;
    let item = appid.and_then(|id| {
        let mut answer = ask(&[id], &country, HOUR);
        problem = answer.problem.take();
        answer.items.remove(&id)
    });
    let local = appid.map_or(Ok(None), |id| itad::local(id, title, &country, config));
    let local = local.unwrap_or_else(|error| {
        problem.get_or_insert(error);
        None
    });
    let compared = compared(title, appid).and_then(|raw| match raw {
        Some(raw) => Ok(Some((parse_offers(&raw, &stores()?), parse_lowest(&raw, country != "US")))),
        None => Ok(None),
    });
    let abroad = compared.unwrap_or_else(|error| {
        problem.get_or_insert(error);
        None
    });
    let nothing = item.is_none() && local.is_none() && abroad.is_none();
    if let Some(problem) = problem.take_if(|_| nothing) {
        return Err(problem);
    }
    let money = steam::currency(&country).ok().zip(rates().ok());
    let mut prices = put_together(item, local, abroad, country == "US", money);
    prices.key_sites = keys::key_sites(appid, &country, config);
    prices.links = keys::official_searches(title);
    prices.links.retain(|link| !prices.offers.iter().any(|deal| match_key(&deal.store) == match_key(link.name)));
    prices.problem = problem;
    Ok(prices)
}

/// Only the offers, for a game that the user has. Such pages are opened often, so it does without the user's keys. Blocking.
pub fn offers(game: &Game, config: &Config) -> Result<Vec<Deal>, String> {
    let config = Config { country: config.country.clone(), hide_key_sites: true, ..Config::default() };
    // Games from other stores have a Steam price as well.
    prices_of(game.original_title(), sure_appid(game).ok(), &config).map(|prices| prices.offers)
}

/// Where to look by hand when no prices can be had. Asks nobody.
pub fn places(title: &str) -> Prices {
    Prices { links: keys::official_searches(title), ..Prices::default() }
}

fn parse_lowest(raw: &Value, us_only: bool) -> Option<Lowest> {
    let lowest = &raw["cheapestPriceEver"];
    let price = Money::from_units(number(&lowest["price"])?, "USD")?;
    Some(Lowest { price, when: lowest["date"].as_u64(), known: Known::Ever("CheapShark"), us_only })
}

type Abroad = (Vec<Deal>, Option<Lowest>);

/// `money` is the user's currency and the rates to it.
fn put_together(
    item: Option<Item>,
    local: Option<itad::Local>,
    abroad: Option<Abroad>,
    home: bool,
    money: Option<(String, Rates)>,
) -> Prices {
    let local = local.unwrap_or_default();
    let mut offers = local.offers;
    let mut lowest: Vec<Lowest> = local.lowest.into_iter().collect();
    if let Some(steam) = item.as_ref().and_then(Item::deal) {
        offers.retain(|deal| deal.store != "Steam");
        offers.push(steam);
    }

    let (abroad, ever) = abroad.unwrap_or_default();
    let cheapest = abroad.first().map(Deal::now);
    for mut deal in abroad {
        match offers.iter_mut().find(|known| match_key(&known.store) == match_key(&deal.store)) {
            // CheapShark asks that its own links are used for the stores it compares.
            Some(known) => known.url = deal.url,
            // Steam did answer, and does not sell it here.
            None if deal.store == "Steam" && item.is_some() => {}
            None => {
                deal.us_only = !home;
                offers.push(deal);
            }
        }
    }
    lowest.extend(ever);

    let mut prices = Prices { bundles: local.bundles, ..Prices::default() };
    let own = item.as_ref().and_then(|item| Some(item.price.as_ref()?.now.currency.clone()));
    let own = money.as_ref().map(|(currency, _)| currency.clone()).or(own).unwrap_or_else(|| "USD".into());
    if let Some((currency, rates)) = &money {
        rates::fill(&mut offers, currency, rates);
        prices.rates_note = offers.iter().any(|deal| deal.about.is_some()).then(|| rates.note());
    }
    rates::sort(&mut offers, &own);
    prices.offers = offers;

    if let Some(item) = item {
        prices.choices = item.choices;
        prices.history = History::load(item.id, &own);
        lowest.extend(Lowest::seen(&prices.history));
    }
    let time = now();
    if let Some(best) = prices.best().cloned() {
        let now = best.now();
        prices.mark = lowest.iter().filter(|lowest| !lowest.us_only).find_map(|lowest| mark(&now, lowest, time));
        let normal = now.same((best.normal_price * 100.0).round() as u64).max_of(&now);
        let price = Price { now, normal, percent: best.savings_percent, ends: best.ends };
        let case =
            judge::Case { price: &price, lowest: &lowest, abroad: cheapest.as_ref(), now: time, today: Date::today() };
        prices.advice = case.advice();
    }
    prices.lowest = lowest;
    prices
}

// ---- Deals of the day ----

/// The lists that make up the deals: what CheapShark rates highest, what players rate highest, and
/// good games for little money.
const LISTS: [&str; 3] =
    ["sortBy=DealRating", "sortBy=Reviews&minimumReviewCount=500", "sortBy=DealRating&upperPrice=5&steamRating=80"];

/// Everything on sale worth a look, with local prices and facts, in no particular order, and one
/// sentence if a part is missing. Call it when the user opens the deals, never by itself. Blocking.
pub fn feed(country: &str) -> Result<(Vec<Deal>, Option<String>), String> {
    let mut problem = None;
    let mut ids = Vec::new();
    let mut scores = HashMap::new();
    for (at, order) in LISTS.iter().enumerate() {
        let url = format!("{CHEAPSHARK}/api/1.0/deals?storeID=1&onSale=1&pageSize=60&{order}");
        match cached_json(&format!("deals-list-{at}.json"), HOUR, &url, Value::is_array) {
            Ok(raw) => {
                for item in list(&raw) {
                    let Some(id) = shark::steam_id(item) else { continue };
                    ids.push(id);
                    scores.insert(id, (score(&item["metacriticScore"]), link(item)));
                }
            }
            Err(error) => problem = Some(error),
        }
    }
    let url = format!("{STEAM}/api/featuredcategories?cc={country}&l=en");
    match cached_json(&format!("deals-steam-{country}.json"), HOUR, &url, |v| v["specials"]["items"].is_array()) {
        Ok(raw) => {
            let items = list(&raw["specials"]["items"]).iter();
            // Other types are bundles, whose ids are not game ids.
            let games = items.filter(|item| number(&item["type"]) == Some(0.0));
            ids.splice(0..0, games.filter_map(|item| item["id"].as_u64()?.try_into().ok()));
        }
        Err(error) => problem = Some(error),
    }
    let mut asked = HashSet::new();
    ids.retain(|id| asked.insert(*id));
    let mut answer = ask(&ids, country, HOUR);
    problem = answer.problem.take().or(problem);
    let deals: Vec<Deal> = ids
        .iter()
        .filter_map(|id| {
            let item = answer.items.get(id).filter(|item| !item.facts.adult)?;
            let mut deal = item.deal().filter(|deal| deal.savings_percent > 0)?;
            if let Some((metacritic, link)) = scores.remove(id) {
                deal.metacritic = metacritic;
                deal.url = link.unwrap_or(deal.url);
            }
            Some(deal)
        })
        .collect();
    match problem {
        Some(problem) if deals.is_empty() => Err(problem),
        problem => Ok((deals, problem)),
    }
}

/// Wide pictures of games on Steam, to be asked for a few at a time. Not every game has one. Blocking.
pub fn pictures(appids: &[u32]) -> Vec<(u32, Option<PathBuf>)> {
    let wanted: Vec<Vec<String>> = appids.iter().map(|id| vec![format!("{STEAM_ART}/{id}/header.jpg")]).collect();
    appids.iter().copied().zip(download_all(&wanted)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::steam::tests::{item, price};
    use super::super::tests::eur;
    use super::*;
    use serde_json::json;

    fn dollars(title: &str, store: &str, price: f32, appid: Option<u32>) -> Deal {
        let url = format!("https://www.cheapshark.com/redirect?dealID={store}");
        let currency = "USD".into();
        Deal { title: title.into(), store: store.into(), price, currency, steam_appid: appid, url, ..Deal::default() }
    }

    #[test]
    fn one_entry_per_game() {
        let local = vec![item(2, "Hades II", Some(price(1739, 2899))), item(1, "Hades", Some(price(612, 2450)))];
        let abroad = vec![
            dollars("Hades", "GOG", 7.0, None),
            dollars("Hades", "Steam", 6.24, Some(1)),
            dollars("Hades", "GameBillet", 5.0, Some(1)),
            dollars("Shades", "GOG", 1.0, None),
        ];
        let found = join("hades", local, abroad, false);
        let titles: Vec<_> = found.iter().map(|found| found.title.as_str()).collect();
        assert_eq!(titles, ["Hades", "Hades II", "Shades"]);
        let stores: Vec<_> = found[0].abroad.iter().map(|deal| (deal.store.as_str(), deal.us_only)).collect();
        assert_eq!(stores, [("GameBillet", true), ("GOG", true)]);
        let steam = found[0].local.as_ref().unwrap();
        assert_eq!((steam.now(), steam.url.ends_with("dealID=Steam")), (eur(612), true));
        assert!(found[2].local.is_none());
    }

    #[test]
    fn a_remake_does_not_take_the_prices_of_the_old_game() {
        let remake = Item { coming: true, ..item(9, "Hades", None) };
        let abroad = vec![dollars("Hades", "GOG", 7.0, None), dollars("Hades", "Fanatical", 5.0, Some(1))];
        let found = join("hades", vec![remake, item(1, "Hades™", Some(price(612, 2450)))], abroad, false);
        assert!(found[0].abroad.is_empty() && found[0].coming);
        assert_eq!((found.len(), found[1].abroad.len()), (2, 2));
    }

    #[test]
    fn games_stand_before_their_music() {
        let mut music = item(3, "Hades Original Soundtrack", Some(price(799, 799)));
        music.facts.kind = Kind::Other;
        let local =
            || vec![music.clone(), item(1, "Hades", Some(price(612, 2450))), item(4, "Shades", Some(price(100, 100)))];
        let abroad = || vec![dollars("Hades - OST", "GOG", 1.0, None), dollars("Ghost of Hades", "GOG", 2.0, None)];
        let titles = |term: &str| -> Vec<String> {
            join(term, local(), abroad(), false).into_iter().map(|found| found.title).collect()
        };
        assert_eq!(titles("hades"), ["Hades", "Shades", "Ghost of Hades", "Hades Original Soundtrack", "Hades - OST"]);
        assert_eq!(titles("hades original soundtrack")[0], "Hades Original Soundtrack");
    }

    #[test]
    fn american_prices_stay_american() {
        let raw = json!({"cheapestPriceEver": {"price": "2.00", "date": 1758129350}});
        let abroad = || vec![dollars("Hades", "GOG", 2.0, None), dollars("Hades", "Steam", 6.24, Some(1))];
        let game = |id| Some(item(id, "Hades", Some(price(612, 2450))));
        let compared = || Some((abroad(), parse_lowest(&raw, true)));
        let prices = put_together(game(900_001), None, compared(), false, None);
        let offers = |prices: &Prices| -> Vec<(String, bool)> {
            prices.offers.iter().map(|deal| (deal.store.clone(), deal.us_only)).collect()
        };
        assert_eq!(offers(&prices), [("Steam".into(), false), ("GOG".into(), true)]);
        assert_eq!(prices.advice.as_ref().unwrap().reason, "It was never cheaper in US stores.");
        // The American lowest says nothing about the price here.
        assert_eq!(prices.mark, None);
        assert_eq!(prices.lowest[0].words(), "Lowest ever in US stores $2.00, says CheapShark");

        // However low it looks, it stays below what can be paid here.
        let rates: Rates = serde_json::from_value(json!({"day": "2026-12-24", "per_euro": {"USD": 1.0}})).unwrap();
        let prices = put_together(game(900_001), None, compared(), false, Some(("EUR".into(), rates)));
        assert_eq!(prices.offers[1].about, Some(eur(200)));
        assert_eq!(prices.best().unwrap().store, "Steam");
        assert!(prices.rates_note.is_some());

        // Steam does not sell it here, so its American price is no use.
        let prices = put_together(Some(item(900_002, "Hades", None)), None, Some((abroad(), None)), false, None);
        assert_eq!(offers(&prices), [("GOG".into(), true)]);
        assert!(prices.advice.is_none() && prices.best().is_none());
    }

    #[test]
    fn at_home_all_stores_are_equal() {
        let mut game = item(900_003, "Hades", Some(price(624, 2499)));
        let steam = game.price.as_mut().unwrap();
        (steam.now, steam.normal) = (Money::new(624, "USD"), Money::new(2499, "USD"));
        let lowest = parse_lowest(&json!({"cheapestPriceEver": {"price": "2.00"}}), false);
        let gog = Deal { normal_price: 20.0, ..dollars("Hades", "GOG", 2.0, None) };
        let abroad = vec![gog, dollars("Hades", "Steam", 6.24, Some(1))];
        let prices = put_together(Some(game), None, Some((abroad, lowest)), true, None);
        assert!(prices.offers[0].store == "GOG" && prices.offers.iter().all(|deal| !deal.us_only));
        assert_eq!(prices.mark, Some(Mark::BestEver));
        assert_eq!(prices.advice.unwrap().reason, "It was never cheaper.");
    }

    #[test]
    fn an_empty_search_asks_nobody() {
        assert!(search("  ™ ", "PT").unwrap().is_empty());
        assert!(parse_lowest(&json!({}), true).is_none());
    }
}
