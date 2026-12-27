//! 1 回スクロールするたびに描画が落ち着くのを待つ。失敗や停止の際も連結済みの画像は残す。
use std::{sync::atomic::Ordering, time::Duration};

use image::RgbaImage;
use tauri::WebviewWindow;

use super::{input::Anchor, strip::similar, Session, Strip};
use crate::{platform, Result};

#[derive(Debug, PartialEq)]
pub(super) enum End {
    Stopped,
    Unchanged,
    Limit,
}

trait Scroller {
    fn down(&mut self) -> Result<()>;
    fn read(&mut self) -> Result<RgbaImage>;
    fn wait(&mut self, ms: u64) -> bool;
    fn progress(&self, strip: &Strip);
}

fn run(strip: &mut Strip, source: &mut impl Scroller) -> Result<End> {
    if !source.wait(100) {
        return Ok(End::Stopped);
    }
    // 撮影対象が入れ替わったり、手動でスクロールした直後なら、入力を送る前に中断する。
    if !strip.at_end(&source.read()?) {
        return Err(tr!(
            "最後に追加した画面と違います。位置を戻すか、手動で「追加」してから再開してください",
            "The view has changed. Scroll back or click Add manually before continuing."
        )
        .into());
    }
    for _ in 0..80 {
        if !source.wait(0) {
            return Ok(End::Stopped);
        }
        source.down()?;
        if !source.wait(200) {
            return Ok(End::Stopped);
        }
        let mut last = source.read()?;
        let mut stable = false;
        for n in 0..12 {
            if !source.wait(90) {
                return Ok(End::Stopped);
            }
            let current = source.read()?;
            // ページの読み込みが遅いだけの場合があるので、変化なしは長めに待つ。
            if similar(last.as_raw(), &current) {
                if !strip.at_end(&current) {
                    stable = true;
                    last = current;
                    break;
                }
                if n >= 7 {
                    return Ok(End::Unchanged);
                }
            }
            last = current;
        }
        if !stable {
            return Err(tr!(
                "画面の動きが止まりません。動く部分を避けるか、手動で追加してください",
                "The page is still moving. Exclude animated areas or add sections manually."
            )
            .into());
        }
        if !source.wait(0) {
            return Ok(End::Stopped);
        }
        strip.append(last)?;
        source.progress(strip);
    }
    Ok(End::Limit)
}

struct Live<'a> {
    session: &'a Session,
    panel: &'a WebviewWindow,
    anchor: Anchor,
}

impl Live<'_> {
    fn overlaps_panel(&self) -> Result<bool> {
        let p = self.panel.outer_position()?;
        let size = self.panel.outer_size()?;
        let scale = if cfg!(target_os = "macos") {
            self.panel.scale_factor()?
        } else {
            1.
        };
        let (x, y) = (f64::from(p.x) / scale, f64::from(p.y) / scale);
        let target = self.session.target;
        let d = target.display;
        let r = target.region;
        let left = f64::from(d.x) + r.x * f64::from(d.width);
        let top = f64::from(d.y) + r.y * f64::from(d.height);
        Ok(x < left + r.width * f64::from(d.width)
            && x + f64::from(size.width) / scale > left
            && y < top + r.height * f64::from(d.height)
            && y + f64::from(size.height) / scale > top)
    }
}

impl Scroller for Live<'_> {
    fn down(&mut self) -> Result<()> {
        let target = self.session.target;
        self.anchor
            .down((target.region.height * f64::from(target.display.height)).round() as u32)
    }

    fn read(&mut self) -> Result<RgbaImage> {
        let hide = self.overlaps_panel().unwrap_or(true);
        if hide {
            self.panel.hide()?;
            std::thread::sleep(Duration::from_millis(100));
        }
        let result = (|| {
            self.anchor.verify()?;
            let image = self.session.target.repeat()?;
            self.anchor.verify()?;
            Ok(image)
        })();
        if hide {
            platform::show_passive(self.panel);
        }
        result
    }

    fn wait(&mut self, ms: u64) -> bool {
        let active = || self.session.automatic.load(Ordering::Acquire);
        let mut remaining = ms;
        while active() && remaining != 0 {
            let interval = remaining.min(25);
            std::thread::sleep(Duration::from_millis(interval));
            remaining -= interval;
        }
        active()
    }

    fn progress(&self, strip: &Strip) {
        self.session.progress(self.panel, strip, String::new(), false);
    }
}

pub(super) fn capture(session: &Session, panel: &WebviewWindow, strip: &mut Strip) -> Result<End> {
    let anchor = session.anchor.ok_or(tr!(
        "範囲の中央にスクロールできるウィンドウがありません。手動で追加してください",
        "No window at the center of the region. Scroll manually and click Add."
    ))?;
    run(
        strip,
        &mut Live {
            session,
            panel,
            anchor,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops::crop_imm, Rgba};

    struct Page {
        image: RgbaImage,
        y: u32,
        step: u32,
        scrolls: u32,
        stop: Option<u32>,
        pending: usize,
    }

    impl Default for Page {
        fn default() -> Self {
            Self {
                image: RgbaImage::from_fn(256, 613, |x, y| {
                    Rgba([
                        (17 * x + 13 * y * (x % 17 + 1) + y / 13) as u8,
                        (x ^ y) as u8,
                        (y >> 2) as u8,
                        255,
                    ])
                }),
                y: 0,
                step: 108,
                scrolls: 0,
                stop: None,
                pending: 0,
            }
        }
    }

    impl Scroller for Page {
        fn down(&mut self) -> Result<()> {
            self.scrolls += 1;
            self.pending = 3;
            Ok(())
        }
        fn read(&mut self) -> Result<RgbaImage> {
            if self.pending > 0 {
                self.pending -= 1;
                if self.pending == 0 {
                    self.y = (self.y + self.step).min(self.image.height() - 220);
                }
            }
            Ok(crop_imm(&self.image, 0, self.y, 256, 220).to_image())
        }
        fn wait(&mut self, _: u64) -> bool {
            self.stop != Some(self.scrolls)
        }
        fn progress(&self, _: &Strip) {}
    }

    #[test]
    fn 遅延描画を待ち下端で止まり最後の端数も一度だけ追加する() -> Result<()> {
        let mut page = Page::default();
        let mut strip = Strip::new(page.read()?)?;
        assert_eq!(run(&mut strip, &mut page)?, End::Unchanged);
        assert_eq!((strip.count(), page.scrolls), (5, 5));
        assert_eq!(*strip.image(), page.image);
        Ok(())
    }

    #[test]
    fn 最後の一行だけの移動も取り込む() -> Result<()> {
        let mut page = Page {
            step: 98,
            ..Default::default()
        };
        let mut strip = Strip::new(page.read()?)?;
        assert_eq!(run(&mut strip, &mut page)?, End::Unchanged);
        assert_eq!((strip.count(), page.scrolls), (6, 6));
        assert_eq!(*strip.image(), page.image);
        Ok(())
    }

    #[test]
    fn 中断後は自動で入力せず手動の追加と取り消しができる() -> Result<()> {
        let mut page = Page {
            stop: Some(2),
            ..Default::default()
        };
        let mut strip = Strip::new(page.read()?)?;
        assert_eq!(run(&mut strip, &mut page)?, End::Stopped);
        assert_eq!((strip.count(), page.scrolls), (2, 2));
        page.stop = None;
        page.pending = 0;
        page.y = 180;
        assert!(run(&mut strip, &mut page).is_err());
        assert_eq!(page.scrolls, 2);
        assert_eq!(strip.append(page.read()?)?, 72);
        strip.undo();
        assert_eq!(strip.count(), 2);
        Ok(())
    }

    #[test]
    fn 継ぎ目のない画面に飛んだら追加や次のスクロールをしない() -> Result<()> {
        let mut page = Page {
            step: 300,
            ..Default::default()
        };
        let mut strip = Strip::new(page.read()?)?;
        assert!(run(&mut strip, &mut page).is_err());
        assert_eq!((strip.count(), page.scrolls), (1, 1));
        Ok(())
    }
}
