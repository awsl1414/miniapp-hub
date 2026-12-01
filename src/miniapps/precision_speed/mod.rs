//! Precision Speed 的测速、历史和排行能力。

pub(crate) mod candidates;
pub mod catalog;
pub mod community;
pub(crate) mod ingress;
pub mod ip_region;
pub(crate) mod public_egress;
pub(crate) mod results;
pub(crate) mod startup;

mod public_read {
    use std::{num::NonZeroU32, time::Duration};

    use tokio::time::Instant;

    const WINDOW: Duration = Duration::from_secs(60);

    #[derive(Default)]
    pub(super) struct QuotaWindow(Option<(Instant, u32)>);

    impl QuotaWindow {
        pub(super) fn take(&mut self, now: Instant, limit: NonZeroU32) -> Result<(), u64> {
            let (started, count) = self.0.get_or_insert((now, 0));
            let elapsed = now.saturating_duration_since(*started);
            if elapsed >= WINDOW {
                *started = now;
                *count = 0;
            }
            if *count == limit.get() {
                let remaining = WINDOW - elapsed;
                return Err(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0));
            }
            *count += 1;
            Ok(())
        }
    }

    pub(super) fn query_fields(raw: &str) -> impl Iterator<Item = Result<(&str, &str), ()>> {
        raw.split('&').map(|part| part.split_once('=').ok_or(()))
    }

    pub(super) fn decode(raw: &str) -> Result<String, ()> {
        let decoded = decoded_bytes(raw).collect::<Result<Vec<_>, _>>()?;
        String::from_utf8(decoded).map_err(|_| ())
    }

    pub(super) fn validate_encoding(raw: &str) -> Result<(), ()> {
        let mut bytes = decoded_bytes(raw);
        // 自查不使用参数内容，每次只解码一个码点，避免为拒绝请求分配字符串。
        while let Some(byte) = bytes.next() {
            let first = byte?;
            let width = match first {
                0x00..=0x7f => continue,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return Err(()),
            };
            let mut codepoint = [first; 4];
            for slot in &mut codepoint[1..width] {
                *slot = bytes.next().ok_or(())??;
            }
            std::str::from_utf8(&codepoint[..width]).map_err(|_| ())?;
        }
        Ok(())
    }

    fn decoded_bytes(raw: &str) -> impl Iterator<Item = Result<u8, ()>> + '_ {
        let mut bytes = raw.bytes();
        let hex = |byte: Option<u8>| {
            byte.and_then(|b| char::from(b).to_digit(16))
                .map(|digit| digit as u8)
                .ok_or(())
        };
        std::iter::from_fn(move || {
            Some(match bytes.next()? {
                b'%' => hex(bytes.next())
                    .and_then(|high| hex(bytes.next()).map(|low| (high << 4) | low)),
                b'+' => Ok(b' '),
                byte => Ok(byte),
            })
        })
    }
}
