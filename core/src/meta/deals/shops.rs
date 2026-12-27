//! What shops ask for a key, key shops as well as official ones, from AllKeyShop
//! (<https://www.allkeyshop.com/blog/>).
//!
//! Its terms forbid taking its prices in bulk. So one page is read when the user opens the prices of
//! that game, never for a list, never ahead of time and never by the background look. The answer is
//! kept for hours, and a shop is opened with the link the page gives, as the site asks.
//!
//! The cheapest offers there are often accounts that other people used. Those are left out.
use super::*;
use crate::files::{hash, read, write_atomic};

const SITE: &str = "https://www.allkeyshop.com";
const PAGE_LIMIT: u64 = 4 << 20;
const FRESH: u64 = 3 * 60 * 60;
/// When the site can't be asked, prices up to this age still help. Older ones mislead.
const USABLE: u64 = 24 * 60 * 60;
/// How long to believe that a game is not there.
const ABSENT: u64 = 7 * 24 * 60 * 60;

const CHANGED: &str = "AllKeyShop's page has changed, so its prices can't be read right now.";
const SILENT: &str = "AllKeyShop does not answer right now.";

/// Everything a page offers that works in the user's country, cheapest first and once per shop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shops {
    /// Keys for the plain game.
    pub keys: Vec<Offer>,
    /// The plain game as a gift from a stranger on Steam.
    pub gifts: Vec<Offer>,
    /// The cheapest key for each larger edition.
    pub editions: Vec<Offer>,
    pub seen: u64,
    /// The lowest price of a key that onlauncher saw itself, and since when it has looked.
    #[serde(skip)]
    pub lowest: Option<(Money, u64)>,
}

impl Shops {
    /// Says nothing on the first day, when the lowest price is the only one it saw.
    pub fn lowest_words(&self) -> Option<String> {
        const DAY: u64 = 24 * 60 * 60;
        let (price, since) = self.lowest.as_ref().filter(|(_, since)| self.seen.saturating_sub(*since) >= DAY)?;
        Some(format!("Lowest key price seen here since {} {price}", day(*since)))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub shop: String,
    /// What people give the shop, out of 5.
    pub score: Option<f32>,
    /// Gets its keys from the publisher.
    pub official: bool,
    /// What is really paid, with the code and all fees.
    pub price: Money,
    /// About the same in the user's own currency, where the site doesn't have that.
    pub about: Option<Money>,
    /// The way to pay that has this price, when another costs more or there is no other.
    pub by: Option<By>,
    /// To be entered in the shop.
    pub code: Option<String>,
    /// None for the plain game.
    pub edition: Option<String>,
    /// Where the game is played.
    pub platform: String,
    pub works: Works,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum By {
    Card,
    PayPal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Works {
    #[default]
    Everywhere,
    Europe,
    /// The name the site has for it. The user's country is part of it.
    In(String),
}

/// A page that was read, or that there is none.
#[derive(Serialize, Deserialize)]
struct Kept {
    seen: u64,
    /// The game's name in the address.
    slug: Option<String>,
    shops: Shops,
}

/// The offers for a game whose prices the user just opened. None if the site does not have it.
/// `wanted` is asked before every request, as the user may have moved on. Blocking.
pub fn shops_of(
    title: &str,
    appid: Option<u32>,
    config: &Config,
    wanted: impl Fn() -> bool,
) -> Result<Option<Shops>, String> {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    let country = price_country(config);
    let own = steam::currency(&country)?;
    let time = now();
    let path = cache_dir().join(format!("shops-{country}-{:016x}.json", hash(title)));
    let kept = read(&path, JSON_LIMIT).ok().and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
    let age = kept.as_ref().map_or(u64::MAX, |kept| time.saturating_sub(kept.seen));
    let enough = kept.as_ref().map_or(0, |kept| if kept.slug.is_some() { FRESH } else { ABSENT });
    let mut shops = if age < enough {
        kept.and_then(|kept| kept.slug.map(|_| kept.shops))
    } else {
        let known = kept.as_ref().and_then(|kept| kept.slug.as_deref());
        match look_up(title, known, &country, &own, wanted) {
            Ok(Some((slug, shops))) => {
                keep(&path, &Kept { seen: time, slug: Some(slug), shops: shops.clone() });
                if let (Some(id), Some(first)) = (appid, shops.keys.first()) {
                    seen::note_key(id, &first.price, time);
                }
                Some(shops)
            }
            Ok(None) => {
                keep(&path, &Kept { seen: time, slug: None, shops: Shops::default() });
                None
            }
            Err(error) => Some(kept.filter(|_| age < USABLE).map(|kept| kept.shops).ok_or(error)?),
        }
    };
    if let Some(shops) = &mut shops {
        shops.lowest = appid.and_then(|id| {
            let history = History::of_keys(id, &own);
            Some((history.lowest()?.0, history.since()?))
        });
        if let Ok(rates) = rates() {
            let offers = shops.keys.iter_mut().chain(&mut shops.gifts).chain(&mut shops.editions);
            offers
                .filter(|offer| offer.price.currency != own)
                .for_each(|offer| offer.about = rates.convert(&offer.price, &own));
        }
    }
    Ok(shops)
}

fn keep(path: &Path, kept: &Kept) {
    // A full disk should not hide a good answer.
    let _ = serde_json::to_vec(kept).map(|bytes| write_atomic(path, &bytes));
}

type Found = Option<(String, Shops)>;

fn look_up(
    title: &str,
    known: Option<&str>,
    country: &str,
    currency: &str,
    wanted: impl Fn() -> bool,
) -> Result<Found, String> {
    // Other currencies than these three are not there.
    let (part, currency) = match currency {
        "USD" => ("en-us/", "USD"),
        "GBP" => ("en-gb/", "GBP"),
        _ => ("", "EUR"),
    };
    let mut slugs = slugs(title);
    if let Some(known) = known {
        slugs = vec![known.to_owned()];
    }
    for slug in slugs {
        if !wanted() {
            return Err("Not needed any more.".into());
        }
        let url = format!("{SITE}/blog/{part}buy-{slug}-cd-key-compare-prices/");
        let Some(page) = polite::page(&url, PAGE_LIMIT).map_err(|_| SILENT)? else { continue };
        let page = String::from_utf8_lossy(&page);
        let product = product(&page).ok_or(CHANGED)?;
        if name_key(&product.name) == name_key(title) {
            if product.currency != currency {
                return Err(CHANGED.into());
            }
            return Ok(Some((slug, parse(&page, country, currency)?)));
        }
    }
    Ok(None)
}

// ---- Finding the page ----

/// "III" and "3" are the same number. The site has most of them as digits.
fn digits(word: &str) -> &str {
    const ROMAN: [&str; 15] =
        ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "xiii", "xiv", "xv"];
    const DIGITS: [&str; 15] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];
    ROMAN.iter().position(|roman| *roman == word).map_or(word, |at| DIGITS[at])
}

/// Lowercase letters and digits, with `other` deciding what becomes of the rest.
fn words(title: &str, other: impl Fn(char) -> Option<char>) -> Vec<String> {
    let plain: String = title
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .filter_map(|c| if c.is_alphanumeric() { Some(c) } else { other(c) })
        .collect();
    plain.split_whitespace().map(match_key).filter(|word| !word.is_empty()).collect()
}

/// The same for all ways to write a title, and different for a sequel, an edition or an add-on.
fn name_key(title: &str) -> String {
    let words = words(title, |c| if matches!(c, '\'' | '’' | '.') { None } else { Some(' ') });
    words.iter().map(|word| digits(word)).collect()
}

/// What a title may be in the address, likeliest first.
fn slugs(title: &str) -> Vec<String> {
    let spaced = words(title, |c| if matches!(c, '\'' | '’') { None } else { Some(' ') });
    let joined = words(title, |c| if c.is_whitespace() || c == '-' { Some(' ') } else { None });
    let mut slugs: Vec<String> = Vec::new();
    for slug in [
        spaced.iter().map(|word| digits(word)).collect::<Vec<_>>().join("-"),
        spaced.join("-"),
        joined.iter().map(|word| digits(word)).collect::<Vec<_>>().join("-"),
    ] {
        let safe = !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if safe && !slugs.contains(&slug) {
            slugs.push(slug);
        }
    }
    slugs
}

struct Product {
    name: String,
    currency: String,
}

fn product(page: &str) -> Option<Product> {
    let scripts = page.split("application/ld+json").skip(1);
    let blocks = scripts.filter_map(|rest| rest.split_once('>')?.1.split_once("</script>"));
    let product = blocks
        .filter_map(|(block, _)| serde_json::from_str::<Value>(block).ok())
        .find(|value| value["@type"] == "Product")?;
    let currency = product["offers"]["priceCurrency"].as_str()?.to_owned();
    Some(Product { name: text(&product["name"]), currency }).filter(|product| !product.name.is_empty())
}

// ---- Reading the offers ----

fn parse(page: &str, country: &str, currency: &str) -> Result<Shops, String> {
    let (_, data) = page.split_once("gamePageTrans = ").ok_or(CHANGED)?;
    let data = serde_json::Deserializer::from_str(data).into_iter::<Value>().next();
    let data = data.and_then(Result::ok).ok_or(CHANGED)?;
    let offers = data["prices"].as_array().ok_or(CHANGED)?;
    if !offers.is_empty() && offers.iter().all(|raw| total(raw, currency).is_none()) {
        return Err(CHANGED.into());
    }
    let links = links(page);
    let mut shops = Shops { seen: now(), ..Shops::default() };
    for raw in offers {
        let Some((offer, gift)) = parse_offer(raw, &data, &links, country, currency) else { continue };
        match (gift, &offer.edition) {
            (true, None) => shops.gifts.push(offer),
            (false, None) => shops.keys.push(offer),
            (false, Some(_)) => shops.editions.push(offer),
            (true, Some(_)) => {}
        }
    }
    let once = |offers: &mut Vec<Offer>, what: fn(&Offer) -> &str| {
        let mut seen = HashSet::new();
        offers.sort_by_key(|offer| offer.price.cents);
        offers.retain(|offer| seen.insert(what(offer).to_owned()));
    };
    once(&mut shops.keys, |offer| &offer.shop);
    once(&mut shops.gifts, |offer| &offer.shop);
    once(&mut shops.editions, |offer| offer.edition.as_deref().unwrap_or_default());
    Ok(shops)
}

/// What is paid in the end, by the cheapest way. `price` itself leaves the fees out.
fn total(raw: &Value, currency: &str) -> Option<(Money, Option<By>)> {
    let way = |allowed: &str, price: &str| {
        let price = number(&raw[price]).and_then(|price| Money::from_units(price, currency));
        price.filter(|price| price.cents > 0 && raw[allowed] != false)
    };
    match (way("allowCard", "priceCard"), way("allowPaypal", "pricePaypal")) {
        (Some(card), Some(paypal)) if card.cents == paypal.cents => Some((card, None)),
        (Some(card), Some(paypal)) if paypal < card => Some((paypal, Some(By::PayPal))),
        (Some(card), _) => Some((card, Some(By::Card))),
        (None, Some(paypal)) => Some((paypal, Some(By::PayPal))),
        (None, None) => None,
    }
}

/// The offer, and whether it is a gift. None if it is no key, or not for this user.
fn parse_offer(
    raw: &Value,
    data: &Value,
    links: &HashMap<u64, String>,
    country: &str,
    currency: &str,
) -> Option<(Offer, bool)> {
    let id = |value: &Value| value.as_str().map(str::to_owned).or_else(|| value.as_u64().map(|id| id.to_string()));
    let region = &data["regions"][id(&raw["region"])?];
    let place = region["region_name"].as_str()?.to_uppercase();
    let account = raw["account"] == true || raw["otherProduct"] == true || place.contains("ACCOUNT");
    if account || number(&raw["dispo"]) != Some(1.0) {
        return None;
    }
    let merchant = &data["merchants"][id(&raw["merchant"])?];
    // A store that sells to one country, such as that of Microsoft.
    if merchant["activation"]["country"].as_str().is_some_and(|only| only != country) {
        return None;
    }
    let works = match region["activation"].as_str()? {
        some if some != "*" && !some.split_whitespace().any(|code| code == country) => return None,
        _ if place.contains("ENGLISH") => Works::In("English only".into()),
        "*" => Works::Everywhere,
        _ if matches!(place.as_str(), "EUROPE" | "EMEA" | "GIFT EU" | "XBOX/PC EU") => Works::Europe,
        _ => Works::In(place),
    };
    let edition = text(&data["editions"][id(&raw["edition"])?]["name"]);
    let plain = matches!(edition.to_lowercase().as_str(), "standard" | "standard edition" | "early access");
    if edition.is_empty() {
        return None;
    }
    let (price, by) = total(raw, currency)?;
    let shop = text(&raw["merchantName"]);
    let code = raw["voucher_code"].as_str().map(str::trim).filter(|code| !code.is_empty());
    let number = raw["id"].as_u64()?;
    let offer = Offer {
        score: super::super::number(&merchant["rating"]["score"])
            .filter(|score| (0.1..=5.0).contains(score))
            .map(|s| s as f32),
        official: raw["isOfficial"] == true,
        price,
        about: None,
        by,
        code: code.map(Into::into),
        edition: (!plain).then_some(edition),
        platform: platform(raw["activationPlatform"].as_str()?)?,
        works,
        url: match links.get(&number) {
            Some(url) => url.clone(),
            None => link_to(number, &id(&raw["merchant"])?, code, currency),
        },
        shop,
    };
    (!offer.shop.is_empty()).then_some((offer, region["gift"] == true))
}

/// None for what is not played on a PC.
fn platform(name: &str) -> Option<String> {
    let name = match name {
        "steam" => "Steam",
        "gog" => "GOG",
        "epic-store" => "Epic Games",
        // Nothing on Linux can run what such a key is for.
        "xbox-play-anywhere" | "microsoft-windows" if !cfg!(target_os = "linux") => "Microsoft",
        "uplay" | "ubisoft-connect" => "Ubisoft",
        "ea-app" | "origin" => "EA",
        "battle-net" | "battlenet" => "Battle.net",
        "rockstar" | "rockstar-games" => "Rockstar",
        _ => return None,
    };
    Some(name.into())
}

const REDIRECT: &str = "https://www.allkeyshop.com/redirection/offer/";

/// The links that stand in the page, by the number of the offer. It has them for the first ones only.
fn links(page: &str) -> HashMap<u64, String> {
    let mut links = HashMap::new();
    for rest in page.split(&format!("href=\"{REDIRECT}")).skip(1) {
        let Some((rest, _)) = rest.split_once('"') else { continue };
        let url = format!("{REDIRECT}{}", decode_entities(rest));
        let id = rest.split(['/', '?']).nth(1).and_then(|id| id.parse().ok());
        if let Some(id) = id.filter(|_| url.bytes().all(|b| b.is_ascii_graphic())) {
            links.entry(id).or_insert(url);
        }
    }
    links
}

/// The same link as the page makes for the offers further down.
fn link_to(offer: u64, merchant: &str, code: Option<&str>, currency: &str) -> String {
    let (currency, locale) = match currency {
        "USD" => ("usd", "en_US"),
        "GBP" => ("gbp", "en_GB"),
        _ => ("eur", "en"),
    };
    let code = code.map(|code| format!("&coupon={}", encode(code))).unwrap_or_default();
    format!("{REDIRECT}{currency}/{offer}?locale={locale}&merchant={}{code}", encode(merchant))
}

/// "Gog.com" and "GOG" are one shop, and so are "Humble" and "Humble Store".
pub fn same_shop(one: &str, other: &str) -> bool {
    let key = |name: &str| {
        let key = match_key(name);
        ["com", "store"].iter().find_map(|end| key.strip_suffix(end)).unwrap_or(&key).to_owned()
    };
    key(one) == key(other)
}

#[cfg(test)]
mod tests {
    use super::super::tests::eur;
    use super::*;
    use serde_json::json;

    fn offer(id: u64, shop: u64, price: f32, card: f32, more: Value) -> Value {
        let mut offer = json!({"id": id, "merchant": shop, "merchantName": format!("Shop {shop}"), "isOfficial": false,
            "allowPaypal": true, "allowCard": true, "edition": "1", "region": "2", "voucher_code": null,
            "price": price, "priceCard": card, "pricePaypal": card, "dispo": 1, "account": false,
            "activationPlatform": "steam"});
        more.as_object().unwrap().iter().for_each(|(key, value)| offer[key] = value.clone());
        offer
    }

    fn page(name: &str, offers: Value) -> String {
        let region =
            |name: &str, activation: Value, gift| json!({"region_name": name, "activation": activation, "gift": gift});
        let data = json!({
            "prices": offers,
            "editions": {"1": {"name": "Standard"}, "5": {"name": "Early Access"}, "8": {"name": "Deluxe"}},
            "merchants": {"1": {"rating": {"score": 4.43}, "activation": null}, "2": {"rating": {"score": 0}},
                "3": {"activation": {"country": "DE", "unsure": "PT"}}},
            "regions": {"2": region("GLOBAL", json!("*"), false), "9": region("EUROPE", json!("AT PT DE"), false),
                "7": region("EU ENGLISH ONLY", json!("PT AT"), false), "4": region("ROW", json!(null), false),
                "5": region("US", json!("US CA"), false), "25": region("GIFT", json!("*"), true),
                "412": region("ACCOUNT", json!("*"), false)},
        });
        let product = json!({"@type": "Product", "name": name, "offers": {"priceCurrency": "EUR"}});
        format!(
            "<script type=\"application/ld+json\">{{\"@type\":\"Thing\"}}</script>\
             <script type=\"application/ld+json\" id=a>{product}</script>\
             <a href=\"{REDIRECT}eur/1?locale=en&amp;merchant=1&#038;coupon=CAKE\">\
             <script>var gamePageTrans = {data}; var more = 1;</script>"
        )
    }

    fn read_page(offers: Value) -> Shops {
        parse(&page("Cake", offers), "PT", "EUR").unwrap()
    }

    #[test]
    fn the_best_price_is_a_key_that_works_here() {
        let shops = read_page(json!([
            offer(10, 1, 1.0, 1.0, json!({"account": true})),
            offer(11, 1, 1.1, 1.1, json!({"region": "412"})),
            offer(12, 1, 1.2, 1.2, json!({"region": "4"})),
            offer(13, 1, 1.3, 1.3, json!({"region": "5"})),
            offer(14, 1, 1.4, 1.4, json!({"dispo": 0})),
            offer(15, 3, 1.5, 1.5, json!({})),
            offer(16, 1, 1.6, 1.6, json!({"activationPlatform": "playstation-5"})),
            offer(17, 2, 2.0, 2.0, json!({"region": "25"})),
            offer(18, 2, 6.0, 7.5, json!({"region": "7"})),
            offer(19, 1, 6.5, 7.0, json!({"region": "9", "edition": 5})),
            offer(20, 1, 6.9, 7.2, json!({})),
            offer(21, 1, 9.0, 9.0, json!({"edition": "8"})),
            offer(22, 2, 8.0, 8.0, json!({"edition": "8"})),
        ]));
        let brief = |offers: &[Offer]| -> Vec<(String, u64, Works)> {
            offers.iter().map(|offer| (offer.shop.clone(), offer.price.cents, offer.works.clone())).collect()
        };
        assert_eq!(
            brief(&shops.keys),
            [("Shop 1".into(), 700, Works::Europe), ("Shop 2".into(), 750, Works::In("English only".into()))]
        );
        assert_eq!((shops.keys[0].score, shops.keys[1].score), (Some(4.43), None));
        assert_eq!(brief(&shops.gifts), [("Shop 2".into(), 200, Works::Everywhere)]);
        assert_eq!(brief(&shops.editions), [("Shop 2".into(), 800, Works::Everywhere)]);
        assert_eq!(shops.editions[0].edition.as_deref(), Some("Deluxe"));
    }

    #[test]
    fn the_price_holds_the_fees_and_the_code() {
        let shops = read_page(json!([
            offer(1, 1, 2.0, 3.0, json!({"voucher_code": "CAKE", "pricePaypal": 3.2})),
            offer(2, 2, 2.0, 3.5, json!({"pricePaypal": 3.1, "voucher_code": ""})),
        ]));
        let [first, second] = &shops.keys[..] else { panic!("{shops:?}") };
        assert_eq!((&first.price, first.by, first.code.as_deref()), (&eur(300), Some(By::Card), Some("CAKE")));
        assert_eq!((&second.price, second.by, &second.code), (&eur(310), Some(By::PayPal), &None));
        // As it stands in the page, or made the same way.
        assert_eq!(first.url, format!("{REDIRECT}eur/1?locale=en&merchant=1&coupon=CAKE"));
        assert_eq!(first.url, link_to(1, "1", Some("CAKE"), "EUR"));
        assert_eq!(second.url, format!("{REDIRECT}eur/2?locale=en&merchant=2"));
        let only = read_page(json!([offer(3, 1, 2.0, 2.0, json!({"allowPaypal": false}))]));
        assert_eq!(only.keys[0].by, Some(By::Card));
    }

    #[test]
    fn a_broken_page_has_no_prices() {
        let good = page("Cake", json!([offer(1, 1, 2.0, 2.0, json!({}))]));
        for broken in [
            good.replace("gamePageTrans", "pageOfTheGame"),
            good.replace("\"prices\"", "\"offers\""),
            good.replace("priceCard", "x").replace("pricePaypal", "y"),
            good.split_once("\"prices\"").unwrap().0.to_owned(),
            String::new(),
        ] {
            assert_eq!(parse(&broken, "PT", "EUR"), Err(CHANGED.into()));
        }
        assert_eq!(read_page(json!([])).keys, []);
        assert_eq!(
            read_page(json!([null, 7, offer(1, 9, 2.0, 0.0, json!({})), offer(2, 1, 2.0, 2.0, json!({}))])).keys.len(),
            1
        );
        assert!(product("<script type=\"application/ld+json\">{oops").is_none());
    }

    #[test]
    fn finds_the_page_of_this_game_only() {
        assert_eq!(slugs("DARK SOULS™ III"), ["dark-souls-3", "dark-souls-iii"]);
        assert_eq!(slugs("R.E.P.O."), ["r-e-p-o", "repo"]);
        assert_eq!(slugs("NieR:Automata™"), ["nier-automata", "nierautomata"]);
        assert_eq!(slugs("Baldur's Gate 3"), ["baldurs-gate-3"]);
        assert!(slugs("東方").is_empty() && slugs("../../x?y").iter().all(|slug| !slug.contains(['/', '?', '.'])));
        for (title, name, same) in [
            ("Marvel's Spider-Man 2", "Marvel’s Spider Man 2", true),
            ("The Last of Us™ Part I", "The Last of Us Part 1", true),
            ("R.E.P.O.", "REPO", true),
            ("Hades", "Hades 2", false),
            ("Cake", "Cake Deluxe Edition", false),
            ("Cake", "Cake: The Icing", false),
        ] {
            assert_eq!(name_key(title) == name_key(name), same, "{title}");
        }
        let product = product(&page("Tom &amp; Cake", json!([]))).unwrap();
        assert_eq!((product.name.as_str(), product.currency.as_str()), ("Tom & Cake", "EUR"));
    }

    #[test]
    fn one_shop_has_many_names() {
        assert!(same_shop("Gog.com", "GOG") && same_shop("Humble", "Humble Store"));
        assert!(same_shop("Greenmangaming", "GreenManGaming") && !same_shop("G2A", "K4G"));
    }
}
