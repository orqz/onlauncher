//! The right side of the page about prices: every place to buy the game, best first.
use super::*;
use onlauncher_core::{
    history::Date,
    meta::deals::{
        KEY_SITES_NOTE,
        shops::{self, By, Works, same_shop},
    },
};

#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Shop(Offer),
    /// The heading of a group, with a note.
    Head(&'static str, &'static str),
    Note(String),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Offer {
    pub name: String,
    pub note: String,
    /// Rating of the shop, such as "4.4" out of 5.
    pub score: Option<String>,
    /// A second line below the note.
    pub hint: String,
    /// "about" or "from", shown before the price.
    pub before: &'static str,
    /// None if the price is unknown, so there is only a page to open.
    pub price: Option<String>,
    pub saving: u32,
    pub url: String,
}

pub(super) fn saving(price: f32, normal: f32) -> u32 {
    if normal > price { ((1.0 - price / normal) * 100.0).floor() as u32 } else { 0 }
}

/// A key or a gift. `normal` is the full price in the same currency.
fn key_offer(offer: &shops::Offer, gift: bool, normal: f32) -> Offer {
    let platform = crate::words::name(&offer.platform);
    let note = match (&offer.works, gift) {
        (Works::Everywhere, false) => format!("{platform} key, worldwide"),
        (Works::Europe, false) => format!("{platform} key for Europe"),
        (Works::In(place), false) => format!("{platform} key: {place}"),
        (Works::Everywhere, true) => "Gift, worldwide".into(),
        (Works::Europe, true) => "Gift for Europe".into(),
        (Works::In(place), true) => format!("Gift: {place}"),
    };
    let code = offer.code.as_ref().map(|code| crate::words::name(code));
    let hint = match (code, offer.by) {
        (Some(code), None) => format!("Code {code}"),
        (Some(code), Some(By::Card)) => format!("Code {code}, by card"),
        (Some(code), Some(By::PayPal)) => format!("Code {code}, with PayPal"),
        (None, _) if offer.official => "Official shop".into(),
        (None, Some(By::Card)) => "Pay by card".into(),
        (None, Some(By::PayPal)) => "Pay with PayPal".into(),
        (None, None) => String::new(),
    };
    let price = offer.about.as_ref().unwrap_or(&offer.price);
    Offer {
        name: offer.shop.clone(),
        // The exact price comes first if the large one is converted.
        note: if offer.about.is_some() { format!("{} there", offer.price) } else { note },
        score: offer.score.map(|score| format!("{score:.1}")),
        hint,
        before: if offer.about.is_some() { "about" } else { "" },
        price: Some(price.to_string()),
        saving: if offer.about.is_some() { 0 } else { saving(offer.price.units(), normal) },
        url: offer.url.clone(),
    }
}

/// Official offers and keys in one list, cheapest first. Converted prices come last.
fn priced(prices: &Prices, shops: Option<&Shops>) -> Vec<Entry> {
    let keys = || shops.into_iter().flat_map(|shops| &shops.keys);
    let normal = prices.best().map_or(0.0, |deal| deal.normal_price);
    let (mut real, mut rough) = (vec![], vec![]);
    for deal in &prices.offers {
        let until = deal.ends.map(|ends| format!("until {}", deals::day(ends)));
        let (note, before, price) = match &deal.about {
            Some(about) if deal.us_only => (format!("{} in the US", deal.now()), "about", about.to_string()),
            _ if deal.us_only => ("US price".into(), "", deal.now().to_string()),
            _ => (until.unwrap_or_default(), "", deal.now().to_string()),
        };
        let offer = Offer {
            name: deal.store.clone(),
            note,
            before,
            price: Some(price),
            saving: deal.savings_percent,
            url: deal.url.clone(),
            ..Offer::default()
        };
        // A local price of a shop is better than its price in the United States.
        let better = keys().any(|key| key.about.is_none() && same_shop(&key.shop, &deal.store));
        match deal.us_only {
            true if !better => rough.push((deal.about.as_ref().map_or(u64::MAX, |about| about.cents), offer)),
            true => {}
            false => real.push((deal.now().cents, offer)),
        }
    }
    for key in keys() {
        if prices.offers.iter().any(|deal| !deal.us_only && same_shop(&key.shop, &deal.store)) {
            continue;
        }
        let list = if key.about.is_some() { &mut rough } else { &mut real };
        list.push((key.about.as_ref().unwrap_or(&key.price).cents, key_offer(key, false, normal)));
    }
    real.sort_by_key(|(cents, _)| *cents);
    rough.sort_by_key(|(cents, _)| *cents);
    real.into_iter().chain(rough).map(|(_, offer)| Entry::Shop(offer)).collect()
}

/// Gifts and larger editions, each in their own group.
fn more_keys(shops: &Shops, normal: f32) -> Vec<Entry> {
    /// More than these are never the better choice.
    const MOST: usize = 4;
    let mut list = vec![];
    if !shops.gifts.is_empty() {
        list.push(Entry::Head("Gifts", "Not a key: a seller adds you on Steam and sends you the game there."));
        list.extend(shops.gifts.iter().take(MOST).map(|gift| Entry::Shop(key_offer(gift, true, normal))));
    }
    if !shops.editions.is_empty() {
        list.push(Entry::Head("Keys for other editions", "The cheapest shop for each."));
        list.extend(shops.editions.iter().take(MOST).map(|key| {
            Entry::Shop(Offer {
                name: key.edition.clone().unwrap_or_default(),
                note: format!("{} key from {}", crate::words::name(&key.platform), crate::words::name(&key.shop)),
                ..key_offer(key, false, 0.0)
            })
        }));
    }
    list
}

/// The note about prices of keys.
fn about_keys(shops: &Result<Option<Box<Shops>>, String>) -> String {
    match shops {
        Err(problem) => problem.clone(),
        Ok(None) => "No key prices found for this game on AllKeyShop.".into(),
        Ok(Some(shops)) if shops.keys.is_empty() => "No shop on AllKeyShop has a key that works here right now.".into(),
        Ok(Some(shops)) => {
            let from =
                format!("Prices of keys come from AllKeyShop, {}, with all fees.", deals::age(shops.seen, now()));
            [&from, "They change often.", "Most key shops are resellers and decide about refunds themselves."].join(" ")
        }
    }
}

/// All entries, best first, with their headings and notes.
pub(super) fn entries(prices: &Prices, sheet: &Sheet, mine: &Mine) -> Vec<Entry> {
    let (title, appid) = (sheet.title.as_str(), sheet.appid);
    let shop = |name: &str, note: String, before, price: Option<String>, url: &str| {
        Entry::Shop(Offer { name: name.into(), note, before, price, url: url.into(), ..Offer::default() })
    };
    let found = sheet.found();
    let mut list = priced(prices, found);
    match &sheet.shops {
        Some(shops) => list.push(Entry::Note(about_keys(shops))),
        None if sheet.asks_shops => list.push(Entry::Note("Asking key shops…".into())),
        None => {}
    }
    list.extend(
        found.into_iter().flat_map(|shops| more_keys(shops, prices.best().map_or(0.0, |deal| deal.normal_price))),
    );
    for bundle in &prices.bundles {
        let price = bundle.tiers.first().map(|tier| tier.price.to_string());
        let until = bundle.ends.map(|ends| format!(", until {}", deals::day(ends))).unwrap_or_default();
        let new = match bundle.new_games(mine).first() {
            Some((new, _)) if bundle.tiers[0].games.len() > *new => format!(", {new} new to you"),
            _ => String::new(),
        };
        list.push(shop(&bundle.shop, format!("In a bundle{new}{until}"), "from", price, &bundle.url));
    }
    let links = prices
        .links
        .iter()
        .filter(|link| !found.is_some_and(|shops| shops.keys.iter().any(|key| same_shop(&key.shop, link.name))));
    list.extend(links.map(|link| shop(link.name, "Look for the price there".into(), "", None, &link.url)));
    for page in deals::bundle_pages() {
        list.push(shop(page.name, "Bundles of today".into(), "", None, &page.url));
    }
    list.extend(choices(prices, title, appid, &sheet.sets));
    if let Some(sites) = &prices.key_sites {
        if let Some((price, page)) = sites.best.as_ref().zip(sites.page.as_ref()) {
            list.push(Entry::Head("Key sites", KEY_SITES_NOTE));
            list.push(shop("GG.deals", "Lowest on key sites".into(), "from", Some(price.to_string()), page));
        }
        list.extend(sites.problem.clone().map(Entry::Note));
    }
    let seen = prices
        .offers
        .iter()
        .filter_map(|deal| deal.seen)
        .min()
        .map(|seen| format!("Prices are from {}.", deals::age(seen, now())));
    let abroad = prices.offers.iter().any(|deal| deal.us_only).then(|| "US prices come from CheapShark.".to_owned());
    // The advice may contain it already.
    let sale = deals::running(Date::today()).or_else(|| deals::next_sale(Date::today())).filter(|_| appid.is_some());
    let sale = sale.filter(|sale| prices.advice.as_ref().is_none_or(|advice| !advice.reason.contains(sale.name)));
    let sale = sale.map(|sale| format!("The {}.", sale.words()));
    let words: Vec<String> =
        [sale, seen, abroad, prices.rates_note.clone(), prices.problem.clone()].into_iter().flatten().collect();
    list.extend((!words.is_empty()).then(|| Entry::Note(words.join(" "))));
    list
}

/// Larger editions and bundles in the same store.
fn choices(prices: &Prices, title: &str, appid: Option<u32>, sets: &[Set]) -> Vec<Entry> {
    /// More than these would be too long a list.
    const MOST: usize = 5;
    let Some(appid) = appid else { return vec![] };
    let plain = |name: &str| name.trim().eq_ignore_ascii_case(title.trim());
    let more = prices
        .choices
        .iter()
        .filter(|choice| !choice.title.is_empty() && (choice.bundle.is_some() || !plain(&choice.title)));
    let mut offers: Vec<Entry> = more
        .take(MOST)
        .map(|choice| {
            let page = choice.bundle.map(|id| format!("https://store.steampowered.com/bundle/{id}/"));
            let url = page.unwrap_or_else(|| format!("https://store.steampowered.com/app/{appid}/"));
            let note = match sets.iter().find(|set| set.url == url) {
                Some(set) => set.note(),
                None if choice.bundle.is_some() && choice.games > 1 => format!("Bundle of {} on Steam", choice.games),
                None if choice.bundle.is_some() => "Bundle on Steam".into(),
                None => "On Steam".into(),
            };
            Entry::Shop(Offer {
                name: choice.title.clone(),
                note,
                price: Some(choice.price.now.to_string()),
                saving: choice.price.percent,
                url,
                ..Offer::default()
            })
        })
        .collect();
    if !offers.is_empty() {
        offers.insert(0, Entry::Head("Editions and bundles", "More than the plain game, on Steam."));
    }
    offers
}
