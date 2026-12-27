# <img src="src-tauri/icons/128x128.png" width="48" height="48" align="middle" alt=""> pasharu

[English](README.md) | [日本語](README.ja.md)

Take screenshots and record your screen on Mac and Windows. Copy a window straight into a chat, add numbered steps and callouts, or turn a screen recording into a short MP4 or GIF.

**[Download the latest release](https://github.com/yutat23/pasharu/releases/latest)** · [First screenshot](#first-screenshot) · [Record with audio](#record-with-audio) · [User guide](docs/guide.en.md)

![The Edit & copy window with a callout pointing to the Add comments switch](docs/images/editor-en.png)

## Install

Open **Assets** on the [releases page](https://github.com/yutat23/pasharu/releases/latest) and choose the file for your computer.

| Platform | Filename ending | Installation |
|---|---|---|
| Mac with Apple silicon or Intel, macOS 13 or later | `_universal.dmg` | Open the disk image and drag pasharu to Applications. |
| Windows x64 | `_x64-setup.exe` | Run the installer and follow the prompts. |

Look for the monochrome face in the Mac menu bar or the Windows notification area. Click it to start a capture or recording. The face winks when a capture succeeds.

**On your first capture on Mac**, click **Open System Settings** in History, allow pasharu to record your screen, then quit and reopen pasharu.

## First screenshot

1. Press **⌥ (Option) + 1** on Mac or **Ctrl + Alt + 1** on Windows.
2. Drag around the area you want. Adjust the edges and press **Enter**. By default, pasharu copies the screenshot and saves it in History.
3. Paste it into a chat or document with **⌘ + V** on Mac or **Ctrl + V** on Windows.

**To skip History**, click **Copy only** after selecting an area, or press **⌘ + C** on Mac or **Ctrl + C** on Windows. You can paste immediately. No preview opens.

**To copy the active window**, press **⌥ + 7** on Mac or **Ctrl + Alt + 7** on Windows. This always skips History. To pick a different window, select **Window** and **Copy only** on the capture bar, then click the highlighted window.

**To annotate before pasting**, select **Edit & copy** or press **Shift + E**. Press **N** for numbered steps, **B** for a callout, or **A** for an arrow. Click **Copy & close** to copy the finished image. The original and your edits stay out of History. To edit the image again later, choose **Save & edit** (**E**) instead.

### Default shortcuts

| Action | Mac | Windows |
|---|---|---|
| Capture a region | ⌥ + 1 | Ctrl + Alt + 1 |
| Choose a window | ⌥ + 2 | Ctrl + Alt + 2 |
| Capture the screen under the pointer | ⌥ + 3 | Ctrl + Alt + 3 |
| Capture the last region again | ⌥ + 4 | Ctrl + Alt + 4 |
| Choose what to record or stop recording | ⌥ + 5 | Ctrl + Alt + 5 |
| Start scrolling capture, add a section, or stop auto-scrolling | ⌥ + 6 | Ctrl + Alt + 6 |
| Copy the active window | ⌥ + 7 | Ctrl + Alt + 7 |
| Recapture the last window, even after moving or resizing it | ⌥ + 8 | Ctrl + Alt + 8 |
| Open History | ⌥ + H | Ctrl + Alt + H |

If a shortcut conflicts with another app, change it under **Settings → Shortcuts**.

## Language and startup

Open **Settings** from History, the menu bar, or the notification area. In History you can also press **⌘ + ,** on Mac or **Ctrl + ,** on Windows. Choose **General**, make your changes, and click **Save settings**.

- **Display language** defaults to **System default**. The app uses Japanese on a Japanese system and English otherwise. You can also select **English** or **日本語**.
- **Launch at login** is off by default. Turn it on to start pasharu when you sign in. Turn on **Hide History on startup** as well to start quietly in the background.

## Record with audio

1. Press **⌥ + 5** on Mac or **Ctrl + Alt + 5** on Windows. Drag to select an area, or choose **Window** and click the window you want to record.
2. Open **No audio** on the recording bar. Choose **Mic only**, **System only**, or **System + mic**. Leave **No audio** selected for a silent recording.
3. Click **Start recording**. Recording begins after a three-second countdown. Watch the level meters to check the sound.
4. Click **Stop** to save an MP4 in History. Use **Edit video** to cut out a pause or make a short GIF.

<img src="docs/images/recording-en.png" width="354" alt="Recording controls with microphone and system audio meters, Pause, and Stop">

Each recording starts with **No audio** selected. The first time you use the microphone, your system may ask for permission. **System audio can include notifications and sounds from apps outside the recorded area.** Recording both sources mixes them into one track.

## More things to try

- **[Record a moving window](docs/guide.en.md#record-your-screen)**. Choose **Window** on the recording bar. The recording follows that window as you move it.
- **[Capture a long page](docs/guide.en.md#capture-a-scrolling-page)**. Select the page content and click **Auto**. You can also scroll manually and click **Add**.
- **[Scan a QR code](docs/guide.en.md#scan-a-qr-code)**. Select the code and press **Q** to check and copy the contents. Links stay closed.
- **[Copy text from an image](docs/guide.en.md#choose-what-happens-after-a-capture)**. Select a region and press **T** to recognize text on your computer.
- **[Hide names and email addresses](docs/guide.en.md#redact-sensitive-information)**. Press **M** in the editor, click **Redact text…**, and select the lines to cover.
- **[Compare before and after](docs/guide.en.md#compare-two-images)**. Select two screenshots in History and click **Compare images**. Copy the side-by-side view, move the slider, or highlight changes in red.
- **[Remove audio](docs/guide.en.md#edit-a-recording)**. Open **Edit video**, clear **Keep audio**, and click **Create silent MP4**.
- **[Reduce background memory use](docs/guide.en.md#change-settings)**. In **Settings → General**, enable **Hide History on startup** and **Free memory sooner**.

## Your images and recordings

History is stored on your computer. If you usually want to skip History, choose **Copy only** or **Edit & copy** under **Settings → Screenshots**.

**Check the finished image or recording before sharing it.** History keeps the original image before redaction and the original recording with its audio. Share the image you copied or saved from the editor, or the new video you exported.

<details>
<summary>Back up History</summary>

Quit pasharu and copy the entire folder for your platform.

- Mac　`~/Library/Application Support/com.yutat23.pasharu`
- Windows　`%APPDATA%\com.yutat23.pasharu`

</details>

## Updates

Click **Check for updates** in History. Choose **Update** to install a new version and restart pasharu. If you have trouble capturing on Mac after an update, check the screen recording permission again.
