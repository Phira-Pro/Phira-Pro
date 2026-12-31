use super::{Entry, Snapshot};
use anyhow::{bail, ensure, Context, Result};
use reqwest::{header, Client, StatusCode};
use std::{collections::HashMap, time::Duration};

const BASE_URL: &str = "https://suonasios-api.07210700.xyz/api/v3";
const PROTOBUF: &str = "application/protobuf";

pub(in crate::scene::profile) enum QueryError {
    Token,
    Forbidden,
    Missing,
    Unavailable,
    InvalidResponse,
}

pub(in crate::scene::profile) async fn query(id: i32, token: String) -> Result<Snapshot, QueryError> {
    let token = token.trim();
    if token.is_empty() || token.len() > 8192 || token.chars().any(char::is_whitespace) {
        return Err(QueryError::Token);
    }
    let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| QueryError::Token)?;
    auth.set_sensitive(true);
    let http = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| QueryError::Unavailable)?;
    let bytes = get(&http, &format!("/rks/players/{id}"), &auth, 256 * 1024).await?;
    let mut snapshot = read_snapshot(&bytes, &id.to_string()).map_err(|_| QueryError::InvalidResponse)?;
    if !snapshot.is_empty() {
        // A catalog failure leaves the server's chart IDs visible in the results.
        if let Ok(bytes) = get(&http, "/diff", &auth, 8 * 1024 * 1024).await {
            let _ = apply_catalog(&bytes, &mut snapshot);
        }
    }
    Ok(snapshot)
}

async fn get(client: &Client, path: &str, auth: &header::HeaderValue, limit: usize) -> Result<Vec<u8>, QueryError> {
    let mut response = client
        .get(format!("{BASE_URL}{path}"))
        .header(header::AUTHORIZATION, auth.clone())
        .header(header::ACCEPT, PROTOBUF)
        .send()
        .await
        .map_err(|_| QueryError::Unavailable)?;
    match response.status() {
        StatusCode::OK => (),
        StatusCode::UNAUTHORIZED => return Err(QueryError::Token),
        StatusCode::FORBIDDEN => return Err(QueryError::Forbidden),
        StatusCode::NOT_FOUND => return Err(QueryError::Missing),
        _ => return Err(QueryError::Unavailable),
    }
    let content_type = response.headers().get(header::CONTENT_TYPE).and_then(|it| it.to_str().ok());
    if !content_type.is_some_and(|it| it.split(';').next() == Some(PROTOBUF)) || response.content_length().is_some_and(|it| it > limit as u64) {
        return Err(QueryError::InvalidResponse);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| QueryError::Unavailable)? {
        if chunk.len() > limit - bytes.len() {
            return Err(QueryError::InvalidResponse);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

// Read the wire types used by the SuonasiOS v3 snapshot and catalog. Other
// fields with these wire types can be skipped without knowing their schema.
enum Wire<'a> {
    Varint(u64),
    Fixed64(f64),
    Bytes(&'a [u8]),
    Fixed32,
}

impl<'a> Wire<'a> {
    fn bytes(self) -> Result<&'a [u8]> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            _ => bail!("expected length-delimited field"),
        }
    }

    fn text(self) -> Result<&'a str> {
        Ok(std::str::from_utf8(self.bytes()?)?)
    }

    fn double(self) -> Result<f64> {
        match self {
            Self::Fixed64(value) if value.is_finite() => Ok(value),
            _ => bail!("expected a finite double"),
        }
    }

    fn integer(self) -> Result<u64> {
        match self {
            Self::Varint(value) => Ok(value),
            _ => bail!("expected varint field"),
        }
    }
}

fn take_bytes<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (head, tail) = bytes.split_at_checked(len).context("truncated field")?;
    *bytes = tail;
    Ok(head)
}

fn varint(bytes: &mut &[u8]) -> Result<u64> {
    let mut value = 0;
    for shift in (0..=63).step_by(7) {
        let byte = take_bytes(bytes, 1)?[0];
        ensure!(shift < 63 || byte <= 1, "varint overflow");
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value);
        }
    }
    bail!("invalid varint")
}

fn fields<'a>(mut bytes: &'a [u8], mut read: impl FnMut(u32, Wire<'a>) -> Result<()>) -> Result<()> {
    while !bytes.is_empty() {
        let tag = u32::try_from(varint(&mut bytes)?)?;
        ensure!(tag >= 8, "invalid field number");
        let value = match tag & 7 {
            0 => Wire::Varint(varint(&mut bytes)?),
            1 => Wire::Fixed64(f64::from_le_bytes(take_bytes(&mut bytes, 8)?.try_into()?)),
            2 => {
                let len = usize::try_from(varint(&mut bytes)?)?;
                Wire::Bytes(take_bytes(&mut bytes, len)?)
            }
            5 => {
                take_bytes(&mut bytes, 4)?;
                Wire::Fixed32
            }
            _ => bail!("unsupported wire type"),
        };
        read(tag >> 3, value)?;
    }
    Ok(())
}

fn read_snapshot(bytes: &[u8], player: &str) -> Result<Snapshot> {
    let mut id_matched = false;
    let mut phira = blank_snapshot();
    fields(bytes, |tag, value| {
        match tag {
            1 => id_matched = value.text()? == player,
            8 => phira = read_calculation(value.bytes()?)?,
            _ => (),
        }
        Ok(())
    })?;
    ensure!(id_matched, "snapshot does not match player");
    Ok(phira)
}

fn blank_snapshot() -> Snapshot {
    Snapshot {
        rks: 0.,
        phi: Default::default(),
        best: Default::default(),
    }
}

fn read_calculation(bytes: &[u8]) -> Result<Snapshot> {
    let mut snapshot = blank_snapshot();
    fields(bytes, |tag, value| {
        match tag {
            1 => {
                snapshot.rks = value.double()?;
                ensure!(snapshot.rks >= 0., "negative RKS");
            }
            4 => read_contribution(value.bytes()?, &mut snapshot)?,
            _ => (),
        }
        Ok(())
    })?;
    Ok(snapshot)
}

fn read_contribution(bytes: &[u8], snapshot: &mut Snapshot) -> Result<()> {
    let mut group = "";
    let mut slot = 0;
    let mut ranked = None;
    fields(bytes, |tag, value| {
        match tag {
            1 => group = value.text()?,
            2 => slot = usize::try_from(value.integer()?)?,
            3 => ranked = Some(value.bytes()?),
            _ => (),
        }
        Ok(())
    })?;
    let slots = match group {
        "phi" => &mut snapshot.phi[..],
        "best" => &mut snapshot.best[..],
        _ => return Ok(()),
    };
    let dest = slot
        .checked_sub(1)
        .and_then(|slot| slots.get_mut(slot))
        .context("invalid contribution slot")?;
    ensure!(dest.is_none(), "duplicate contribution slot");
    *dest = Some(read_ranked_score(ranked.context("missing ranked score")?)?);
    Ok(())
}

fn read_ranked_score(bytes: &[u8]) -> Result<Entry> {
    let mut entry = Entry {
        label: String::new(),
        score: 0,
        accuracy: 0.,
        difficulty: 0.,
        rks: 0.,
    };
    fields(bytes, |tag, value| {
        match tag {
            1 => fields(value.bytes()?, |tag, value| {
                match tag {
                    3 => entry.label = value.text()?.to_owned(),
                    6 => entry.score = u32::try_from(value.integer()?)?,
                    7 => entry.accuracy = value.double()?,
                    _ => (),
                }
                Ok(())
            })?,
            2 => entry.difficulty = value.double()?,
            3 => entry.rks = value.double()?,
            _ => (),
        }
        Ok(())
    })?;
    ensure!(!entry.label.is_empty() && entry.label.len() <= 160, "invalid chart ID");
    ensure!(entry.score <= 1_000_000 && (0. ..=1.).contains(&entry.accuracy) && entry.difficulty >= 0. && entry.rks >= 0., "invalid score");
    Ok(entry)
}

fn apply_catalog(bytes: &[u8], snapshot: &mut Snapshot) -> Result<()> {
    let scores = || snapshot.phi.iter().chain(&snapshot.best).flatten();
    let mut names: HashMap<String, Option<&str>> = scores().map(|entry| (entry.label.clone(), None)).collect();
    fields(bytes, |tag, value| {
        if tag == 4 {
            let (mut id, mut name) = ("", "");
            fields(value.bytes()?, |tag, value| {
                match tag {
                    1 => id = value.text()?,
                    2 => name = value.text()?,
                    _ => (),
                }
                Ok(())
            })?;
            if let Some(dest) = names.get_mut(id).filter(|_| !name.trim().is_empty()) {
                *dest = Some(name);
            }
        }
        Ok(())
    })?;
    for entry in snapshot.phi.iter_mut().chain(&mut snapshot.best).flatten() {
        if let Some(Some(name)) = names.get(&entry.label) {
            entry.label = name.chars().take(160).collect();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(tag: u8, payload: &[u8]) -> Vec<u8> {
        assert!(payload.len() < 128);
        [&[tag * 8 + 2, payload.len() as u8], payload].concat()
    }

    #[test]
    fn reads_phira_slots_and_matches_catalog_ids() {
        let mut record = message(3, b"17");
        record.extend([0x30, 0xc0, 0x84, 0x3d]); // score 1,000,000
        record.push(0x39);
        record.extend(1_f64.to_le_bytes());
        let mut ranked = message(1, &record);
        ranked.push(0x11);
        ranked.extend(15.5_f64.to_le_bytes());
        ranked.push(0x19);
        ranked.extend(15.5_f64.to_le_bytes());
        let mut phi = message(1, b"phi");
        phi.extend([0x10, 1]);
        phi.extend(message(3, &ranked));
        let mut data = message(1, b"123");
        data.extend(message(7, &[0x09])); // combined calculation is skipped
        data.extend(message(8, &message(4, &phi)));

        let mut snapshot = read_snapshot(&data, "123").unwrap();
        assert!(read_snapshot(&message(1, b"123"), "123").unwrap().is_empty());
        assert!(read_snapshot(&data, "124").is_err());
        assert!(read_snapshot(&data[..data.len() - 1], "123").is_err());
        let chart = [message(1, b"17"), message(2, b"Test Song")].concat();
        apply_catalog(&message(4, &chart), &mut snapshot).unwrap();
        let entry = snapshot.phi[0].take().unwrap();
        assert_eq!(entry.label, "Test Song");
        assert_eq!(entry.score, 1_000_000);
        assert_eq!(entry.accuracy, 1.);
        assert_eq!(entry.rks, 15.5);
    }
}
