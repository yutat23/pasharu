//! 操作パネルの結合テスト専用。実際の入力機器は開かない。
//! 20 ms ごとに左右別の 1 サンプルに目印を入れ、両方が保存されたか復号して調べる。

use super::{clock, Audio, Frame, Input, Result};

pub(super) struct Packet {
    next: i64,
    marker: Frame,
}

impl Packet {
    pub(super) fn new(source: Audio) -> Self {
        Self {
            next: clock(),
            marker: match source {
                Audio::Microphone => [24000, 0],
                Audio::System => [0, 12000],
                _ => unreachable!(),
            },
        }
    }
}

impl Input for Packet {
    fn next(&mut self, pcm: &mut [Frame]) -> Result<Option<(i64, usize)>> {
        let start = self.next;
        if start + 960 > clock() {
            return Ok(None);
        }
        self.next += 960;
        pcm[..960].fill([0; 2]);
        pcm[480] = self.marker;
        Ok(Some((start, 960)))
    }
}
