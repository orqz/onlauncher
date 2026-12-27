//! What a price in dollars is about in the user's own money, at the daily rate of the European
//! Central Bank (<https://www.ecb.europa.eu/stats/eurofxref/>).
//!
//! Only to give an idea, and always with "about" in front: a card pays another rate, and the store
//! may ask another price here. Such an amount is never the lowest ever and never a reason to buy.
use super::*;

const SOURCE: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
const TWICE_A_DAY: Duration = Duration::from_secs(12 * 60 * 60);
/// Older than this, a rate says too little.
const TOO_OLD: i64 = 14;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    /// The day of the rates, such as "2026-12-24".
    pub day: String,
    /// How much of each currency one euro is.
    per_euro: BTreeMap<String, f64>,
}

impl Rates {
    /// None when a rate is missing. An amount already in that currency stays as it is.
    pub fn convert(&self, money: &Money, currency: &str) -> Option<Money> {
        if money.currency == currency {
            return Some(money.clone());
        }
        let rate = |code: &str| if code == "EUR" { Some(1.0) } else { self.per_euro.get(code).copied() };
        Money::from_units(money.cents as f64 / 100.0 / rate(&money.currency)? * rate(currency)?, currency)
    }

    /// What has to be said near amounts that were converted.
    pub fn note(&self) -> String {
        let date = read_date(&self.day).map(date_words).unwrap_or_default();
        format!("\"About\" is worked out with the European Central Bank's rate of {date}.")
    }

    fn is_recent(&self, today: Date) -> bool {
        read_date(&self.day).is_some_and(|day| today.number() - day.number() <= TOO_OLD)
    }
}

/// Blocking, at most twice a day.
pub fn rates() -> Result<Rates, String> {
    let load = || {
        let bytes = polite::fetch(SOURCE, JSON_LIMIT)?;
        let rates = parse(&String::from_utf8_lossy(&bytes));
        serde_json::to_vec(&rates).map_err(|error| error.to_string())
    };
    let known = |value: &Value| value["per_euro"]["USD"].is_number();
    let raw = cached("rates.json", TWICE_A_DAY, load, known)?;
    let rates: Rates = serde_json::from_value(raw).unwrap_or_default();
    rates.is_recent(Date::today()).then_some(rates).ok_or_else(|| "There is no recent exchange rate.".into())
}

/// Fills in [`Deal::about`] for prices in another currency.
pub(super) fn fill(deals: &mut [Deal], currency: &str, rates: &Rates) {
    for deal in deals.iter_mut().filter(|deal| deal.currency != currency) {
        deal.about = rates.convert(&deal.now(), currency);
    }
}

/// Real prices first, cheapest on top. Converted ones have an order of their own below, however low
/// they look, and those that cannot be converted come last.
pub(super) fn sort(deals: &mut [Deal], currency: &str) {
    deals.sort_by_key(|deal| match &deal.about {
        _ if deal.currency == currency => (0, deal.now().cents),
        Some(about) => (1, about.cents),
        None => (2, deal.now().cents),
    });
}

/// Reads `<Cube time='2026-12-24'>` and `<Cube currency='USD' rate='1.0695'/>`.
fn parse(xml: &str) -> Rates {
    let mut rates = Rates::default();
    for tag in xml.split('<').filter(|tag| tag.starts_with("Cube ")) {
        let attribute = |name: &str| {
            let (_, rest) = tag.split_once(&format!(" {name}="))?;
            let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            rest[1..].split(quote).next()
        };
        if let Some(day) = attribute("time") {
            rates.day = day.into();
        }
        let rate = attribute("rate").and_then(|rate| rate.parse().ok()).filter(|rate| (1e-6..1e9).contains(rate));
        if let (Some(code), Some(rate)) = (attribute("currency").filter(|code| is_currency(code)), rate) {
            rates.per_euro.insert(code.into(), rate);
        }
    }
    rates
}

fn read_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let year = parts.next()?.parse().ok().filter(|year| (1970..3000).contains(year))?;
    let month = parts.next()?.parse().ok().filter(|month| (1..=12).contains(month))?;
    let day = parts.next()?.parse().ok().filter(|day| (1..=31).contains(day))?;
    parts.next().is_none().then_some(Date { year, month, day })
}

/// Unix seconds of "2026-12-27T16:00:00.000Z" or "2026-12-27 16:00:00", both read as UTC.
pub(super) fn read_time(text: &str) -> Option<u64> {
    let (date, time) = text.split_once(['T', ' '])?;
    let mut parts = time.get(..8)?.split(':').map(|part| part.parse::<i64>().ok().filter(|n| (0..=60).contains(n)));
    let mut next = || parts.next().flatten();
    let seconds = next()? * 3600 + next()? * 60 + next()?;
    u64::try_from(read_date(date)?.number() * 24 * 60 * 60 + seconds).ok()
}

#[cfg(test)]
pub mod tests {
    use super::super::tests::eur;
    use super::*;

    pub const XML: &str = "<Cube><Cube time='2026-12-24'><Cube currency='USD' rate='1.0695'/>\
        <Cube currency=\"GBP\" rate=\"0.83718\"/><Cube currency='X' rate='1'/><Cube currency='JPY' rate='oops'/></Cube>";

    #[test]
    fn converts_through_the_euro() {
        let rates = parse(XML);
        let usd = |cents| Money::new(cents, "USD");
        assert_eq!(rates.convert(&usd(624), "EUR"), Some(eur(583)));
        assert_eq!(rates.convert(&usd(1000), "GBP"), Some(Money::new(783, "GBP")));
        assert_eq!(rates.convert(&usd(1000), "JPY"), None);
        assert_eq!(rates.convert(&eur(7), "EUR"), Some(eur(7)));
        assert!(rates.note().contains("European Central Bank's rate of 24 December"));
        let on = |month, day| Date { year: 2026, month, day };
        assert!(rates.is_recent(on(12, 31)) && !Rates::default().is_recent(on(12, 31)));
        assert!(!rates.is_recent(Date { year: 2027, month: 2, day: 1 }));
    }

    #[test]
    fn real_prices_come_before_converted_ones() {
        let deal = |price, currency: &str| Deal { price, currency: currency.into(), ..Deal::default() };
        let mut deals = [deal(1.0, "JPY"), deal(6.24, "USD"), deal(2.0, "USD"), deal(5.85, "EUR"), deal(4.0, "EUR")];
        fill(&mut deals, "EUR", &parse(XML));
        sort(&mut deals, "EUR");
        assert_eq!(deals.each_ref().map(|deal| deal.price), [4.0, 5.85, 2.0, 6.24, 1.0]);
        assert!(deals[0].about.is_none() && deals[4].about.is_none());
    }

    #[test]
    fn reads_moments() {
        assert_eq!(read_time("2026-12-27T16:00:00.000Z"), Some(1_798_387_200));
        assert_eq!(read_time("2026-12-27 16:00:00"), Some(1_798_387_200));
        for nonsense in ["", "N/A", "2026-13-27 16:00:00", "2026-12-27 1é:00:00", "2026-12-27", "-1-1-1T00:00:00"] {
            assert_eq!(read_time(nonsense), None, "{nonsense}");
        }
    }
}
