pub mod case;
pub mod error;
pub mod format;
pub mod index;
pub mod regex_tr;

pub use case::{
    cmp_tr, equals_ignore_case_tr, fold_for_search_tr, normalize_nfc, to_lowercase_tr,
    to_titlecase_tr, to_uppercase_tr, turkish_case_equivalents,
};
pub use error::LocaleError;
pub use format::{
    format_date_tr, format_datetime_tr, format_number_tr, parse_date_tr, parse_number_tr,
    to_roman, utf8_csv_with_bom,
};
pub use index::{FolderIndex, FolderSearchHit, IndexStats};
pub use regex_tr::{compile_search_regex, find_all_matches, SearchOptions, TextMatch};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;

    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    use super::*;

    #[test]
    fn turkish_case_mapping_and_nfc() {
        assert_eq!(to_lowercase_tr("İSTANBUL IŞIK ÇĞÖŞÜ"), "istanbul ışık çğöşü");
        assert_eq!(to_uppercase_tr("istanbul ışık çğöşü"), "İSTANBUL IŞIK ÇĞÖŞÜ");
        assert_eq!(
            to_titlecase_tr("İSTANBUL-ANKARA şubesi ısparta"),
            "İstanbul-Ankara Şubesi Isparta"
        );
        // NFD ayrışık karakterlerin NFC normalizasyonu
        let nfd = "i\u{0307}stanbul"; // i + combining dot above
        assert_eq!(normalize_nfc(nfd), "istanbul");
        let nfd_upper = "I\u{0307}STANBUL"; // I + combining dot above == İ
        assert_eq!(normalize_nfc(nfd_upper), "İSTANBUL");
        assert_eq!(to_lowercase_tr(nfd_upper), "istanbul");
        assert_eq!(normalize_nfc("c\u{0327}g\u{0306}s\u{0327}o\u{0308}u\u{0308}"), "çğşöü");

        assert!(equals_ignore_case_tr("İSTANBUL", "istanbul"));
        assert!(equals_ignore_case_tr("IŞIK", "ışık"));
        assert!(!equals_ignore_case_tr("ISIK", "işık"));
    }

    #[test]
    fn turkish_alphabetical_collation() {
        let mut words = vec![
            "ışık",
            "istanbul",
            "çanakkale",
            "can",
            "şişli",
            "sivas",
            "üzüm",
            "uşak",
            "gümüş",
            "dağ",
            "düz",
            "ödül",
            "odak",
        ];
        words.sort_by(|a, b| cmp_tr(a, b));
        assert_eq!(
            words,
            vec![
                "can",
                "çanakkale",
                "dağ",
                "düz",
                "gümüş",
                "ışık",
                "istanbul",
                "odak",
                "ödül",
                "sivas",
                "şişli",
                "uşak",
                "üzüm",
            ]
        );
    }

    #[test]
    fn turkish_regex_strict_i_rules_and_whole_word() {
        let opts = SearchOptions {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            turkish_locale: true,
        };
        let m1 = find_all_matches("İSTANBUL ve istanbul ve IŞIK", "istanbul", &opts).unwrap();
        assert_eq!(m1.len(), 2);
        assert_eq!(m1[0].matched_text, "İSTANBUL");
        assert_eq!(m1[1].matched_text, "istanbul");

        // I != i (noktalı/noktasız ayrımı korunmalı)
        let m2 = find_all_matches("IŞIK işık ışık", "ışık", &opts).unwrap();
        assert_eq!(m2.len(), 2);
        assert_eq!(m2[0].matched_text, "IŞIK");
        assert_eq!(m2[1].matched_text, "ışık");

        // Negated karakter sınıfı [^i] büyük İ'yi de dışlamalı
        let neg_opts = SearchOptions {
            case_sensitive: false,
            whole_word: false,
            use_regex: true,
            turkish_locale: true,
        };
        let neg_re = compile_search_regex(r"^[^i]+$", &neg_opts).unwrap();
        assert!(!neg_re.is_match("İSTANBUL"));
        assert!(neg_re.is_match("ISIK"));

        // Tam sözcük eşleşmesi Türkçe ekleri ve harfleri doğru ayırmalı
        let ww_opts = SearchOptions {
            case_sensitive: false,
            whole_word: true,
            use_regex: false,
            turkish_locale: true,
        };
        let m3 = find_all_matches("ağaç ağaçlar AĞAÇ", "ağaç", &ww_opts).unwrap();
        assert_eq!(m3.len(), 2);
        assert_eq!(m3[0].matched_text, "ağaç");
        assert_eq!(m3[1].matched_text, "AĞAÇ");

        // Regex karakter sınıfı + Türkçe
        let rx_opts = SearchOptions {
            case_sensitive: false,
            whole_word: true,
            use_regex: true,
            turkish_locale: true,
        };
        let m4 = find_all_matches("Şişli Sivas şube", r"[şs][a-zğüşıöç]+", &rx_opts).unwrap();
        assert_eq!(m4.len(), 3);
    }

    #[test]
    fn turkish_formatting_and_csv() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        assert_eq!(format_date_tr(d), "18.12.2026");
        assert_eq!(parse_date_tr("18.12.2026").unwrap(), d);
        assert_eq!(parse_date_tr("18/12/2026").unwrap(), d);

        let dt = NaiveDateTime::new(d, NaiveTime::from_hms_opt(9, 5, 0).unwrap());
        assert_eq!(format_datetime_tr(dt), "18.12.2026 09:05");

        assert_eq!(format_number_tr(1234567.89, 2), "1.234.567,89");
        assert_eq!(format_number_tr(-42.5, 1), "-42,5");
        assert!((parse_number_tr("1.234.567,89").unwrap() - 1234567.89).abs() < 1e-6);

        assert_eq!(to_roman(2026, true), "MMXXVI");
        assert_eq!(to_roman(4, false), "iv");

        let csv = utf8_csv_with_bom(
            &["Ad".into(), "Şehir".into()],
            &[vec!["Çağrı".into(), "İstanbul;Merkez".into()]],
            ';',
        );
        assert_eq!(&csv[0..3], &[0xEF, 0xBB, 0xBF]);
        let body = std::str::from_utf8(&csv[3..]).unwrap();
        assert!(body.contains("Çağrı;\"İstanbul;Merkez\""));
    }

    #[test]
    fn folder_index_fts5_turkish_search_and_prune() {
        let mut idx = FolderIndex::open_in_memory().unwrap();
        let p1 = Path::new("/tmp/sozlesme_1.pdf");
        let p2 = Path::new("/tmp/rapor_2.pdf");

        assert!(idx.needs_reindex(p1, 100, 2048).unwrap());
        idx.upsert_document(
            p1,
            100,
            2048,
            "İstanbul Sözleşmesi",
            "Ayşe Yılmaz",
            &[
                "İSTANBUL merkez şubesi ışık hızında çalışır.".into(),
                "IŞIK ve gölge ölçümleri tamamlandı.".into(),
            ],
        )
        .unwrap();
        idx.upsert_document(
            p2,
            200,
            4096,
            "Mali Rapor",
            "Mehmet Öztürk",
            &["ISIK yerine işık yazılmamalıdır; çağdaş düzen.".into()],
        )
        .unwrap();

        assert!(!idx.needs_reindex(p1, 100, 2048).unwrap());
        assert!(idx.needs_reindex(p1, 101, 2048).unwrap());
        assert_eq!(
            idx.stats().unwrap(),
            IndexStats {
                file_count: 2,
                page_count: 3
            }
        );

        // Tam sözcük + Türkçe i/İ ayrımı
        let hits = idx
            .search(
                "istanbul",
                &SearchOptions {
                    case_sensitive: false,
                    whole_word: true,
                    use_regex: false,
                    turkish_locale: true,
                },
                50,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_number, 1);

        // Alt dize trigram araması ("stan" -> "İSTANBUL")
        let sub_hits = idx
            .search(
                "stan",
                &SearchOptions {
                    case_sensitive: false,
                    whole_word: false,
                    use_regex: false,
                    turkish_locale: true,
                },
                50,
            )
            .unwrap();
        assert_eq!(sub_hits.len(), 1);

        // I/ı ile i/İ karışmamalı
        let isik_hits = idx
            .search(
                "ışık",
                &SearchOptions {
                    case_sensitive: false,
                    whole_word: true,
                    use_regex: false,
                    turkish_locale: true,
                },
                50,
            )
            .unwrap();
        assert_eq!(isik_hits.len(), 2); // p1 sayfa 1 ve sayfa 2 (p2'de 'işık' var, 'ışık' yok!)

        // Eksik dosya temizleme
        let mut keep = HashSet::new();
        keep.insert(p1.to_path_buf());
        let pruned = idx.prune_missing_files(&keep).unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(idx.stats().unwrap().file_count, 1);
    }
}
