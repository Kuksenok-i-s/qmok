use anyhow::{Context, Result};

/// Нормализует magnet-ссылку: убирает переносы, кодирует `dn`/`tr` с кириллицей.
pub fn normalize_magnet_link(input: &str) -> Result<String> {
    let compact: String = input
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .collect();
    let trimmed = compact.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Empty magnet link");
    }

    if url::Url::parse(trimmed).is_ok() {
        return Ok(trimmed.to_string());
    }

    let query = trimmed
        .strip_prefix("magnet:?")
        .or_else(|| trimmed.strip_prefix("magnet:"))
        .with_context(|| format!("Not a magnet link: {trimmed}"))?;

    let mut normalized = String::from("magnet:?");
    for (index, part) in query.split('&').filter(|p| !p.is_empty()).enumerate() {
        if index > 0 {
            normalized.push('&');
        }
        if let Some((key, value)) = part.split_once('=') {
            normalized.push_str(key);
            normalized.push('=');
            if key == "dn" || key == "tr" {
                normalized.push_str(&encode_magnet_param(value));
            } else {
                normalized.push_str(value);
            }
        } else {
            normalized.push_str(part);
        }
    }

    url::Url::parse(&normalized)
        .with_context(|| format!("Invalid magnet after normalization: {normalized}"))?;
    Ok(normalized)
}

fn encode_magnet_param(value: &str) -> String {
    let decoded = urlencoding::decode(value)
        .map(|cow| cow.into_owned())
        .unwrap_or_else(|_| value.to_string());
    urlencoding::encode(&decoded).into_owned()
}

/// Декодирует строки из bencode/magnet: UTF-8, иначе Windows-1251 (старые русские раздачи).
pub fn decode_torrent_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (decoded, _, had_errors) = encoding_rs::WINDOWS_1251.decode(bytes);
    if had_errors {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        decoded.into_owned()
    }
}

/// Имя из magnet `dn`, если есть.
pub fn magnet_display_name(magnet: &str) -> Option<String> {
    librqbit::Magnet::parse(magnet)
        .ok()
        .and_then(|m| m.name)
        .filter(|name| !name.is_empty())
}

/// Info-hash из magnet (`btih` / `btmh`), если удалось распарсить.
pub fn magnet_info_hash(magnet: &str) -> Option<String> {
    let magnet = librqbit::Magnet::parse(magnet).ok()?;
    magnet
        .as_id20()
        .map(|hash| hash.as_string())
        .or_else(|| magnet.as_id32().map(|hash| hash.as_string()))
}

/// Info-hash из `.torrent` файла (синхронно, до add в session).
pub fn torrent_info_hash_from_bytes(bytes: &[u8]) -> Option<String> {
    use librqbit::{torrent_from_bytes, ByteBuf};
    torrent_from_bytes::<ByteBuf>(bytes)
        .ok()
        .map(|meta| meta.info_hash.as_string())
}

/// Пути файлов из v1 info (multi-file и single-file).
pub fn torrent_file_paths_from_info(
    info: &librqbit::TorrentMetaV1Info<librqbit::ByteBufOwned>,
) -> Vec<String> {
    if let Some(files) = info.files.as_ref() {
        return files
            .iter()
            .map(|file| {
                file.path
                    .iter()
                    .map(|part| decode_torrent_text(part.as_ref()))
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
    }

    info.name
        .as_ref()
        .map(|name| decode_torrent_text(name.as_ref()))
        .into_iter()
        .collect()
}

/// Человекочитаемое имя раздачи из `.torrent` bytes.
pub fn torrent_name_from_bytes(bytes: &[u8]) -> Option<String> {
    use librqbit::{torrent_from_bytes, ByteBuf};
    let meta = torrent_from_bytes::<ByteBuf>(bytes).ok()?;
    let paths: Vec<String> = if let Some(files) = meta.info.files.as_ref() {
        files
            .iter()
            .map(|file| {
                file.path
                    .iter()
                    .map(|part| decode_torrent_text(part.as_ref()))
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect()
    } else {
        match meta.info.name.as_ref() {
            Some(name) => vec![decode_torrent_text(name.as_ref())],
            None => Vec::new(),
        }
    };
    let root = meta
        .info
        .name
        .as_ref()
        .map(|name| decode_torrent_text(name.as_ref()))
        .filter(|name| !name.is_empty());
    let name = resolve_torrent_display_name(root, &paths, None);
    (!is_placeholder_torrent_name(&name)).then_some(name)
}

/// Имя из путей файлов: общий каталог или stem single-file.
pub fn name_from_file_paths(paths: &[String]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }

    let parents: Vec<Vec<&str>> = paths
        .iter()
        .filter_map(|path| {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            if parts.len() > 1 {
                Some(parts[..parts.len() - 1].to_vec())
            } else {
                None
            }
        })
        .collect();

    if let Some(common) = longest_common_path_prefix(&parents) {
        let title = humanize_torrent_title(&common.join("/"));
        if !is_placeholder_torrent_name(&title) {
            return Some(title);
        }
    }

    paths.first().and_then(|path| {
        std::path::Path::new(path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(humanize_torrent_title)
            .filter(|name| !is_placeholder_torrent_name(name))
    })
}

/// Собирает отображаемое имя: info root → fallback (magnet dn / handle) → пути файлов.
pub fn resolve_torrent_display_name(
    root_name: Option<String>,
    file_paths: &[String],
    fallback: Option<String>,
) -> String {
    for name in [root_name, fallback, name_from_file_paths(file_paths)]
        .into_iter()
        .flatten()
    {
        let title = humanize_torrent_title(&name);
        if !is_placeholder_torrent_name(&title) {
            return title;
        }
    }

    name_from_file_paths(file_paths).unwrap_or_else(|| "Unknown release".to_string())
}

/// Нормализует пробелы и типичные разделители релизов.
pub fn humanize_torrent_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.contains('+') {
        s = s.replace('+', " ");
    }
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if !collapsed.contains(' ') && collapsed.contains('_') {
        return collapsed.replace('_', " ");
    }
    collapsed
}

/// Заглушки вместо реального названия альбома/раздачи.
pub fn is_placeholder_torrent_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_lowercase();
    if matches!(
        lower.as_str(),
        "torrent" | "torrent file" | "magnet link" | "unknown release"
    ) {
        return true;
    }
    if lower.starts_with("download ") && trimmed.len() <= "download ".len() + 8 {
        return true;
    }
    trimmed.len() == 40 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

fn longest_common_path_prefix(paths: &[Vec<&str>]) -> Option<Vec<String>> {
    let first = paths.first()?;
    let mut prefix: Vec<&str> = first.to_vec();
    for path in paths.iter().skip(1) {
        let mut next_len = 0usize;
        for (idx, (a, b)) in prefix.iter().zip(path.iter()).enumerate() {
            if a.eq_ignore_ascii_case(b) {
                next_len = idx + 1;
            } else {
                break;
            }
        }
        prefix.truncate(next_len);
        if prefix.is_empty() {
            return None;
        }
    }
    if prefix.is_empty() {
        None
    } else {
        Some(prefix.iter().map(|s| (*s).to_string()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_magnet_with_encoded_cyrillic_dn() {
        let magnet = "magnet:?xt=urn:btih:a621779b5e3d486e127c3efbca9b6f8d135f52e5&dn=%D0%92%D0%BE%D0%B9%D0%BD%D0%B0+%D0%B1%D1%83%D0%B4%D1%83%D1%89%D0%B5%D0%B3%D0%BE";
        let normalized = normalize_magnet_link(magnet).unwrap();
        assert!(url::Url::parse(&normalized).is_ok());
        assert_eq!(
            magnet_display_name(&normalized).as_deref(),
            Some("Война будущего")
        );
    }

    #[test]
    fn normalize_magnet_with_raw_cyrillic_dn() {
        let magnet =
            "magnet:?xt=urn:btih:a621779b5e3d486e127c3efbca9b6f8d135f52e5&dn=Старые+пластинки";
        let normalized = normalize_magnet_link(magnet).unwrap();
        assert!(url::Url::parse(&normalized).is_ok());
        assert_eq!(
            magnet_display_name(&normalized).as_deref(),
            Some("Старые пластинки")
        );
    }

    #[test]
    fn decode_cp1251_torrent_name() {
        // «Альбом» in CP1251
        let bytes = [0xC0, 0xEB, 0xFC, 0xE1, 0xEE, 0xEC];
        let name = decode_torrent_text(&bytes);
        assert_eq!(name, "Альбом");
    }

    #[test]
    fn name_from_multi_file_paths() {
        let paths = vec![
            "Sabaton - Carolus Rex/01 The Lion From the North.mp3".to_string(),
            "Sabaton - Carolus Rex/cover.jpg".to_string(),
        ];
        assert_eq!(
            name_from_file_paths(&paths).as_deref(),
            Some("Sabaton - Carolus Rex")
        );
    }

    #[test]
    fn humanize_underscore_release() {
        assert_eq!(
            humanize_torrent_title("Artist_Album_2020"),
            "Artist Album 2020"
        );
    }

    #[test]
    fn placeholder_detection() {
        assert!(is_placeholder_torrent_name("torrent"));
        assert!(is_placeholder_torrent_name("Download c0b414c5"));
        assert!(is_placeholder_torrent_name(
            "c0b414c50e72dbc0459d4c4922364d91793e96cc"
        ));
        assert!(!is_placeholder_torrent_name("Sabaton - Carolus Rex"));
    }
}
