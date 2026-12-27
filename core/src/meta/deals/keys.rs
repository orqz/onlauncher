//! The best price on key sites from GG.deals (<https://gg.deals/api/prices/>), with the user's own
//! free key. It does not say which shop has it, so it never counts as the best price.
use super::*;

const API: &str = "https://api.gg.deals/v1/prices/by-steam-app-id/";

pub const KEY_SITES_NOTE: &str = "Keys here come from resellers. A key may only work in some regions, fees may come \
                                  on top, and the shop decides about refunds.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeySites {
    /// The best price on any of them. Neither the shop nor the region or fees are known.
    pub best: Option<Money>,
    /// The page of the game on GG.deals, which says where that price is.
    pub page: Option<String>,
    pub seen: Option<u64>,
    /// One sentence when there is a key for GG.deals and still no answer.
    pub problem: Option<String>,
}

impl KeySites {
    /// "Key sites from €4.10, says GG.deals"
    pub fn words(&self) -> Option<String> {
        self.best.as_ref().map(|price| format!("Key sites from {price}, says GG.deals"))
    }
}

pub fn ready(config: &Config) -> bool {
    key(config).is_some()
}

fn key(config: &Config) -> Option<&str> {
    let key = config.gg_deals_key.as_ref().map(|key| key.reveal().trim())?;
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))).then_some(key)
}

/// Asks GG.deals whether it knows the key. Blocking.
pub fn check(config: &Config) -> Check {
    match key(config) {
        Some(key) => match ask_for(220, key, "us") {
            Ok(_) => Check::Works,
            Err(Trouble::Key) => Check::Refused(BAD_KEY.into()),
            Err(Trouble::Other(words)) => Check::Unsure(words),
        },
        None => Check::Refused(BAD_KEY.into()),
    }
}

const BAD_KEY: &str = "GG.deals does not know this key.";

enum Trouble {
    Key,
    Other(String),
}

impl Trouble {
    fn words(self) -> String {
        match self {
            Trouble::Key => BAD_KEY.into(),
            Trouble::Other(words) => words,
        }
    }
}

fn ask_for(id: u32, key: &str, region: &str) -> Result<Vec<u8>, Trouble> {
    // The service wants its key in the address. Errors never repeat that.
    let bytes = polite::fetch(&format!("{API}?ids={id}&key={key}&region={region}"), JSON_LIMIT);
    judge(bytes.map(|bytes| serde_json::from_slice(&bytes).map(|raw: Value| (raw, bytes)).ok()))
}

/// The service says no with a proper answer, or with an error page.
fn judge(answer: Result<Option<(Value, Vec<u8>)>, String>) -> Result<Vec<u8>, Trouble> {
    let odd = || Trouble::Other("GG.deals gave an answer that onlauncher does not understand.".into());
    match answer {
        Ok(Some((raw, bytes))) if raw["success"] == true => Ok(bytes),
        Ok(Some((raw, _))) if raw["success"] == false => Err(Trouble::Key),
        Ok(_) => Err(odd()),
        Err(_) => {
            Err(Trouble::Other("GG.deals does not answer. Its key may be wrong, or it has trouble right now.".into()))
        }
    }
}

/// None when the user hides key sites or has no key for GG.deals. Blocking.
pub(super) fn key_sites(appid: Option<u32>, country: &str, config: &Config) -> Option<KeySites> {
    if config.hide_key_sites {
        return None;
    }
    let (id, key, region) = (appid?, key(config)?, region(country)?);
    let name = format!("gg-{id}-{region}.json");
    let load = || ask_for(id, key, region).map_err(Trouble::words);
    Some(match cached(&name, HOUR, load, |v| v["success"] == true) {
        Ok(raw) => {
            let (best, page) = parse(&raw["data"][id.to_string()]);
            KeySites { best, page, seen: saved_at(&name), problem: None }
        }
        Err(problem) => KeySites { problem: Some(problem), ..KeySites::default() },
    })
}

fn parse(game: &Value) -> (Option<Money>, Option<String>) {
    let prices = &game["prices"];
    let price = number(&prices["currentKeyshops"]).zip(prices["currency"].as_str());
    let price =
        price.and_then(|(amount, currency)| Money::from_units(amount, currency)).filter(|price| price.cents > 0);
    let page = game["url"]
        .as_str()
        .filter(|url| url.starts_with("https://gg.deals/") && url.bytes().all(|b| b.is_ascii_graphic()));
    (price, page.map(Into::into))
}

/// The part of the world GG.deals gives prices for. None where it has none.
fn region(country: &str) -> Option<&'static str> {
    const REGIONS: &[&str] =
        &["au", "be", "br", "ca", "ch", "de", "dk", "es", "fi", "fr", "gb", "ie", "it", "nl", "no", "pl", "se", "us"];
    // The euro area without a list of its own.
    const EURO: &[&str] = &["AT", "BG", "CY", "EE", "GR", "HR", "LT", "LU", "LV", "MT", "PT", "SI", "SK"];
    let own = REGIONS.iter().find(|region| region.eq_ignore_ascii_case(country)).copied();
    own.or_else(|| EURO.contains(&country).then_some("eu"))
}

/// Official key sellers whose prices no open source has, to search for a game.
pub(super) fn official_searches(title: &str) -> Vec<Link> {
    vec![Link { name: "Humble Store", url: format!("https://www.humblebundle.com/store?search={}", encode(title)) }]
}

/// Where the bundles of today are.
pub fn bundle_pages() -> Vec<Link> {
    let page = |name, url: &str| Link { name, url: url.into() };
    vec![
        page("Humble Bundle", "https://www.humblebundle.com/bundles"),
        page("Fanatical", "https://www.fanatical.com/en/bundle"),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::tests::eur;
    use super::*;
    use serde_json::json;

    #[test]
    fn key_sites_can_be_hidden_and_need_a_key() {
        let mut config = Config::default();
        assert_eq!(key_sites(Some(7), "PT", &config), None);
        config.gg_deals_key = Some(Secret::new("abc"));
        config.hide_key_sites = true;
        assert_eq!(key_sites(Some(7), "PT", &config), None);
        for (text, good) in [("abc_1-2", true), ("", false), ("a&region=us", false)] {
            config.gg_deals_key = Some(Secret::new(text));
            assert_eq!(ready(&config), good);
        }
    }

    /// Written after the published description. No key was at hand to compare it to a real answer.
    #[test]
    fn reads_the_best_price() {
        let game = json!({"title": "Cake", "url": "https://gg.deals/game/cake/", "prices": {"currentRetail": "9.99",
            "currentKeyshops": "4.10", "historicalKeyshops": "3.00", "currency": "EUR"}});
        let (best, page) = parse(&game);
        let found = KeySites { best, page, ..KeySites::default() };
        assert_eq!(found.words().as_deref(), Some("Key sites from €4.10, says GG.deals"));
        assert_eq!((found.best, found.page.is_some()), (Some(eur(410)), true));
        assert_eq!(parse(&json!(null)), (None, None));
        assert_eq!(
            parse(&json!({"url": "https://gg.deals.example/", "prices": {"currentKeyshops": null}})),
            (None, None)
        );
    }

    #[test]
    fn a_strange_answer_is_said_in_plain_words() {
        let words = |answer| judge(answer).map_err(Trouble::words).unwrap_err();
        assert_eq!(words(Ok(Some((json!({"success": false}), vec![])))), BAD_KEY);
        for odd in [Ok(None), Ok(Some((json!([1]), vec![]))), Err("https://secret".into())] {
            assert!(words(odd).starts_with("GG.deals "));
        }
        assert!(judge(Ok(Some((json!({"success": true}), vec![7])))).is_ok());
    }

    #[test]
    fn knows_where_it_has_prices() {
        assert_eq!(
            (region("PT"), region("NL"), region("GB"), region("JP")),
            (Some("eu"), Some("nl"), Some("gb"), None)
        );
    }
}
