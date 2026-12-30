//! Translations that may be passed on freely and can be fetched from
//! eBible.org. Taken over from Logosia, where every address was checked.

use crate::Translation;

/// One translation of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    /// BCP 47.
    pub language: &'static str,
    /// What eBible.org calls it.
    pub slug: &'static str,
    pub year: Option<i32>,
    pub license: Option<&'static str>,
}

const PUBLIC_DOMAIN: Option<&str> = Some("Public Domain");
const CC_BY_SA: Option<&str> = Some("CC BY-SA 4.0");

const fn entry(
    id: &'static str,
    name: &'static str,
    language: &'static str,
    slug: &'static str,
    year: Option<i32>,
    license: Option<&'static str>,
) -> Entry {
    Entry {
        id,
        name,
        language,
        slug,
        year,
        license,
    }
}

/// The list, by language.
#[rustfmt::skip]
pub const ENTRIES: &[Entry] = &[
    entry("KJV", "King James Version (1769)", "en", "eng-kjv", Some(1769), PUBLIC_DOMAIN),
    entry("WEB", "World English Bible", "en", "eng-web", Some(2000), PUBLIC_DOMAIN),
    entry("ASV", "American Standard Version (1901)", "en", "eng-asv", Some(1901), PUBLIC_DOMAIN),
    entry("YLT", "Young's Literal Translation", "en", "engylt", Some(1898), PUBLIC_DOMAIN),
    entry("LUT1912", "Lutherbibel 1912", "de", "deu1912", Some(1912), PUBLIC_DOMAIN),
    entry("SCH1951", "Schlachter-Bibel 1951", "de", "deu1951", Some(1951), PUBLIC_DOMAIN),
    entry("ELB", "Unrevidierte Elberfelder", "de", "deuelo", Some(1905), PUBLIC_DOMAIN),
    entry("LSG", "Louis Segond 1910", "fr", "fraLSG", Some(1910), PUBLIC_DOMAIN),
    entry("FOB", "La Sainte Bible (Ostervald)", "fr", "fra_fob", None, PUBLIC_DOMAIN),
    entry("RV1909", "Reina-Valera 1909", "es", "spaRV1909", Some(1909), PUBLIC_DOMAIN),
    entry("SBLM", "Santa Biblia libre para el mundo", "es", "spablm", None, PUBLIC_DOMAIN),
    entry("BLIVRE", "Bíblia Livre", "pt", "porbr2018", Some(2018), Some("Creative Commons")),
    entry("DIO1885", "Diodati Bibbia 1885", "it", "ita1885", Some(1885), PUBLIC_DOMAIN),
    entry("RIV1927", "Riveduta Bibbia 1927", "it", "ita1927", Some(1927), PUBLIC_DOMAIN),
    entry("SYN", "Синодальный перевод", "ru", "russyn", Some(1876), PUBLIC_DOMAIN),
    entry("KUL", "Біблія (Куліш, 1905)", "uk", "ukr1871", Some(1905), PUBLIC_DOMAIN),
    entry("UBG", "Uwspółcześniona Biblia Gdańska", "pl", "polubg", Some(2017), PUBLIC_DOMAIN),
    entry("BKR1613", "Bible Kralická 1613", "cs", "ces1613", Some(1613), PUBLIC_DOMAIN),
    entry("COR1924", "Biblia Cornilescu 1924 (chirilică)", "ro", "ron1924", Some(1924), PUBLIC_DOMAIN),
    entry("DAN1931", "Hellig Bibel 1931", "da", "dan1931", Some(1931), PUBLIC_DOMAIN),
    entry("AVD", "الكتاب المقدس (فان دايك)", "ar", "arb-vd", Some(1865), PUBLIC_DOMAIN),
    entry("HEB", "תנ״ך עברי מודרני", "he", "heb", None, PUBLIC_DOMAIN),
    entry("YTC", "Yorumsuz Türkçe Çeviri", "tr", "turytc", None, PUBLIC_DOMAIN),
    entry("CUVS", "新标点和合本 (简体)", "zh-Hans", "cmn-cu89s", Some(1919), PUBLIC_DOMAIN),
    entry("CUVT", "新標點和合本 (繁體)", "zh-Hant", "cmn-cu89t", Some(1919), PUBLIC_DOMAIN),
    entry("KOR", "한국어 성경", "ko", "kor", None, PUBLIC_DOMAIN),
    entry("JPN", "フリーダム・バイブル", "ja", "jpnm", None, PUBLIC_DOMAIN),
    entry("IRVHIN", "Indian Revised Version (हिंदी)", "hi", "hin2017", Some(2019), CC_BY_SA),
    entry("AYT", "Alkitab Yang Terbuka", "id", "indayt", None, CC_BY_SA),
    entry("VIE1934", "Kinh Thánh 1934", "vi", "vie1934", Some(1934), PUBLIC_DOMAIN),
    entry("SWULB", "Biblia Takatifu (Swahili)", "sw", "swhulb", None, CC_BY_SA),
    entry("TGLULB", "Banal na Bibliya (Tagalog)", "tl", "tglulb", None, CC_BY_SA),
];

impl Entry {
    /// Where the text is, as USFM files in a zip archive.
    pub fn address(&self) -> String {
        format!("https://ebible.org/Scriptures/{}_usfm.zip", self.slug)
    }

    pub fn translation(&self) -> Translation {
        Translation {
            id: self.id.to_string(),
            name: self.name.to_string(),
            abbreviation: self.id.to_string(),
            language: self.language.to_string(),
            license: self.license.map(str::to_string),
            year: self.year,
        }
    }

    /// The entry an archive from eBible.org belongs to, by its file name.
    pub fn of_file(file_name: &str) -> Option<&'static Entry> {
        let slug = file_name.strip_suffix("_usfm.zip")?;
        ENTRIES.iter().find(|entry| entry.slug == slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn nothing_is_listed_twice_and_everything_may_be_passed_on() {
        let ids: HashSet<_> = ENTRIES.iter().map(|entry| entry.id).collect();
        let slugs: HashSet<_> = ENTRIES.iter().map(|entry| entry.slug).collect();
        assert_eq!(ids.len(), ENTRIES.len());
        assert_eq!(slugs.len(), ENTRIES.len());
        assert!(ENTRIES.iter().all(|entry| entry.license.is_some()));
    }

    #[test]
    fn a_downloaded_archive_is_recognised() {
        let entry = Entry::of_file("deu1912_usfm.zip").unwrap();
        assert_eq!(entry.id, "LUT1912");
        assert!(entry.address().ends_with("/deu1912_usfm.zip"));
        assert!(Entry::of_file("else.zip").is_none());
    }
}
