use super::{
    CatalogNode, EndpointUrls,
    sync::{MAX_BYTES, SyncError},
};

const REQUIRED: [&str; 8] = [
    "id",
    "country_code",
    "province",
    "city",
    "operator",
    "pingUrl",
    "downloadUrl",
    "uploadUrl",
];
const MAX_COLUMNS: usize = 32;
const MAX_ROWS: usize = 1024;
const MAX_FIELD_BYTES: usize = 4096;

pub(super) fn nodes(bytes: &[u8]) -> Result<Vec<(String, CatalogNode)>, SyncError> {
    if bytes.len() > MAX_BYTES {
        return Err(SyncError::TooLarge);
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if bytes.contains(&0) {
        return Err(SyncError::InvalidCsv);
    }
    let mut input = bytes;
    let header = record(&mut input)?;
    if header
        .iter()
        .enumerate()
        .any(|(i, name)| name.is_empty() || header[..i].contains(name))
    {
        return Err(SyncError::InvalidCsv);
    }
    let mut columns = [0; REQUIRED.len()];
    for (index, name) in columns.iter_mut().zip(REQUIRED) {
        *index = header
            .iter()
            .position(|column| column == name)
            .ok_or(SyncError::InvalidCsv)?;
    }
    let mut nodes = Vec::new();
    while !input.is_empty() {
        if nodes.len() == MAX_ROWS {
            return Err(SyncError::TooLarge);
        }
        let mut row = record(&mut input)?;
        if row.len() != header.len() {
            return Err(SyncError::InvalidCsv);
        }
        let [
            id,
            country_code,
            province,
            city,
            operator,
            ping_url,
            download_url,
            upload_url,
        ] = columns.map(|column| std::mem::take(&mut row[column]));
        if id.chars().any(char::is_control) {
            return Err(SyncError::InvalidCsv);
        }
        nodes.push((
            id,
            CatalogNode {
                country_code,
                province: optional(province),
                city: optional(city),
                operator: optional(operator),
                urls: EndpointUrls {
                    ping_url,
                    download_url,
                    upload_url,
                },
            },
        ));
    }
    Ok(nodes)
}

fn optional(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

fn record(input: &mut &[u8]) -> Result<Vec<String>, SyncError> {
    let mut fields = Vec::new();
    loop {
        if fields.len() == MAX_COLUMNS {
            return Err(SyncError::TooLarge);
        }
        fields.push(field(input)?);
        match *input {
            [b',', rest @ ..] => *input = rest,
            [b'\r', b'\n', rest @ ..] | [b'\n', rest @ ..] => {
                *input = rest;
                return Ok(fields);
            }
            [] => return Ok(fields),
            _ => return Err(SyncError::InvalidCsv),
        }
    }
}

fn field(input: &mut &[u8]) -> Result<String, SyncError> {
    let decode = |bytes: &[u8]| {
        if bytes.len() > MAX_FIELD_BYTES {
            return Err(SyncError::TooLarge);
        }
        str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| SyncError::InvalidCsv)
    };
    if let [b'"', rest @ ..] = *input {
        let mut value = Vec::new();
        *input = rest;
        while let [byte, rest @ ..] = *input {
            *input = rest;
            if *byte == b'"' {
                if let [b'"', rest @ ..] = *input {
                    *input = rest;
                } else {
                    return decode(&value);
                }
            }
            if value.len() == MAX_FIELD_BYTES {
                return Err(SyncError::TooLarge);
            }
            value.push(*byte);
        }
        return Err(SyncError::InvalidCsv);
    }
    let end = input
        .iter()
        .position(|byte| matches!(*byte, b',' | b'\r' | b'\n' | b'"'))
        .unwrap_or(input.len());
    let (value, rest) = input.split_at(end);
    *input = rest;
    decode(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_reordered_columns_bom_and_escaped_fields_without_altering_urls() {
        let csv = "\u{feff}downloadUrl,pingUrl,city,country_code,operator,id,province,uploadUrl,distance\r\n\"a, b\",http://fixture.invalid,\"深\"\"圳\n市\",CN,,007,广东,,19";
        let rows = nodes(csv.as_bytes()).unwrap();
        let (id, node) = &rows[0];
        assert_eq!(id, "007");
        assert_eq!(node.city.as_deref(), Some("深\"圳\n市"));
        assert_eq!(node.urls.download_url, "a, b");
        assert_eq!(node.operator, None);
        assert_eq!(node.urls.upload_url, "");
    }

    #[test]
    fn rejects_malformed_headers_fields_and_shape() {
        let header = REQUIRED.join(",");
        for csv in [
            String::new(),
            header.replace("city", "location"),
            format!("{header},city\n"),
            format!("{header}\n1,CN,,"),
            format!("{header}\n1,CN,,,\"never closed\n"),
            format!("{header}\n1,CN,,,\"closed\"trailing,,,"),
            format!("{header}\n1,CN,,,un\"quoted,,,"),
            format!("{header}\n1,CN,,,,,,\0"),
        ] {
            assert!(
                matches!(nodes(csv.as_bytes()), Err(SyncError::InvalidCsv)),
                "{csv:?}"
            );
        }
        assert!(matches!(
            nodes(
                format!("{header}\n1,CN,,,,,,")
                    .bytes()
                    .chain([0xff])
                    .collect::<Vec<_>>()
                    .as_slice()
            ),
            Err(SyncError::InvalidCsv)
        ));
    }

    #[test]
    fn limits_bytes_rows_columns_and_fields() {
        let header = REQUIRED.join(",");
        for csv in [
            vec![b'x'; MAX_BYTES + 1],
            format!("{header}\n{}", "1,CN,,,,,,\n".repeat(MAX_ROWS + 1)).into_bytes(),
            format!("{header}{}", ",extra".repeat(MAX_COLUMNS)).into_bytes(),
            format!("{header}\n1,CN,,,,,,{}", "x".repeat(MAX_FIELD_BYTES + 1)).into_bytes(),
        ] {
            assert!(matches!(nodes(&csv), Err(SyncError::TooLarge)));
        }
    }
}
