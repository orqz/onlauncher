//! Announcements and patch notes, as their makers post them on Steam:
//! <https://partner.steamgames.com/doc/webapi/ISteamNews>
use super::*;

const AGE: Duration = Duration::from_secs(3 * 60 * 60);
const MOST: usize = 20;
/// Far longer than anybody reads.
const MOST_LINES: usize = 400;
const MOST_LETTERS: usize = 40_000;

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub title: String,
    /// Unix seconds.
    pub when: u64,
    /// The makers marked it as patch notes.
    pub patch: bool,
    pub lines: Vec<Line>,
    /// Address of its first picture, for [`news_pictures`].
    pub picture: Option<String>,
    /// The same on the web.
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Heading(String),
    Text(String),
    /// One point of a list.
    Item(String),
}

/// Newest first. Blocking.
pub fn news(game: &Game) -> Result<Vec<News>, String> {
    let appid = sure_appid(game)?;
    let url = format!(
        "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={appid}&count={MOST}&feeds=steam_community_announcements"
    );
    let answer = cached_json(&format!("news-{appid}.json"), AGE, &url, |a| a["appnews"]["newsitems"].is_array())?;
    Ok(parse(appid, &answer))
}

/// One answer per post. Blocking.
pub fn news_pictures(news: &[News]) -> Vec<Option<PathBuf>> {
    download_all(&news.iter().map(|post| post.picture.iter().cloned().collect()).collect::<Vec<_>>())
}

fn parse(appid: u32, answer: &Value) -> Vec<News> {
    let posts = list(&answer["appnews"]["newsitems"]).iter();
    let mut news: Vec<_> = posts
        .filter_map(|post| {
            let id = post["gid"].as_str().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))?;
            let title = Some(text(&post["title"])).filter(|title| !title.is_empty())?;
            let (lines, picture) = read(post["contents"].as_str().unwrap_or_default());
            Some(News {
                title,
                when: number(&post["date"]).filter(|when| *when >= 0.0)? as u64,
                patch: list(&post["tags"]).iter().any(|tag| tag == "patchnotes"),
                lines,
                picture,
                url: format!("{STEAM}/news/app/{appid}/view/{id}"),
            })
        })
        .collect();
    news.sort_by_key(|post| std::cmp::Reverse(post.when));
    news
}

/// Turns Steam's own markup, and the HTML of older posts, into plain lines and a picture.
fn read(markup: &str) -> (Vec<Line>, Option<String>) {
    let mut page = Page::default();
    let mut rest = markup;
    while let Some(at) = rest.find(['[', '<', '\n']) {
        page.write(&rest[..at]);
        rest = &rest[at..];
        let close = match rest.as_bytes()[0] {
            b'[' => ']',
            b'<' => '>',
            _ => {
                page.end_line();
                rest = &rest[1..];
                continue;
            }
        };
        let tag = rest.find(close).map(|end| &rest[1..end]).filter(|tag| page.tag(tag));
        // Anything else in brackets is part of the text.
        let length = tag.map_or(1, |tag| tag.len() + 2);
        if tag.is_none() {
            page.write(&rest[..1]);
        }
        rest = &rest[length..];
        if page.lines.len() >= MOST_LINES || page.letters > MOST_LETTERS {
            break;
        }
    }
    page.write(rest);
    page.end_line();
    page.lines.truncate(MOST_LINES);
    (page.lines, page.picture)
}

#[derive(Default)]
struct Page {
    lines: Vec<Line>,
    letters: usize,
    current: String,
    heading: bool,
    item: bool,
    bold: bool,
    /// Something in the current line is not bold.
    plain: bool,
    /// Inside something that is not text, until this tag closes.
    skip: Option<String>,
    picture: Option<String>,
}

impl Page {
    fn write(&mut self, text: &str) {
        if self.skip.as_deref() == Some("img") {
            self.see(text);
        }
        if self.skip.is_none() {
            self.letters += text.len();
            self.plain |= !self.bold && !text.trim().is_empty();
            self.current.push_str(text);
        }
    }

    /// Remembers the first picture that lies on Steam's own servers.
    fn see(&mut self, address: &str) {
        let address = address.trim().trim_matches(['"', '\'']);
        let address = address.replace("{STEAM_CLAN_IMAGE}", "https://clan.akamai.steamstatic.com/images");
        let host = address.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or_default();
        let plain = address.chars().all(|c| c.is_ascii_graphic());
        if self.picture.is_none() && plain && (host.ends_with(".steamstatic.com") || host == "steamstatic.com") {
            self.picture = Some(address);
        }
    }

    fn end_line(&mut self) {
        let line = decode_entities(&std::mem::take(&mut self.current));
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        // Many write headings as a short bold line.
        let bold = !std::mem::take(&mut self.plain) && line.chars().count() < 80;
        if line.is_empty() {
            return;
        }
        self.lines.push(if self.heading || bold && !self.item {
            Line::Heading(line)
        } else if self.item {
            Line::Item(line)
        } else {
            Line::Text(line)
        });
    }

    /// False if this is no tag after all.
    fn tag(&mut self, tag: &str) -> bool {
        let closes = tag.starts_with('/');
        let tag = tag.trim_start_matches('/').trim();
        let end = tag.find(|c: char| !c.is_ascii_alphanumeric() && c != '*').unwrap_or(tag.len());
        let (name, more) = (tag[..end].to_ascii_lowercase(), &tag[end..]);
        if let Some(open) = &self.skip {
            if closes && *open == name {
                self.skip = None;
            }
            return true;
        }
        match name.as_str() {
            "p" | "br" | "div" | "quote" | "code" | "noparse" | "table" | "tr" | "hr" | "ul" | "ol" | "list"
            | "olist" => {
                self.end_line();
                if matches!(name.as_str(), "ul" | "ol" | "list" | "olist") {
                    self.item = false;
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" => {
                self.end_line();
                self.heading = !closes;
            }
            "*" | "li" => {
                self.end_line();
                self.item = !closes;
            }
            "b" | "strong" => self.bold = !closes,
            "td" | "th" => self.current.push(' '),
            "img" => {
                if let Some((_, address)) = more.split_once("src=") {
                    self.see(address.split_whitespace().next().unwrap_or_default());
                }
                // Newer posts keep the address inside the tag, older ones after it. HTML has no closing tag.
                let html = more.contains("src=") && !more.contains("STEAM_CLAN");
                self.skip = (!closes && !html).then(|| "img".into());
            }
            "video" | "previewyoutube" | "script" | "style" => self.skip = (!closes).then_some(name),
            "url" | "a" | "i" | "em" | "u" | "strike" | "s" | "spoiler" | "span" | "font" | "dynamiclink"
            | "carousel" | "expand" | "c" | "center" | "small" => {}
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(text: &str) -> Line {
        Line::Heading(text.into())
    }

    fn item(text: &str) -> Line {
        Line::Item(text.into())
    }

    fn line(text: &str) -> Line {
        Line::Text(text.into())
    }

    #[test]
    fn reads_todays_markup() {
        let post = r#"[p][img src="{STEAM_CLAN_IMAGE}/4/a.png"][/img][/p][h2][b]News[/b][/h2][p]Hi [b]all[/b], see [url="https://x.example"]this[/url] &amp; that[/p][p][b]Bugs[/b][/p][list][*][p]Fixed [i]one[/i][/p][/*][*][p][b]Two[/b][/p][/*][/list][p]Bye [1] [/p]"#;
        let (lines, picture) = read(post);
        assert_eq!(
            lines,
            [
                heading("News"),
                line("Hi all, see this & that"),
                heading("Bugs"),
                item("Fixed one"),
                item("Two"),
                line("Bye [1]")
            ]
        );
        assert_eq!(picture.as_deref(), Some("https://clan.akamai.steamstatic.com/images/4/a.png"));
    }

    #[test]
    fn reads_older_markup() {
        let post = "[h1]Update[/h1]\n[img]{STEAM_CLAN_IMAGE}/4/b.jpg[/img]\n[list]\n[*]One\n[*]Two\n[/list]\nDone";
        let (lines, picture) = read(post);
        assert_eq!(lines, [heading("Update"), item("One"), item("Two"), line("Done")]);
        assert!(picture.unwrap().ends_with("/4/b.jpg"));
        let (lines, picture) = read("<p>Old<br>news</p><img src=\"https://evil.example/a.png\"><b>x</b> y");
        assert_eq!(lines, [line("Old"), line("news"), line("x y")]);
        assert_eq!(picture, None);
    }

    #[test]
    fn broken_markup_is_only_text() {
        for post in ["[", "[p", "[img]", "é[/", "<", "[[[]]]", "[video][/img]", "[*]é", "a]b>c"] {
            read(post);
        }
        assert_eq!(read("5 < 6 [maybe]").0, [line("5 < 6 [maybe]")]);
        assert!(read(&"[p]a[/p]".repeat(10_000)).0.len() <= MOST_LINES);
    }

    #[test]
    fn lists_only_whole_posts() {
        let post = |gid: &str, date: i64, tags: &[&str]| serde_json::json!({ "gid": gid, "title": "Patch", "date": date, "contents": "a", "tags": tags });
        let answer = serde_json::json!({
            "appnews": { "newsitems": [post("1", 5, &[]), post("2", 9, &["patchnotes"]), post("../3", 7, &[]), {}] }
        });
        let news = parse(10, &answer);
        assert_eq!(news.iter().map(|post| (post.when, post.patch)).collect::<Vec<_>>(), [(9, true), (5, false)]);
        assert_eq!(news[0].url, "https://store.steampowered.com/news/app/10/view/2");
        assert!(parse(10, &Value::Null).is_empty());
    }
}
