//! The country prices are for, and how they are written.
//!
//! Steam answers for the country in its `cc` parameter, in the currency it charges there. The store API has no official
//! documentation; the currencies are at <https://partner.steamgames.com/doc/store/pricing/currencies>.
use super::*;

/// Two-letter code of the country to show prices for: the one in the settings,
/// else the system's. The network is never asked.
pub fn price_country(config: &Config) -> String {
    let chosen = config.country.as_deref().and_then(country_code);
    chosen.or_else(system_country).unwrap_or_else(|| "US".into())
}

/// An amount as people write it, e.g. "€9.75", "8.09 zł" or "¥1,400".
/// The interface is in English, so digits are grouped the English way.
pub fn money(amount: f32, currency: &str) -> String {
    if amount < 0.005 {
        return "Free".into();
    }
    let (before, after, whole) = match currency {
        "USD" => ("$", "", false),
        "EUR" => ("€", "", false),
        "GBP" => ("£", "", false),
        "AUD" => ("A$", "", false),
        "BRL" => ("R$", "", false),
        "CAD" => ("CA$", "", false),
        "HKD" => ("HK$", "", false),
        "ILS" => ("₪", "", false),
        "MXN" => ("MX$", "", false),
        "NOK" => ("", " kr", false),
        "NZD" => ("NZ$", "", false),
        "PHP" => ("₱", "", false),
        "PLN" => ("", " zł", false),
        "RUB" => ("", " ₽", false),
        "SGD" => ("S$", "", false),
        "THB" => ("฿", "", false),
        "CNY" => ("CN¥", "", false),
        // Steam charges these in whole units only.
        "CLP" => ("CLP$", "", true),
        "COP" => ("COL$", "", true),
        "CRC" => ("₡", "", true),
        "IDR" => ("Rp ", "", true),
        "INR" => ("₹", "", true),
        "JPY" => ("¥", "", true),
        "KRW" => ("₩", "", true),
        "KZT" => ("", " ₸", true),
        "TWD" => ("NT$", "", true),
        "UAH" => ("", " ₴", true),
        "UYU" => ("$U ", "", true),
        "VND" => ("", " ₫", true),
        _ => return format!("{currency} {}", grouped(amount, false)),
    };
    format!("{before}{}{after}", grouped(amount, whole))
}

fn grouped(amount: f32, whole: bool) -> String {
    let digits = format!("{amount:.2}");
    let (units, cents) = digits.split_once('.').unwrap_or((&digits, "00"));
    let mut out = String::new();
    for (index, digit) in units.chars().enumerate() {
        if index > 0 && (units.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    // Better an unusual price than a wrong one.
    if !whole || cents != "00" {
        out.push('.');
        out.push_str(cents);
    }
    out
}

fn country_code(value: &str) -> Option<String> {
    let value = value.trim();
    let valid = value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic());
    valid.then(|| value.to_ascii_uppercase())
}

/// The region chosen in the Windows settings.
#[cfg(windows)]
fn system_country() -> Option<String> {
    let read = |path: &str, name: &str| {
        let key = windows_registry::CURRENT_USER.open(path).ok()?;
        key.get_string(name).ok()
    };
    read(r"Control Panel\International\Geo", "Name")
        .and_then(|name| country_code(&name))
        .or_else(|| read(r"Control Panel\International", "LocaleName").and_then(|l| locale_country(&l)))
}

/// The time zone comes first: many people outside the United States run their
/// system in American English, but a clock is set to where one lives.
#[cfg(not(windows))]
fn system_country() -> Option<String> {
    let table = fs::read_to_string("/usr/share/zoneinfo/zone.tab").unwrap_or_default();
    let link = fs::read_link("/etc/localtime").ok();
    let zones = [
        std::env::var("TZ").ok(),
        link.map(|path| path.to_string_lossy().into_owned()),
        fs::read_to_string("/etc/timezone").ok(),
    ];
    let mut zones = zones.into_iter().flatten();
    zones.find_map(|zone| zone_country(&zone, &table)).or_else(|| {
        let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        // The first one set is the one in force.
        let locale = ["LC_ALL", "LC_MONETARY", "LANG"].into_iter().find_map(set)?;
        locale_country(&locale)
    })
}

/// Looks up a zone such as "Europe/Lisbon", or a path ending in one, in the
/// system's `zone.tab`.
#[cfg_attr(windows, allow(dead_code))]
fn zone_country(zone: &str, table: &str) -> Option<String> {
    let zone = zone.trim().trim_start_matches(':');
    let zone = zone.split_once("zoneinfo/").map_or(zone, |(_, name)| name);
    table.lines().filter(|line| !line.starts_with('#')).find_map(|line| {
        let mut columns = line.split('\t');
        let country = columns.next()?;
        (columns.nth(1)? == zone).then(|| country_code(country))?
    })
}

/// Reads "pt_BR.UTF-8" as well as "zh-Hans-CN".
fn locale_country(locale: &str) -> Option<String> {
    let name = locale.split(['.', '@']).next()?;
    name.split(['_', '-']).skip(1).find_map(country_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_money_the_way_each_currency_does() {
        for (amount, currency, expected) in [
            (0.0, "EUR", "Free"),
            (9.75, "EUR", "€9.75"),
            (10.0, "EUR", "€10.00"),
            (1234.5, "USD", "$1,234.50"),
            (8.09, "PLN", "8.09 zł"),
            (1400.0, "JPY", "¥1,400"),
            (500_000.0, "VND", "500,000 ₫"),
            (1_250_000.0, "IDR", "Rp 1,250,000"),
            (99.5, "INR", "₹99.50"),
            (19.9, "CHF", "CHF 19.90"),
        ] {
            assert_eq!(money(amount, currency), expected);
        }
    }

    #[test]
    fn finds_the_country_of_a_time_zone() {
        let table = "# comment\tx\tEurope/Lisbon\nPT\t+3843-00908\tEurope/Lisbon\tPortugal (mainland)\n\
            JP\t+353916+1394441\tAsia/Tokyo\nbroken";
        for zone in ["Europe/Lisbon", ":Europe/Lisbon", "/usr/share/zoneinfo/Europe/Lisbon", "Europe/Lisbon\n"] {
            assert_eq!(zone_country(zone, table).as_deref(), Some("PT"));
        }
        assert_eq!(zone_country("Asia/Tokyo", table).as_deref(), Some("JP"));
        assert_eq!(zone_country("UTC", table), None);
        assert_eq!(zone_country("", table), None);
        assert_eq!(zone_country("Europe/Lisbon", ""), None);
    }

    #[test]
    fn finds_the_country_of_a_locale() {
        assert_eq!(locale_country("pt_BR.UTF-8").as_deref(), Some("BR"));
        assert_eq!(locale_country("de_AT@euro").as_deref(), Some("AT"));
        assert_eq!(locale_country("zh-Hans-CN").as_deref(), Some("CN"));
        assert_eq!(locale_country("C.UTF-8"), None);
        assert_eq!(locale_country("en"), None);
    }

    #[test]
    fn the_setting_wins_when_it_makes_sense() {
        let mut config = Config { country: Some(" no ".into()), ..Config::default() };
        assert_eq!(price_country(&config), "NO");
        config.country = Some("n&".into());
        assert!(country_code(&price_country(&config)).is_some());
    }
}
