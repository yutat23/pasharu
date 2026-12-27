//! 選択範囲の中央にあるウィンドウにだけ縦スクロールを送る。
//! マウスは移動しない。対象が移動・交代したときは入力も撮影も中断する。
use crate::{capture::LastRegion, Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Anchor {
    point: (i32, i32),
    window: u32,
    pid: u32,
    rect: [i32; 4],
}

fn changed() -> Error {
    tr!(
        "撮影範囲の中央にあるウィンドウが変わりました。元の位置に戻してから再開してください",
        "The window at the center of the region changed. Restore its position before continuing."
    )
    .into()
}

impl Anchor {
    #[cfg(all(windows, feature = "webview-test"))]
    pub fn matches(self, target: crate::capture::Target) -> bool {
        (self.window, self.pid) == target.identity()
    }

    pub fn locate(target: LastRegion) -> Option<Self> {
        let r = target.region;
        let d = target.display;
        let center = |start: f64, extent: f64, origin: i32, length: u32| {
            if start < 0. || extent <= 0. || start + extent > 1. + 1e-9 {
                return None;
            }
            let offset = (start + extent / 2.) * f64::from(length);
            (0.0..f64::from(length)).contains(&offset).then_some(())?;
            origin.checked_add(offset.floor() as i32)
        };
        let x = center(r.x, r.width, d.x, d.width)?;
        let y = center(r.y, r.height, d.y, d.height)?;
        // 「範囲を選択」を隠した直後は OS の重なり順に自分の画面が残ることがある。
        let mut anchor = native::at((x, y))?;
        for _ in 0..4 {
            if anchor.pid != std::process::id() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            anchor = native::at((x, y))?;
        }
        (anchor.pid != std::process::id() && anchor.pid != 0).then_some(anchor)
    }

    pub fn verify(self) -> Result<()> {
        if native::at(self.point) != Some(self) {
            return Err(changed());
        }
        Ok(())
    }

    pub fn down(self, height: u32) -> Result<()> {
        self.verify()?;
        native::scroll(self, height)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    extern "C" {
        fn pasharu_scroll_down(x: i32, y: i32, window: u32, pid: u32, amount: i32) -> i32;
    }

    pub fn at(point: (i32, i32)) -> Option<Anchor> {
        let (window, pid, rect) = crate::platform::window_at(point)?;
        Some(Anchor {
            point,
            window,
            pid,
            rect,
        })
    }

    pub fn scroll(a: Anchor, height: u32) -> Result<()> {
        let delta = (height / 2).clamp(1, 600) as i32;
        let (x, y) = (a.point.0 - a.rect[0], a.point.1 - a.rect[1]);
        match unsafe { pasharu_scroll_down(x, y, a.window, a.pid, delta) } {
            0 => Ok(()),
            1 => Err(tr!(
                "自動で動かすには「プライバシーとセキュリティ」→「アクセシビリティ」で pasharu を許可してください。手動の「追加」も使えます",
                "To scroll automatically, allow pasharu in Privacy & Security → Accessibility. You can also scroll manually and click Add."
            ).into()),
            _ => Err(tr!("スクロールできませんでした。手動で追加してください", "Couldn’t scroll. Scroll manually and click Add.").into()),
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use ::windows::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        UI::WindowsAndMessaging::{
            GetAncestor, GetWindowRect, GetWindowThreadProcessId, PostMessageW, WindowFromPoint, GA_ROOT,
            WHEEL_DELTA, WM_MOUSEWHEEL,
        },
    };

    fn hit(point: (i32, i32)) -> Option<(Anchor, HWND)> {
        let (x, y) = point;
        let mut pid = 0;
        let mut r = RECT::default();
        unsafe {
            let child = WindowFromPoint(POINT { x, y });
            let root = GetAncestor(child, GA_ROOT);
            GetWindowThreadProcessId(root, Some(&mut pid));
            GetWindowRect(root, &mut r).ok()?;
            Some((
                Anchor {
                    point,
                    window: root.0 as usize as u32,
                    pid,
                    rect: [r.left, r.top, r.right, r.bottom],
                },
                child,
            ))
        }
    }

    pub fn at(point: (i32, i32)) -> Option<Anchor> {
        hit(point).map(|(a, _)| a)
    }

    pub fn scroll(a: Anchor, height: u32) -> Result<()> {
        let (_, child) = hit(a.point).filter(|(now, _)| *now == a).ok_or_else(changed)?;
        let (x, y) = a.point;
        let position = (i16::try_from(x)? as u16 as u32) | ((i16::try_from(y)? as u32) << 16);
        let notches = (height / 340).clamp(1, 3);
        let delta = (-(WHEEL_DELTA as i32 * notches as i32)) as u16;
        unsafe {
            PostMessageW(
                Some(child),
                WM_MOUSEWHEEL,
                WPARAM(usize::from(delta) << 16),
                LPARAM(position as isize),
            )
        }
        .map_err(|_| {
            tr!(
                "スクロールできませんでした。手動で追加してください",
                "Couldn’t scroll. Scroll manually and click Add."
            )
            .into()
        })
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod native {
    use super::*;
    pub fn at(_: (i32, i32)) -> Option<Anchor> {
        None
    }
    pub fn scroll(_: Anchor, _: u32) -> Result<()> {
        Err(changed())
    }
}
