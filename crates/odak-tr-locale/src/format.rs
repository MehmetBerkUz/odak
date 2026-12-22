use chrono::{NaiveDate, NaiveDateTime};

use crate::error::LocaleError;

/// Tarihi Türkçe standart `GG.AA.YYYY` biçiminde döndürür.
pub fn format_date_tr(date: NaiveDate) -> String {
    date.format("%d.%m.%Y").to_string()
}

/// Tarih ve saati Türkçe `GG.AA.YYYY SS:DD` biçiminde döndürür.
pub fn format_datetime_tr(dt: NaiveDateTime) -> String {
    dt.format("%d.%m.%Y %H:%M").to_string()
}

/// `GG.AA.YYYY` veya `GG/AA/YYYY` biçimindeki Türkçe tarih metnini ayrıştırır.
pub fn parse_date_tr(s: &str) -> Result<NaiveDate, LocaleError> {
    let trimmed = s.trim();
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%d.%m.%Y") {
        return Ok(d);
    }
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%d/%m/%Y") {
        return Ok(d);
    }
    Err(LocaleError::InvalidDate(trimmed.to_string()))
}

/// Sayıyı Türkçe sayı biçiminde (`1.234,56`) biçimlendirir.
pub fn format_number_tr(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let negative = value.is_sign_negative() && value != 0.0;
    let abs_val = value.abs();
    let formatted = format!("{abs_val:.decimals$}");
    let mut parts = formatted.splitn(2, '.');
    let int_part = parts.next().unwrap_or("0");
    let frac_part = parts.next();

    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    let int_grouped: String = grouped.chars().rev().collect();

    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&int_grouped);
    if let Some(frac) = frac_part {
        if decimals > 0 {
            out.push(',');
            out.push_str(frac);
        }
    }
    out
}

/// Türkçe sayı biçimini (`1.234,56` veya `1234,56`) `f64` değerine çevirir.
pub fn parse_number_tr(s: &str) -> Result<f64, LocaleError> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err(LocaleError::InvalidNumber(s.to_string()));
    }
    let cleaned = if trimmed.contains(',') {
        // Binlik noktaları kaldırıp ondalık virgülü noktaya çevir
        trimmed.replace('.', "").replace(',', ".")
    } else if trimmed.matches('.').count() > 1 {
        // Birden fazla nokta yalnızca binlik ayırıcı olabilir
        trimmed.replace('.', "")
    } else {
        trimmed.to_string()
    };

    cleaned
        .parse::<f64>()
        .map_err(|_| LocaleError::InvalidNumber(s.to_string()))
}

/// 1..=3999 aralığındaki tam sayıyı Romen rakamına çevirir.
pub fn to_roman(n: u32, uppercase: bool) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    const TABLE: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rem = n;
    let mut out = String::new();
    for &(val, sym) in TABLE {
        while rem >= val {
            out.push_str(sym);
            rem -= val;
        }
    }
    if uppercase {
        out
    } else {
        out.to_ascii_lowercase()
    }
}

fn escape_csv_cell(cell: &str, delimiter: char) -> String {
    let needs_quotes =
        cell.contains(delimiter) || cell.contains('"') || cell.contains('\n') || cell.contains('\r');
    if !needs_quotes {
        cell.to_string()
    } else {
        let escaped = cell.replace('"', "\"\"");
        format!("\"{escaped}\"")
    }
}

/// Excel ve yerel uygulamalarla tam uyumlu UTF-8 BOM'lu CSV bayt çıktısı üretir.
pub fn utf8_csv_with_bom(headers: &[String], rows: &[Vec<String>], delimiter: char) -> Vec<u8> {
    let mut out = Vec::from([0xEFu8, 0xBBu8, 0xBFu8]);
    let mut csv = String::new();

    if !headers.is_empty() {
        let line: Vec<String> = headers
            .iter()
            .map(|h| escape_csv_cell(h, delimiter))
            .collect();
        csv.push_str(&line.join(&delimiter.to_string()));
        csv.push_str("\r\n");
    }

    for row in rows {
        let line: Vec<String> = row.iter().map(|c| escape_csv_cell(c, delimiter)).collect();
        csv.push_str(&line.join(&delimiter.to_string()));
        csv.push_str("\r\n");
    }

    out.extend_from_slice(csv.as_bytes());
    out
}
