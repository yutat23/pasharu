# Using pasharu

[English](guide.en.md) | [日本語](guide.md)

You can change the [default capture shortcuts](../README.md#default-shortcuts) in **Settings → Shortcuts**. In this guide, use **Ctrl** on Windows wherever you see **⌘**, and **Alt** wherever you see **⌥**. Global shortcuts on Windows use **Ctrl + Alt** by default.

## Choose what happens after a capture

Select **Region**, **Window**, or **Full screen** on the capture bar. Drag to select a region. **Full screen** selects the display containing the bar. The blue button uses the default set under **Settings → Screenshots**. The other actions on the bar override it for a single capture.

| Key or gesture | Result |
|---|---|
| Enter or double-click the selection | Use the default action. Initially this is **Copy & save**. |
| E | Save to History and open the editor, leaving the clipboard unchanged. |
| Shift + E | Edit without saving to History, then copy the finished image. |
| ⌘C or ⌘ + Enter | Copy only. Skip History and the preview. |
| T | Extract text on your computer. Edit the result and choose **Copy & close** to copy it. |
| Q | Scan QR codes on your computer and review the contents before copying. |
| C | Copy the color under the pointer. |
| Esc | Cancel the capture. |

Hold ⌘ while clicking the blue button or double-clicking your selection to copy only. If **Capture as soon as I finish dragging** is enabled, hold ⌘ when releasing the mouse to copy only, or hold Shift to adjust the selection before capturing.

The five defaults are **Copy & save**, **Edit immediately**, **History only**, **Copy only**, and **Edit & copy**. The last region and last window each remember the action you used. Changing the default action in Settings updates both.

### Edit without saving to History

Choose **Edit & copy** on the capture bar. You can crop the image, draw arrows, or recognize and cover text. Review the result and click **Copy & close** or press ⌘C. If copying fails, you can try again in the same window.

Closing this window discards the original and your edits. Use **E** when capturing if you need autosave, export to a file, pinning, inserted images, or tools to cut out strips, rotate, and combine images.

### Capture a window

Press **⌥7** on Mac or **Ctrl + Alt + 7** on Windows to copy the active window immediately. This skips the capture bar, preview, and History, regardless of your screenshot preferences.

To choose a window, press **⌥2** on Mac or **Ctrl + Alt + 2** on Windows. During region selection, click **Window** or press Space.

- Move the pointer until you see a blue outline around the window you want. Click to capture it.
- To copy only, select **Copy only** on the bar before clicking the window. You can also ⌘-click the window or press ⌘C while it is highlighted.
- To annotate before copying, select **Edit & copy** first. To save to History and edit, select **Save & edit** or Shift-click the window.
- Click **Region** or press Space to go back to region selection. Click **Full screen** to select the entire display.

Press **⌥8** on Mac or **Ctrl + Alt + 8** on Windows to capture the same window again. pasharu follows the window when it moves or changes size. If the window is closed or minimized, the capture stops. After restarting pasharu, select a window again. The shortcut for repeating a fixed region, **⌥4** or **Ctrl + Alt + 4**, works independently.

### Set an exact region

- Drag a handle to resize the region or drag inside it to move it. Use the arrow keys to move the selection and ⌘ + arrow keys to adjust the right or bottom edge. Add Shift for 10 px steps.
- Press **W** to enter coordinates and dimensions, lock the aspect ratio, center the selection, or reuse the last size. When recording, check the output size after scaling.
- Press **⌘A** to select the whole display. You can still drag the handles to narrow the selection.
- To capture an open menu, click the arrow next to **Capture** in History and set the timer for 3, 5, or 10 seconds.

### Scan a QR code

Select the code and leave a little space around it. Press **Q** or click **QR** on the capture bar. If the image contains several codes, use the list in the upper right to choose one. **Copy & close** copies the selected text and ends the capture. Click **Close** to adjust the region.

In History, select a screenshot and click the QR icon next to Extract text. If you edited the screenshot, pasharu scans the edited image. Scanning runs on your computer. It never opens links or adds a new image to History.

### Capture a scrolling page

1. Press **⌥6** on Mac, **Ctrl + Alt + 6** on Windows, or **S** while selecting a region. Select the page content, leaving out fixed headers, scrollbars, and moving video.
2. Press **Enter** to capture the first section. Click **Auto** to scroll the window at the center of the selection. Keep the view still while pasharu works.
3. Capture stops when the page stops moving. To stop sooner, click **Stop** or press the scrolling capture shortcut again. Click **Done** to open the combined image in the editor.

**To add sections manually**, scroll down about half a screen, wait for the view to settle, and click **Add** or press the same shortcut. You can continue manually after auto-scrolling stops. If the sections don’t line up, scroll back until both sections contain a distinctive line of text or image. Click **Undo last** to remove the last section.

On Mac, automatic scrolling requires permission in **System Settings → Privacy & Security → Accessibility** in addition to screen recording access. You can add sections manually without this extra permission or when an app doesn’t respond to automatic scrolling.

Select at least 64 × 96 px. The result can be up to 16,384 px on its longest side and 32 megapixels in total. Auto-scrolling pauses after 80 additions. Click **Auto** again to continue within those limits.

## Annotate a screenshot

1. Capture with **E**. In the editor, press **C** to crop and Enter to finish cropping.
2. Press **N** and click each step in sequence. Use **X** for check marks. For a callout, press **B** and drag from the item you want to point out to where the text should go. Press **L** to magnify a detail.
3. Press **V** and drag from an empty spot, or Shift-click annotations to select more than one. Align them, space them evenly, or change shared properties such as color and line width.
4. Deselect the annotations to adjust the background, padding, rounded corners, shadow, and output size under **Image**. Press ⌘C to copy the finished image, ⌘S to save a PNG, or ⌘Shift+S to save a JPEG. Transparent areas appear white in JPEGs.

| Tool | Key | Tool | Key |
|---|---|---|---|
| Select | V | Crop | C |
| Text | T | Callout | B |
| Arrow | A | Dimension | D |
| Shape | R | Pen | P |
| Highlighter | H | Steps and stamps | N / X |
| Magnifier | L | Spotlight | S |
| Pixelate, blur, or fill | M | Erase with background color | E |
| Insert image | I | Copy color | Y |
| Cut, rotate, or combine | K | Layers | Q |

- **Position and zoom.** Toggle guides with G. Hold ⌘ while dragging to disable snapping temporarily. Use the arrow keys to nudge, or add Shift for larger steps. Hold Space and drag to pan. Press ⌘0 to fit the image.
- **Layers.** Use Q to select, lock, or hide annotations. Some redactions have visibility restrictions. Press ⌘L to lock a layer and use [ and ] to change its order.
- **Reuse annotations.** Duplicate with ⌘D or ⌥-drag. Copy selected annotations inside pasharu with ⌘Shift+C, open another image, and paste with ⌘V. Use ⌘Shift+V to insert an image from the system clipboard.
- **Insert images.** Drop one image onto the editor to place it there, or press I to choose a file, the clipboard, or a recent image. Large images are scaled to fit within 4,096 px per side and 4 megapixels. Moving them leaves the source file intact.
- **Create a new image.** Press K to cut out rows or columns, rotate, flip, or combine images. These operations use the edited appearance and keep the original in History.
- **Undo and redo.** Use ⌘Z and ⌘Shift+Z. Edits to History items save automatically. Press ? for the full shortcut list.

### Redact sensitive information

Press **M**, choose **Redact text…**, search the recognized text, and select the lines to cover. To cover an area manually, use **Solid fill**. Turn on **Cover annotations** if needed. On a uniform background, press **E** and drag over the area to match the surrounding color. The fallback is black. Use the eyedropper or a hex value to adjust the color.

Text recognition runs on your computer. Press ⌘Shift+T in History or the editor. On Windows, install text recognition for the language you need. On Apple silicon, if recognition fails, open **Get Info** for the universal app, turn off **Open using Rosetta**, and reopen pasharu.

**Use an opaque fill for sensitive text.** Check the finished image for missed lines, gaps in coverage, and details visible in magnifiers. To keep the original out of History, capture with **Shift + E**. Capturing with **E** saves the original. Your system clipboard or a clipboard manager may retain copied images.

## Compare two images

In History, select two still images using the checkboxes or ⌘-click, then click **Compare images**. A is the older image and B is the newer one. Use the center arrows to swap them. The comparison includes saved annotations and redactions. Recordings and items in Trash are excluded.

- **Side by side** aligns the top edges and uses the same scale for both images.
- **Slider** aligns the top-left corners. Drag the divider, or move it with the arrow keys by 1 px at a time. Hold Shift for 10 px steps. Home and End move it to the edges.
- **Diff** marks changed pixels in red, including areas present in just one image. It ignores color differences where both pixels are fully transparent. The comparison area is limited to 16,384 px per side and 40 megapixels.

Click **Copy comparison** or press ⌘C to copy the full comparison using the current mode and divider position. Zoom, filenames, and controls are excluded. Large results are scaled to fit within 16,384 px per side and 32 megapixels. Copying a comparison leaves History unchanged.

## Record your screen

1. Press **⌥5** on Mac, **Ctrl + Alt + 5** on Windows, or **R** while selecting a region. You can also click **Record** in History. Drag to select a region or choose **Window** or **Full screen**.
2. Choose up to 720p or 1080p, 15 or 30 fps, a pointer style, and an optional time limit. Start with 720p at 15 fps for lower CPU use. Portrait regions work too. Small regions keep their size.
3. For sound, click **No audio** and choose a source. Each new recording starts with **No audio** selected.
4. Click **Start recording**. You can cancel during the three-second countdown. Your system may ask for microphone access. Recording is in progress when the panel shows elapsed or remaining time.
5. Pause or resume from the recording panel, the Mac menu bar, or the Windows tray. Pausing stops screen and audio capture and suspends the time limit. You can assign a pause shortcut in Settings.
6. Click **Stop** or press the start shortcut again. Select the MP4 under **Recordings** in History to see its audio source.

**To record a single window**, choose **Window** or press **Space**, click the window, then click **Start recording**. The recording follows the window as you move it. Other windows in front and separate dialogs are excluded. The video keeps its initial dimensions when you resize the window. Closing or minimizing the window stops recording and saves any video captured so far. System audio still includes other apps.

**Region** and **Full screen** record fixed screen coordinates. Width and height are rounded down to even numbers and must each be at least 64 px after scaling. The selected frame rate is a maximum. Static scenes need fewer frames. On Windows the fallback for region and full-screen recording supports up to 15 fps.

### Choose an audio source

| Option | Audio in the MP4 |
|---|---|
| No audio | No audio track. The microphone stays off. |
| Mic only | The default input device picks up your voice and nearby sounds. |
| System only | Sound playing on your computer. Windows uses the default output device. |
| System + mic | The sources are mixed equally into one track. You cannot remove them separately later. |

**System audio includes sounds outside the selected region**, such as notifications. Headphones can help keep the microphone from picking up the speakers. Audio is saved as stereo AAC at 48 kHz.

The meters beside the microphone and speaker icons show the levels for the selected sources. If a meter stays still, check the default device, mute setting, and volume. Restart the recording after changing devices.

- On Mac, use pasharu.app and check microphone and screen recording access in **System Settings → Privacy & Security**. The screen recording section may also mention system audio.
- On Windows, allow microphone access for desktop apps in Settings. Recording system audio alone does not require microphone access.

### Edit a recording

- Open a recording in History. Use the left and right arrows to move by 0.1 seconds, or hold Shift for 5 seconds. You can extract a frame and edit it as a screenshot.
- Open **Edit video** and drag on the timeline, press **I** and **O** to set the start and end, or enter times in seconds. **Keep selection** trims the recording. **Remove selection** cuts out the striped interval and joins the two remaining parts. Play the result to check the cut.
- Drag on the picture to crop or redact up to 32 areas. Each redaction stays in the same place throughout the export. Cover the full path of any moving content and check the exported video.
- **Keep audio** retains the sound for the chosen intervals. Cropping and redacting the picture leave the audio intact.
- To remove the entire audio track, clear **Keep audio** and click **Create silent MP4**. This also works without any picture edits. Muting the player only affects playback.
- **Create MP4** adds a new recording to History. For clips up to 30 seconds, **Save GIF…** exports a silent looping GIF up to 800 px on the longest side and 10 fps. History retains the original recording and its audio.

## Organize History

- Press ⌘O to open a PNG or JPEG, or ⌘V to import an image from the clipboard. Drop one file into History to start editing it, or drop several to select them together. You can import up to 32 images at a time, each up to 16,384 px per side and 40 megapixels.
- Use the checkboxes or ⌘-click to select multiple items, Shift-click to select a range, or ⌘A to select everything currently shown. Press Esc to clear a multiple selection.
- **Save selected** numbers files in display order and skips existing filenames. Canceling leaves completed files in place. Choose PNG or JPEG for images. Recordings are saved as MP4.
- Add or remove favorites, move items to Trash, or restore them in batches. Permanent deletion cannot be undone.
- Press ⌘P to pin an image above other windows. You can adjust its zoom and opacity.

## Change settings

Open **Settings** from History, the menu bar, or the notification area. In History, press ⌘ + , on Mac or Ctrl + , on Windows. Click **Save settings** or press ⌘S to apply your changes. Esc closes the window and discards unsaved changes.

- **General → Display language**. Choose English, Japanese, or **System default**. The default uses Japanese on a Japanese system and English otherwise. Reopen existing editor windows to see the new language. Image names and text recognition settings stay the same.
- **General → Launch at login**. This is off by default. Turn it on to launch pasharu when you sign in to your account. On Mac, put pasharu.app in Applications and allow it under Login Items if prompted. On Windows, check **Settings → Apps → Startup** if pasharu does not launch.
- **General → Hide History on startup**. Pair this with **Launch at login** to start in the background. Press ⌥H on Mac or Ctrl + Alt + H on Windows to open History.
- **General → Free memory sooner**. Release hidden History, selection, and preview windows after about three seconds. Reopening them may take a little longer.
- **Screenshots**. Choose the default action, immediate capture after dragging, and whether to show the preview.
- **Shortcuts**. Change global shortcuts or select **Off** to disable individual actions.

[Back to the README](../README.md) · [Testing and performance notes in Japanese](verification.md)
