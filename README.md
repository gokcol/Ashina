<img src="packaging/branding/MyPDF-calico-v2.png" width="112" alt="Ashina calico cat editing a PDF">

# Ashina PDF Reader & Editor

Read, edit, annotate and sign PDFs on macOS and Windows. Ashina runs on your computer and works without an account. Compare revisions, fill forms, search scans with offline OCR or automate repetitive work across a folder of PDFs.

[Latest desktop release and Mac download](https://github.com/gokcol/Ashina/releases/latest) · [Microsoft Store](https://apps.microsoft.com/detail/9MXR0WLW42XT) · [Feature guide](FEATURES.md) · [Screenshots](#screenshots)

## Get Ashina

- **Mac** — Download the notarized DMG from the [latest release](https://github.com/gokcol/Ashina/releases/latest). Quit Ashina and copy it to Applications. For future updates choose **Ashina → Check for Updates…**. Copies from 3.2.5 and earlier need this one manual update.
- **Windows** — Install [Ashina PDF Editor from the Microsoft Store](https://apps.microsoft.com/detail/9MXR0WLW42XT). The Store manages updates. Standalone x64 and ARM64 downloads are on hold pending publisher signing. Earlier downloads may be unsigned.
- **Android** — [Get the signed ARM64 APK](https://github.com/gokcol/Ashina/releases/tag/android-v1.1.1) for Android 9 or later. See the [Android guide](android/README.md) for mobile features.

## Desktop changelog

These notes follow the source on this branch. Check the [latest published release](https://github.com/gokcol/Ashina/releases/latest) for available downloads. Store updates appear after certification.

<!-- desktop-notes:start -->
### Ashina 4.0.9

- Choose Edit → Insert → Link, then click a word or drag across an area to link it to a website, an email address or another page in the PDF.
- The Edit toolbar now groups Text, Table, Image, Link, Header & Footer and Watermark under Insert. Redact stays beside it.
- Open Forms → Fields to add a text field, check box, radio button, dropdown, list box or button. Image, date and signature fields stay on the toolbar.
- Use Forms → Manage form to set the tab order, import or export form data, clear values or flatten fields. Each group of actions has its own section.
- Restored missing tooltips for Edit → Insert → Text, Annotate → Highlight and Annotate → Pen.
<!-- desktop-notes:end -->

[Full changelog](changelog.json) · [Release history](https://github.com/gokcol/Ashina/releases) · [Update settings](#app-updates-and-release-notes)

## Working with PDFs

- Check redactions before sharing. Signature details distinguish an intact document from a trusted signer.
- On supported Parallels desktops, Ashina uses hardware acceleration and can fall back to software rendering. [Windows build notes](docs/windows-arm64.md)
- In **Read**, the selection menu stays closer to the text when there’s room to drag both blue handles.
- Ashina saves reading positions with fewer disk writes. Text previews use less memory at high zoom.
- Saving checks again for changes made in other apps. Recovery tracks rapid undo and redo, and signing preserves fields and comments stored in separate lists.
- Open **Help & tutorials** while editing a PDF. Return to the same page with your edits intact.
- Read **What’s New** offline, copy the version and build from **About**, or opt in to a quiet daily update check.
- Choose **View → Document Recovery** to revisit earlier copies. Closing the recovery window keeps them available without repeating the reminder on every launch.
- In **Digital Sign** and **Quick Sign**, drag a new signature preview with a mouse or finger, or nudge it with the arrow keys. Choose **✓** to sign a copy or **×** to cancel.
- Choose **Sign → Request signature** to preview a field. Keep “Sign here”, change it or clear it. Confirm the position, then save and share the PDF.
- In the Microsoft Store edition, open **☰ → Help → Check for Updates…** to reach Ashina’s Store listing even if the check fails.
- Toolbar icons show a single tooltip with a shortcut or hint. Windows menus fit more commands on screen while keeping the same button height for mouse and touch.
- Hover over a shortened filename in **Open Recent** to see the full path in one tooltip.
- **Place** and **Cancel** stay in position while **Edit → Insert → Table** checks the page for tables.
- In **Draw**, snap connectors to shapes, adjust Bézier curves and double-click a line to add a label. Choose **Follow path** to bend the text along a curve. Calibrate a known distance to measure a drawing.
- Preview a text or image watermark in front of or behind page content without moving the controls.
- Search across a tab group or all open PDFs. Use **File → Save All** to save changes across tabs.
- Compare edits with the last saved version or preview recovery copies before restoring them.
- Check **Document health** for missing required fields and unresolved comments before sharing.

- Open a fixed XFA form to see its PDF pages. On supported dynamic forms, **Text view** shows questions and saved answers. Choose **PDF pages** to check the original layout.
- In **Edit**, click an existing image and drag it. The image follows its outline. Adjust opacity, blur and borders as often as you like before saving. If an image is invisible at 0% opacity, select it in the image list and raise its opacity before saving.

- Close **Settings** with the X at the top right. In **Appearance → Document tabs**, tap − or + or type a new tab limit.
- On Windows and supported Macs, Ashina detects touchscreen hardware at startup and keeps your preferred toolbar spacing.
- The [Microsoft Store edition](https://apps.microsoft.com/detail/9MXR0WLW42XT) opens Ashina’s product page in the Store app when an update is available.

- **Edit** preserves more of the spacing in aligned numbers and indented lines. Ashina checks for edits that would move nearby text or remove other page content.
- Ashina reuses images that appear on multiple pages to speed up **reading and exporting**. It limits how much memory those images can use. [See the test results](docs/reliability-3.8.1.md).
- **Draw → Eraser** starts in **Ink** mode. Choose **Objects** in the inspector to erase whole lines, arrows and shapes. Release to erase the drawings highlighted in red. Press Esc to cancel or Undo to restore a whole swipe.
- Select a shape in **Draw** and adjust **Corners** in the inspector. Set it to **0%** for sharp corners.
- Thick outlines now join cleanly at all corners on the page and in drawing previews.
- **Edit** now finds text in PDFs that define fonts once for several pages, including documents created with dompdf.
- On Windows, open **☰** beside Home or press **F10**. Choose **Show menu bar** to keep the full row visible. **Alt+F** still opens File directly.
- Go to **Home → Settings → Appearance** to choose your visual style, colors and light or dark mode.
- Open **Home → Performance** to compare the memory used by each PDF, inspect a five-minute trend and see how much memory goes to fonts, thumbnails and other caches. [How to read the charts](docs/reliability-3.7.2.md#updated-performance-view-after-372)

- In the **Pages** sidebar, use the arrows beside the page count, or click a thumbnail and press ↑/↓ or Page Up/Page Down. You can step through a spread or grid one page at a time.
- In **Draw**, select a closed shape and choose **Fill → Gradient**. Click the ends of the bar to choose their colors. Click anywhere between them to add up to two more colors. Drag an intermediate marker to move it, click it to remove it, or right-click or hold it to change its color. You can also reverse the colors or adjust the angle.

<details>
<summary>Earlier desktop versions</summary>

Version **3.1.1**, Mac build **244**, is [available for macOS and Windows](https://github.com/gokcol/Ashina/releases/tag/v3.1.1). It adds threaded review comments, voice notes, revision tools, sharing cleanup and smoother editing, with fixes that keep the note inspector open and position popovers beside their markers. See the [complete feature guide](FEATURES.md) for workflows, platform support and compatibility limits; the guide is also attached to the release. The 3.1 line now enters a feature freeze focused on reliability and performance.

Version **3.1.0**, Mac build **235**, adds reliable annotation manipulation, font controls for annotation text, and a visual stamp designer with border templates, colors and transparency. It includes configurable touch controls, customizable Home, polished Settings and About, A4 page sizing, image fitting, OCR, table editing, metadata and saving improvements. [Downloads and full release notes](https://github.com/gokcol/Ashina/releases/tag/v3.1.0).

[Ashina on the Microsoft Store](https://apps.microsoft.com/detail/9MXR0WLW42XT) is the Windows x64 edition. It uses the name **Ashina PDF Editor** and updates through the same Store listing.

Version **2.4.2**, Mac build **212**, fixes Save and autosave rejecting text boxes that look correct on screen. PDF annotation text now uses the editor’s layout engine and preserves visible overflow without shrinking text. Includes the file insertion and image editing improvements from 2.4.1. [Downloads](https://github.com/gokcol/Ashina/releases/tag/v2.4.2).

Version **2.3.1**, Mac build **203**, is [available for Mac and Windows](https://github.com/gokcol/Ashina/releases/tag/v2.3.1). Windows now includes offline OCR with bundled English, Turkish and German models. On both platforms, choose all pages, the current page or a custom range, then review and copy recognized text in a results window. OCR preserves the scan's appearance and adds searchable text; save the PDF to keep it.

Version **2.3.0**, Mac build **202**, is available for Mac and Windows. Detected tables retain their columns, merged cells and text positions during editing, and cell properties are easier to use. Text properties now group font family/style, compact size controls, alignment and color without redundant controls. Windows includes native print preview, improved scrolling and display scaling. The Microsoft Store package uses standard app-data virtualization and no longer requests the rejected `unvirtualizedResources` capability.

Version **2.2.1**, Mac build **200**, adds **Area Highlight** at the end of Annotate → More: drag a translucent rectangle without snapping to text. Underline, Squiggly, Strikeout and Table are now grouped in More. It retains the compact Home screen, reading-resume labels, highlighted search results and thumbnail following from 2.2. **Comfortable spacing is optional; Compact remains the default.**

Version **2.1.7**, build **196**, adds touchscreen scrolling in Read mode, with two-finger pan and pinch navigation across document tools. It reduces disk writes during scrolling, avoids unnecessary cache sorting and reuses decoded font outlines during text indexing. Window dragging from the header, logo and Ashina text uses consistent behavior and contextual cursors. Settings and reading positions remain saved after navigation settles and on normal close. Available for Mac and Windows.

Version **2.1.6**, build **194**, improves copying PDF text and images into other apps. Text copies with font, size, bold/italic and color formatting, and overlapping paint passes used to simulate bold no longer produce repeated lines. Damaged Latin ligature mappings can be recovered when an exact matching font is available locally. After dragging a text selection and releasing the mouse, Shift-click extends it from the original anchor within the page. Image copies retain their bitmap clipboard data. Available for Mac and Windows.

Version **2.1.5**, build **192**, adds a one-click clear button inside the document search box. The X appears when text is entered, clears the query and matching highlights, and keeps the field focused for the next search. Match-case and whole-word settings are preserved. Available for Mac and Windows.

Version **2.1.4**, build **190**, improves annotation clarity at reduced zoom, remembers each stamp/checkmark/ink-signature size, and expands thumbnail page selection and context actions, including copying pages between open PDFs. Thumbnail navigation preserves reading history, and page exports protect unfinished edits. The duplicate Find toolbar icon is removed; document search remains in the Search sidebar and on ⌘F/Ctrl+F. Existing settings and saved artwork are retained.

Version **2.1.3**, build **187**, improves PDFs with nonembedded fonts: installed substitutes restore Turkish and other supported glyphs, with consistent font resolution across viewing, thumbnails, text geometry and exports. A font-engine correction prevents duplicate glyph names from displaying the wrong letter. Mac review bundles stay out of Finder’s Open With menu, and a targeted maintenance command tidies old Ashina registrations without deleting apps or user data.

Version **2.1.2**, build **183**, fixes on-page typing in upright added text boxes and keeps the page editor synchronized with the properties panel. Rotated or mirrored text boxes keep their appearance and remain editable in the properties panel. Text-box backgrounds now offer compact White, light yellow, light blue and Mint presets alongside the custom color picker. The existing opacity control adjusts text and background together.

Version **2.1.1**, build **181**, adds sharper accent sliders and clearer number fields, including a live head-size slider for lines and arrows. Property panels reserve space for their scrollbars, and start/end head menus fit narrow panels. Open Recent in File and the Open hover menu lists the last 10 PDFs newest first on Mac and Windows, returning an already-open file to its existing tab and group.

Version **2.1.0**, build **177**, adds vector-sharp digital signatures, editable tables and compact drawing controls. Tables support movable or embedded placement, bordered-table detection, cell editing, row/column sizing, five templates, merge/split, spreadsheet paste and fitting row heights to contents.

Hover over **Line**, **Arrow**, **Rectangle** or **Ellipse** to choose a variation. Lines and arrows offer independent start/end heads and size controls; drawing properties include live previews and pattern fills. Annotate includes Pen, squiggly underlines, notes and bookmarks from selected text. Edit selects supported text and images automatically while preserving the chosen mode. A compact Export ribbon groups Word, Text, Markdown and Image; advanced options stay in the side panel. **Open** has a hover menu for Open, Save and Save As, Compare Documents is in Tools, and application menus have contextual icons.

Version **2.0.0**, build **166**, fixed Repeat on pages with a window-sized thumbnail grid, click-to-select destinations, Select all/Clear, synchronized page ranges and previews loaded as you scroll. The source page is skipped and one Undo removes all copies.

Version **2.0.0** also adds a compact reusable-style manager with previews, purpose filters, custom-style editing and two protected built-in styles. Color controls offer standard swatches and a tidy RGB/hex picker without expanding the surrounding interface. Settings sub-tabs are easier to distinguish, and recovery restores edits made to signed PDFs while preserving signed revisions and retaining failed copies for retry.

Version **1.6.0** adds Graphite, Glacier and Calico visual styles, three icon-color options, and grouped signature settings. Digital signing, signature removal and undo/redo preserve the reading position and keep page images visible while updating. Page reordering also retains its thumbnails. Version **1.5.2** fixes copying embedded signature images, pasting signatures into the ink-signature creator, and deleting active text boxes. Version **1.5.1** fixes tab dragging in normal Mac windows, keeping window movement separate from document reordering. Version 1.5.0 adds compact document tabs with drag reordering, searchable overflow, contextual actions and named tab groups. About now credits Orhan Gökçöl. Version 1.4.1 moved workflow tools into the Tools menu and distinguished same-name signing certificates with IDs and expiry details. Version 1.4 added nearby text-style matching, optional table/baseline guides, equal object spacing and sizes, document templates, local batch processing, and sharing-copy cleanup. New text boxes fit one line and grow or shrink with their contents. Native Rust, local files, no WebViews. Published **Mac app for Apple Silicon** and **Windows x64 and ARM64 installer** downloads are available from [Releases](https://github.com/gokcol/Ashina/releases).

</details>

> Ashina is provided as is, without warranty of any kind. Keep copies of important documents and use it at your own risk.

## Automations

Open **Tools → Automations** and choose a script by name to preview a copy of your PDF. Star your favorites in **Script Library** to put them first. **Quick Batch** handles up to 50 PDFs. **Record Workflow** turns supported edits into a reusable script. In **Script Editor**, combine visual steps with Rhai, ask for values at run time and test with breakpoints. See the [workflow guide](docs/automations.md) and [function reference](docs/script-functions.md).

## Document properties

Choose **File → Document Properties…** on Mac or Windows (also available through Find a Tool). Edit title, author, subject, keywords, creator and producer, then click **Apply** and save the PDF. Clear a field to remove it. Changes support Undo/Redo and keep the PDF Info dictionary and XMP metadata synchronized. Creation and modification dates, PDF version, page count, current page size, protection status and existing XMP can be inspected; applying edits updates the modification date automatically. Signed documents are read-only here.

## OCR (Mac and Windows)

On Mac, choose **Edit PDF → Recognize Text…** in the system menu bar. On Windows, choose **Scan & OCR → Recognize Text…**. Choose all pages, the current page, or a range such as `1-3, 5, 8`. Recognition adds an invisible searchable text layer; the scan keeps its appearance. The results window shows recognized text by page, with Copy and Show page in PDF actions. Save the PDF to retain the layer. Pages that already contain text are skipped.

Windows OCR runs locally using bundled Tesseract and English, Turkish and German models, with no download or account needed. Mac uses Apple Vision. Quick Batch also supports OCR on both platforms. Cancel recognition to leave the document unchanged.

## New in 1.4

- **Add text → Match surrounding text** explicitly copies the nearest text's size, color and a matching installed font. Unavailable fonts use an installed substitute. It affects the new block, not surrounding page content. **Fit height to text** starts at one line, grows for wrapping/newlines and shrinks after deletion; resizing manually keeps your chosen minimum height.
- **Workflow Settings → Snap to detected table edges and text baselines** enables page-content guides. Object movement also requires the ribbon's existing Snap toggle. Added text uses the setting directly; hold Option/Alt while moving it to bypass guides. Scanned table lines are not detected. Guides are local and never change the PDF.
- **Select multiple objects → right inspector** offers equal horizontal/vertical gaps and Same width/height/size. Size matching uses the first selected object in document order, preserving centers. An arrangement that would exceed the page is rejected. Each action is one Undo step.
- **Tools menu** groups Document Templates, Automations, Prepare Copy for Sharing and Workflow Settings in a pull-down menu, without an extra icon row. These commands are also available through Find a Tool.
- **Document Templates** (Tools menu or Find a Tool) saves a local reusable copy with pages, forms, placed artwork and the current Add text style. Templates can be renamed or deleted. **New copy** opens an unsaved document; the library template remains unchanged. Signed/encrypted documents must first be made into an editable unsigned copy.
- **Automations → Quick Batch** combines on-device OCR (Mac and Windows), compression, bottom-center page numbering and text watermarks for up to 50 saved PDFs. Preview one of the selected files, then choose a different output folder. Inputs and existing outputs are never overwritten. Files are processed sequentially, with per-file results and cancellation between operations. OCR also supports cancellation during recognition. Windows also includes offline OCR.
- **Prepare for sharing** is available in Export, Tools and Find a Tool. All three open the same cleanup dialog; see the sharing-copy section below.

All three copy workflows work locally. Batch recipes, placement preferences and templates are saved in Ashina's application data folder alongside, without replacing, existing settings and artwork.

## Screenshots

Taken from the running app on macOS, with made-up sample documents (`cargo run --release --example demo_docs -- <folder>` creates them).

**Compare Documents** shows both versions side by side. Compare words, page images or both, then step through the highlighted changes.

![Compare Documents showing two versions of a service agreement side by side](docs/screenshots/compare.png)

**Fill with my details:** your saved name, company, email and phone go into the empty fields that ask for them, after a look at what goes where.

![The Fill with my details dialog over a supplier registration form](docs/screenshots/my-details.png)

**Forms, in the dark theme:** the filled form with its fields listed in tab order on the right.

![A filled supplier registration form in Forms mode, dark theme](docs/screenshots/forms-dark.png)

**Annotate:** highlight, underline and strike out text; every mark is listed on the left and its colour, opacity and stroke are on the right.

![A quarterly report with a highlight, an underline and a strike-through](docs/screenshots/annotate.png)

**Home:** open or drop files, start a common task, and pick up recent documents.

![The Home screen with tools and recent documents](docs/screenshots/home.png)

- **Home:** Open/drop PDFs, create a blank PDF, launch common tools, and browse local Recents and Favorites with page previews.
- **Edit:** type directly on blank or existing pages; click existing text to edit it in place; explicitly select a rectangle to edit several lines while retaining their layout; replace, reposition, resize and delete existing page-level images.
- **Forms:** build forms with text, check box, radio, dropdown, list box, button, image, date and signature fields; detect fields on paper-style forms; fill, clear, flatten, set tab order, and import or export data as FDF, XFDF or CSV.
- **Export:** PNG/JPEG ↔ PDF; PDF ↔ Markdown, text and Word `.docx` using text-oriented conversion.
- **Everyday:** print, an outline sidebar, clickable links, password-protected PDFs, reducing file size, recognizing the text of scans (OCR), and watermarks.
- **SVG:** Annotate → Stamps → Saved → SVG code; paste code, preview, save and place. Select placed artwork to move, resize, rotate, recolor or edit its SVG source.
- **Context menus:** icon-led commands match the clicked text, drawing, stamp, image or empty page. Transform, Style and Arrange groups keep object menus compact. Right-click inside a live text editor preserves the selected characters for Cut, Copy, Paste and Delete. Locked objects and read-only documents keep their editing restrictions.
- **Smarter selection:** with Select active in Edit, click supported base-PDF text or images to reach the appropriate editing controls. Draw and Annotate select managed artwork without switching into Edit. Read mode keeps text-selection behavior. After dragging and releasing a text selection, hold Shift and click to extend it from the original anchor on that page. Copy (⌘C/Ctrl+C) supplies rich text with a plain-text alternative; the receiving app controls how that formatting is pasted. **Select Behind** cycles overlapping artwork at the clicked point.
- **Reusable styles:** copy/paste appearance from the object menu or save a named style in the inspector. Text styles apply to selected characters, or the whole block when there is no selection; drawings copy appearance without copying position or content. Settings → Reusable styles provides previews, search, type/purpose filters, and compact editors with visual stroke choices. Rename, duplicate, edit or delete custom styles, with Undo for deletion. Review outline (drawing) and Document heading (text) are protected built-ins; use Customize a copy to personalize them. Existing customized samples remain user styles. Saved-style edits do not change existing PDF objects.
- **Persistent groups:** select multiple artwork objects and choose **Arrange → Group objects**. Selecting a member selects its group; copies have independent group identities. Ungroup is available in the same menu. Groups survive saving/reopening in Ashina.
- **Direct transforms:** drag the rotation handle above a selected drawing/image; hold Shift for 15° steps. Crop image layers directly on the page, with corner handles and percentage controls; Enter accepts and Escape cancels. Each gesture is one Undo step.
- **Workspace:** File → Workspace controls restoring file-backed tabs, page positions, zoom and panels on startup. **Reopen Closed Tab** (⇧⌘T) restores the most recently closed file. Unsaved documents remain handled separately by Document Recovery.
- **Tab settings** are under **Settings → Appearance → Document tabs**. Choose a maximum of 1–64 open tabs across all groups (default 32). At ten tabs, Ashina suggests grouping once. Optionally turn on **Close inactive saved tabs after** and enter a whole number of days from 1 upward. This is off by default. Active tabs, unsaved work and files that have changed on disk stay open. Closing a tab leaves the file on disk. See the [3.6.7 test report](docs/reliability-3.6.7.md).
- **Document tabs and groups:** Tabs shrink to fit and show scroll arrows when needed. The compact **down arrow** searches the current group's filenames and folders and lets you close individual files. Drag tabs to reorder them; right-click for file location, close, reopen, and **Move to Group…** actions. Right-click anywhere in the tab strip to switch, create, rename or remove working sets such as Work. The current named group appears in small bold text below the arrow; Ungrouped adds no label. Each group remembers its tab order and active document; Ctrl+Tab stays within that group. Removing a group moves its documents to **Ungrouped** without closing them. Bulk closing affects only the current group and keeps the normal save prompts.
- **Review:** click a note to read its conversation in the right panel, with author names, dates, replies and Resolve/Reopen. File → Review Comments also provides author/color/status filters, PDF/CSV summaries and review-file exchange. Saved PDFs include standard reply annotations with author names, dates and thread links for compatible readers. Ashina reloads supported reply changes on its own unchanged parent comments; unsupported or externally altered parent annotations remain preserved as foreign PDF objects.
- **Navigation:** edit bookmarks and page-label sections from the outline sidebar or File menu. Renaming bookmarks retains existing destinations and zoom. Undo/Redo jumps to the affected page and briefly outlines changed artwork.
- **Artwork workflow:** Paste shows a movable preview; click to place or press Escape to cancel. **Edit → Paste in Original Position** (⇧⌘V) preserves the source placement.
- **Crop and restore:** select an image layer → **Crop image…** in the right inspector. Drag the crop corners, keep the aspect ratio, adjust percentage edges, trim white/transparent margins, or restore the full original. Pixels are retained in the PDF; cropping is not redaction.
- **Objects:** the existing **Marks** sidebar now has artwork thumbnails, editable names, visibility, locking and stacking controls. **Repeat on pages…** previews a chosen page range and adds all copies as one Undo step. These tools operate on Ashina artwork layers; use **Copy region** to turn base-PDF artwork into one first.
- **Find a tool:** ⌘K (Ctrl+K on Windows) opens searchable tools with aliases such as “transparent,” “crop,” and “merge.” **View → Document History** browses Undo/Redo states for the current session. **View → Show / Hide Editing Guides** controls selection outlines without changing the saved PDF; unselected base images show an outline only on hover.
- Create a document with **Open → New Blank PDF** or **File → New Blank PDF** (⌘N/Ctrl+N). To insert a page into the current document, choose **Pages → Blank Page**.

## Private translation (1.2.0)

Select text and right-click **Translate selected text**. For a whole page, click **Translate** in the toolbar, then **Translate page** at the top of the right panel. **Edit → Translation** also opens these tools. Results appear in the right panel beside the PDF, with an expandable original, language selectors, Copy, and cancellation. Translation leaves the PDF unchanged until you explicitly choose **Attach translation as note**. This creates an undoable note beside the selected text (or a page note for a whole-page translation); save the PDF to keep it. The note opens immediately in the right panel. Click its speech-bubble icon later to read, edit, or copy the full translation, including after reopening the PDF. Note edits support Undo/Redo. It never replaces the original text. Changing the document, page, or unrelated committed edits discards the previous result.

On **macOS 26 or later**, translation uses Apple's installed on-device models. Choose **Download languages…** when a pair is missing; only this download step opens a native consent window. Translation requests cannot request downloads and have no cloud fallback. **Read scanned page** uses local OCR without modifying the PDF. Earlier supported macOS versions can still use the PDF editor, but cannot use this translation backend.

On **Windows x64 and ARM64**, translation uses a bundled native **CTranslate2 + SentencePiece** runtime, without Python or a web service. Initial offline packs cover **English ↔ Turkish, German, French and Spanish**. These are direct pairs; other combinations are reported as unsupported. Downloading a pack is an explicit action and checks its pinned size and SHA-256 hash. After installation, inference loads only local models. See [the native translation runtime](native/translation-ct2/README.md) for model sources, licenses, build and test instructions.

Use **Add / manage languages** to browse the provider's supported languages and keep favorites at the top of the menus. Language preferences and downloaded models are stored locally. Original and translated text stay in memory unless you explicitly attach the result as a note or copy it; Ashina saves no separate translation history and sends no document content to a server. Copy places the result on the system clipboard only when requested. Apple may collect language and usage metrics, but not the original or translated text. See the [privacy policy](PRIVACY.md).

In **Edit**, click existing text or an image to change it in place. Use **Insert** for **Text**, **Table**, **Image**, **Link**, **Header & Footer** and **Watermark**. **Redact** stays on the toolbar.

Drag inside a text box to move it. Hold **Shift** while dragging to select characters. Drag a side handle to adjust the width. The height follows the lines. The properties panel provides rotation controls, including **±15°** and Reset. Click outside or press **⌘Return** to finish the current edit. Click again to start the next edit. Undo/Redo restores text and position together. Unsupported PDF text structures leave the original content unchanged.

Every edit is undoable. Selected drawing properties stay in the right inspector, keeping the page and selection handles unobstructed. Rotate by **±90°**, enter an arbitrary angle, or **flip horizontally/vertically**. Changes apply immediately, support Undo/Redo, and survive saving.

To reuse an image of your handwriting, see [Ink signatures](#ink-signatures).

**Export → Multiple pages per sheet…** (also in the macOS File menu) creates a fresh PDF with grid presets from 1×1 through 4×4, or custom grids up to 8×8. Set the sheet size/orientation, four margins, spacing, optional source-edge trimming, headers/footers with `{page}` and `{pages}` sheet numbers, and a text watermark with angle and opacity. The preview shows each output sheet. Text and drawings stay vector-based; annotation and form appearances become page content, and digital signatures remain only in the original. Unsupported annotations without saved appearances are reported instead of silently omitted. Source trimming clips content, so it is not redaction. Existing files are never replaced.

Save named **export presets** in this dialog to reuse sheet dimensions, grid, margins, trimming, headers/footers and watermark settings. Presets are local; page ranges stay specific to the current document.

**Save As…** lets you keep the original by choosing another filename. Word/Markdown conversion does not reconstruct complex layouts, and existing-text editing has font/object compatibility limits. See [milestone 6 results](MILESTONE6_RESULTS.md) and [milestone 5 compatibility limits](MILESTONE5_RESULTS.md).


A native Rust desktop PDF viewer and annotation/signing editor, macOS first and portable to Windows. The interface uses egui/eframe and winit, with Metal on macOS and DirectX 12 on Windows. The interface runs without a WebView or browser. A small, separate Rust interpreter handles supported [JavaScript form rules](docs/form-javascript.md).

Milestone 1 adds document tabs, a continuous page canvas, lazy thumbnails, Unicode text search with positioned highlights, page navigation, fit modes and zoom, native Open/Save dialogs, drag and drop, and macOS menus. Each tab retains its page, scroll position, zoom and search query during the session. Parsing, indexing, search and PDF rasterization run on background threads.

Milestone 2 adds a digital identity manager, personal certificate creation, authenticated `.p12`/`.pfx` import and encrypted export, public-certificate inspection, native macOS Keychain identity selection, visible/invisible approval signatures, and offline validation. Signature appearance supports a page rectangle, identity name, reason, location, and reusable artwork.

Milestone 3 adds highlights, underlines, strikeouts, pen strokes, notes, Unicode text boxes, shapes, lines/arrows, symbols, stamps, drawn/typed visual signatures, and a local PNG/JPEG/SVG asset library. Select, move, resize, rotate, style, duplicate or delete your annotations; Undo/Redo tracks document edits. Saved annotations use standard PDF subtypes and appearance streams.

Milestone 4 adds a thumbnail page organizer with drag reordering, multi-selection and page ranges, blank/PDF insertion, deletion, extraction, multi-file merging, splitting every N pages, clockwise/counterclockwise rotation, and crop margins with a live preview and reset. Page changes and annotations share one Undo/Redo history. Rendering and text search refresh after each page transaction.

Ashina’s compact interface combines dark document tabs, a grouped annotation ribbon, and a right-hand library that can float over the document. **Annotate → Stamps** opens a searchable panel containing built-in vector artwork and 26 standard stamps, including solid directional arrows, double/elbow arrows, chevrons, colored checks and crosses, stars, warnings, information symbols and stamps. Select an item and click the page, or drag the item from the panel straight onto the page (a faint preview shows where it lands). **Select** reveals the inspector. Drag any of the four round corner handles to resize: symbols, stamps, drawings and imported artwork keep their proportions, and shapes do too with Shift. The pointer is an open hand over a movable mark and a closed hand while moving it. Your existing saved artwork remains available. Each stamp, checkmark and saved ink signature remembers its last explicitly chosen size across launches. Drag its corners or edit its width/height to set the next placement size. Sizes are stored in PDF points, independent of zoom; smaller pages fit the artwork proportionally without forgetting its preferred size. Reduced views keep annotation text wrapping and spacing stable, smooth convex shape edges, and filter image artwork for its displayed resolution. Saved Ashina image appearances also use smooth display filtering in locked PDFs, without rewriting the original file or changing explicit image-filtering settings.

**Dock and taskbar shortcuts:** on macOS, right-click Ashina in the Dock to switch between open PDFs, with tab groups in compact submenus and recent PDFs kept separately. On Windows, the taskbar Jump List shows group headings, recent PDFs, and Open/New tasks within the space Windows allows. Selecting an already-open PDF activates its existing tab and group. No extra toolbar icons are added.

**Insert files:** drag files onto Ashina or choose **File → Insert Files…**. In an open PDF, images can be placed as editable artwork on the current page or inserted as new pages. PDFs, TXT, Markdown, DOCX and RTF become pages; Home creates a new PDF. Reorder the files and choose the insertion position before applying. Supported images include PNG, JPEG, BMP, SVG, TIFF (all pages), HEIC/HEIF, WebP, GIF, ICO, PNM and TGA. Animated GIF/WebP use their first frame. HEIC/HEIF uses macOS support or the installed Windows HEIF codec. DOCX and RTF require **Microsoft Word or LibreOffice**; Ashina uses Word first, then LibreOffice if available. If neither is installed, it shows a warning asking you to install one or export to PDF. No converter is downloaded. Conversion uses temporary copies; fonts/layout follow the installed application. A failed import leaves the PDF unchanged, and successful insertion supports Undo.

**Save** (⌘S / Ctrl+S) atomically updates the current file. New, imported and recovered documents ask for a destination on their first save. **Save As…** (⇧⌘S / Ctrl+Shift+S) lets you choose a name, confirms replacement through the native dialog, and adopts the chosen file as the document. Hover over the **Open** folder or tap it on a touchscreen for **Open Recent**, **New Blank PDF**, **Save** and **Save As**. Clicking the folder with a mouse opens the file chooser. An external change or read-only file stops Save with an explanation; Save As can preserve both versions. Saving preserves the exact opened bytes when there are no applied changes. Unsaved changes prompt on close. Signed/certified PDFs open protected; **Enable editing…** in the signature bar unlocks them, and every save then appends your edits after the signed bytes (see *Signed PDFs* below). New certificate signatures also append revisions while preserving earlier bytes. Page tools reject encrypted PDFs. Form fields stay with their pages: reordering moves them, deleting a page removes its fields, and inserted or pasted pages bring theirs (a clashing name gets " (2)"). Cropping hides content; it does not redact it. Existing-text editing, form filling and local conversions are available in the Edit, Forms and Export panels.

In **Pages**, click a thumbnail, use ⌘/Ctrl-click or Shift-click for multiple pages, or enter a range such as `1, 3-5`. Drag to the left/right half of a thumbnail to insert the selection before/after it, or use **Move before page**. **Insert** accepts a blank page or PDF files at a chosen position; **Merge** appends PDFs. **Copy pages** (⌘C) copies the selected pages, with their annotations. Switch to any other open PDF and choose **Paste pages** (⌘V) to insert them after its selected page (or at the end); the pasted pages become the selection, and Undo removes them. You can copy from a signed or read-only PDF too; the copies are not signed, so signature fields are left behind. **Extract** saves selected pages. **Split** exports the whole document into a fresh folder, using the interval in the right panel. **Crop** previews displayed-page margins in points and applies them to the selected pages.

## Version 1.11 updates

Version 1.11 adds local background removal for placed images, imported signature images, and saved digital-signature artwork. A transparency preview offers background color, tolerance, soft edges and optional edge-connected removal. PDF edits support Undo; signature-library changes retain the original artwork. This is intended for paper/solid backgrounds, not arbitrary photographic subject extraction.

New and existing text blocks share the right-hand inspector (font, style, size, alignment, color, position and width). Font size offers a slider, common-size dropdown, smaller/larger buttons and exact entry. Position and width also offer sliders. Preserved text regions offer first-line indentation and line spacing; spacing changes retain proportional paragraph gaps and save as real PDF text with Undo support. Selected characters receive font/style/size/color changes; surrounding text keeps its formatting. With no character selection, formatting applies to the block. Alignment remains a block setting. The redundant floating text toolbar has been removed. Mixed formatting survives alignment changes and PDF saving. For placed images and image signatures, the inspector offers live opacity, reversible blur, border color/width/style, rotation and flipping. Original image pixels are retained in Ashina metadata; blur is a visual effect, **not redaction**. Existing embedded PDF images have an appearance preview for opacity, blur and a solid border, applied to a new image with document Undo support.

Pen/signature input preserves intermediate pointer samples delivered in a single frame, and multi-touch navigation cancels pending page strokes.

A standalone **native iPad development preview** is in [ipad/README.md](ipad/README.md). It shares the Rust engine and uses SwiftUI/PDFKit/PencilKit for the device interface. It is not yet feature-equivalent to the desktop application or included in the desktop release downloads. Full parity remains the required goal in [ipad/PARITY.md](ipad/PARITY.md).

## Copy artwork that is not a separate PDF image

In **Edit**, choose **Copy region** in the Image inspector. Drag around a logo, illustration or scanned detail, preview the result and choose **Add image layer**. The copy opens in the drawing inspector with movement, resizing, rotation, flipping, background removal, opacity, blur and border controls. Everything inside the rectangle, including any text, becomes a raster image. The rest of the PDF is unchanged. Choose 150, 200 or 300 DPI (large regions are bounded to the artwork pixel limit).

To use the region elsewhere, choose **Copy image** in the preview, go to the destination page or another PDF tab, and press **⌘V / Ctrl+V**. This leaves the source page unchanged. For a region image already placed on a page, select it and use **Copy image** in the right panel or **⌘C / Ctrl+C**. Pasted copies retain their size and appearance, have independent selection and Undo, and stay editable after saving and reopening. The optional source cover is copied only if you explicitly select it together with the image.

**Cover the original area** optionally adds a separate colored rectangle behind the image. The cover stays in its original position when the copy moves; delete the cover to reveal the original. This is a removable visual cover, not redaction: the original content remains in the PDF. Copy and cover are created in one undoable edit. Read-only/signed-document editing protections still apply.

Digital signature placement has a live page preview beside a compact properties panel. A second live preview stays pinned above the scrolling appearance settings, including when no PDF is open. Font, size, style and position use compact rows; drag the font-size value, type it, or choose a common size from its dropdown. Choose **Signature Settings…** while placing a signature to adjust its appearance, then **Back to signing**. Choose **Clean Split**, **Name Fields**, **Compact** or **Ink** and set the signing language in **On the page**. Save a template and language under **Sign → Manage signatures → Digital signatures → Edit signature** to reuse them in Quick Sign. Clean Split is the default for new signatures, and Classic is available for earlier designs. **Text appearance & position → Text edge spacing** and **Image rotation & edge spacing** provide independent left, right, top and bottom insets (percentages of each content area). These settings are saved with the signature and used for Quick Sign too. The page preview is temporary; signing applies the appearance to the saved copy.

The drawing library also includes Heart, Flag, Lightbulb and Target symbols, plus Curved sweep, U-turn, Dashed, Tapered and Split arrows.

## Run the desktop viewer

```sh
# Development run with an isolated profile in target/dev-profile (see --help):
sh scripts/dev.sh
sh scripts/dev.sh --release ~/Documents/report.pdf
# Headless UI screenshots into target/ui-preview:
sh scripts/dev.sh --preview=Home,Confirmation

cargo run --locked --bin ashina
# Optional PDF paths at launch:
cargo run --locked --bin ashina -- /path/to/first.pdf /path/to/second.pdf

# Create a locally ad-hoc-signed Mac app bundle:
sh scripts/bundle-macos.sh
# Faster development package:
sh scripts/bundle-macos.sh --debug
```

Local Mac builds produce `dist/Ashina.app` with a separate preview identifier and no PDF document types. This also applies to optimized builds and custom output paths. The bundle script installs nothing. The existing `--review` and `--no-document-handlers` flags are still supported.

For distribution, use `sh scripts/release-macos.sh`. It builds the PDF-capable app in a temporary folder, signs it with a Developer ID and packages it in a signed DMG. The release script requires a notary profile and checks both the app and DMG before preparing the update feed. The installed app appears in Finder’s **Open With** menu with the *Alternate* rank. The release and rollback folders retain disk images without loose app copies.

GitHub Actions checks Windows x64 and ARM64 on every push. The [Windows build workflow](.github/workflows/windows-build.yml) produces standalone installers and portable ZIPs. See [Windows packaging and signing](docs/windows-arm64.md) for the validation and publication steps.

Run `python3 -B scripts/clean-macos-open-with.py --check` after manual packaging or installation. It checks `artifacts` and `dist` for app bundles that Finder could register as PDF editors, including renamed backups. The release script runs this read-only check automatically.

For stale **Open With** entries, preview `python3 scripts/clean-macos-open-with.py`, then add `--apply` to unregister noninstalled Ashina copies and refresh the installed app. This keeps all files and the default PDF viewer intact. Finder can rediscover loose app copies. For eligible legacy builds, `--apply --archive` verifies ZIP backups and keeps the original bytes in inactive folders with restore instructions. The archive tool skips unrecognized payloads, including modern Sparkle frameworks.

### Build storage and cleanup

Desktop and iPad development/test builds disable full debug symbols and incremental compilation. This keeps output smaller at the cost of slower rebuilds after source edits; dependency outputs are still reused. For a debugging session, opt in with `CARGO_PROFILE_DEV_DEBUG=line-tables-only` (or `CARGO_PROFILE_TEST_DEBUG=line-tables-only`). The Swift bridge shares a module cache per target/profile rather than making one for every build fingerprint.

For an install-only Mac build, create a temporary directory with `mktemp -d` and run `sh scripts/bundle-macos.sh --distribution --output "$temporary/Ashina.app"` with `temporary` set to that directory. This uses the production identifier and PDF association. Sign the app and notarize it when requested. Keep the installed copy in `/Applications` and remove the temporary staging directory after verifying installation. If you need a backup, keep the original DMG or a verified ZIP. Avoid loose `.app` backups such as `previous-installed.app`. Leave the published release and rollback intact when updating only the local installation.

Mac release packaging builds the Apple Silicon app once. On an Intel packaging host, only the icon helper is built separately for the host. `bundle-macos.sh` supports `--target` and `--output` and honors `CARGO_TARGET_DIR`. A completed release goes into `dist/release` and the previous release becomes `dist/rollback`. Signing or notarization failures preserve both existing releases. Before retiring an older rollback, the script verifies and retains its user data and recovery backups under `artifacts/preserved`, deduplicating identical backups. Keep Windows downloads and their checksums beside the Mac release.

Compiler outputs can still accumulate when dependencies, targets or toolchains change. Stop builds, inspect the cleanup preview, then apply it when needed:

```sh
python3 scripts/clean-build-output.py                 # Preview compiler outputs
python3 scripts/clean-build-output.py --reviews       # Also preview old review apps/packages
python3 scripts/clean-build-output.py --reviews --apply
python3 -B scripts/test-clean-build-output.py         # Disposable safety fixtures
python3 -B scripts/test-macos-packaging.py            # macOS packaging/failure fixtures
```

The cleanup tool retains `dist/release`, `dist/rollback`, the current `dist/Ashina.app`, current-version release download folders, `target/dev-profile`, all profile/recovery/identity data, source documents/artwork, and dependency downloads. It refuses tracked source, symlinked paths and active builds, and skips output containing unexpected personal data. It does not alter the installed app or the user's Application Support folder. Do not replace this with a blanket `rm -rf target artifacts dist` or `cargo clean`: development profiles can live under `target`. Cleanup is explicit, not run after every build.

Open with the toolbar, **File → Open**, **⌘O / Ctrl+O**, drag and drop, launch paths, **Open With → Ashina** in Finder or Explorer, or by dropping PDFs on the Dock icon. Files sent to a Ashina that is already open become tabs in its window and bring it to the front, restoring the window if minimized. Reopening an already-open file activates its existing tab. On macOS they arrive as the system's open-documents event. On Windows, the installer adds Ashina to the Open With list for .pdf when you tick that option (it never changes the default app); the app itself does not change Windows settings. A second Ashina started with a file hands the file to the open one through a small request in the data folder, then quits. Use **⌘F / Ctrl+F** for search; Enter and Shift+Enter navigate results while the search field is focused. Use the zoom menu, +/−, **⌘0 / Ctrl+0** for 100%, and Page Up/Page Down for page navigation. In Read mode, **↑ / ↓** also go to the previous/next page; text fields, dialogs and editing tools keep their own arrow-key behavior. Ctrl+Tab switches tabs. **⌘S / Ctrl+S** saves to the current file. **⇧⌘S / Ctrl+Shift+S** opens Save As. Windows has a compact menu bar with File, Edit, View, Annotate, Edit PDF, Scan & OCR, Sign, Tools, Window and Help.

The app runs viewing, annotation export, signing and validation locally. It stores local recovery snapshots of applied unsaved document changes; Home stores recent-file shortcuts locally; search queries and undo history are not stored across launches. Reusable visual assets and public identity metadata/file references are saved in `~/Library/Application Support/MyPDF` on macOS and `%LOCALAPPDATA%/MyPDF` on Windows; `MYPDF_DATA_DIR` overrides this for isolated testing. Passphrases and private keys are not saved in those catalogues. Use **Annotate** for markup and stamps, **Draw** for pen/shapes/arrows/symbols, **Edit** for PDF content, and **Saved** for reusable artwork, and **Settings → Digital IDs** for certificate identities. Visual signatures and certificate signatures are distinct features.

See [MILESTONE1_RESULTS.md](MILESTONE1_RESULTS.md), [MILESTONE2_RESULTS.md](MILESTONE2_RESULTS.md) [MILESTONE3_RESULTS.md](MILESTONE3_RESULTS.md) and [MILESTONE4_RESULTS.md](MILESTONE4_RESULTS.md), [MILESTONE5_RESULTS.md](MILESTONE5_RESULTS.md), and [MILESTONE6_RESULTS.md](MILESTONE6_RESULTS.md) for verification and limits. The implementation sequence is in [ROADMAP.md](ROADMAP.md).

## Workspace, new text and recovery

Click the house icon in the tab bar or press **⇧⌘H** to open **Home**. Outside full screen, drag the house icon, the divider beside it, or an empty part of the tab bar to move the window. Drag a document tab to reorder it.

Home includes Open Files, New Blank PDF, tool shortcuts, searchable Recents and Favorites, and first-page previews. The default order is Drop Area, Tools, Recents, then Favorites. **Customize** lets you drag sections into a new order, use up/down buttons, hide or restore sections, and restore the default layout. Layout changes are saved locally; at least one section remains visible. Returning Home keeps open tabs and pending text. The local history stores up to 50 recents and 100 favorites; clearing/removing shortcuts does not delete PDFs. Preview generation is asynchronous and memory-bounded (files above 64 MB use a document placeholder).

The top row switches **Read / Annotate / Edit / Draw / Forms / Sign / Pages / Export**. A context ribbon underneath contains the tools for that mode. The **Sign** ribbon offers **Sign in ink**, **Digital Sign**, **Quick Sign**, **Request signature** and **Manage signatures**. Finish any active text edit before signing. Esc cancels placement. Zoom, page navigation, Undo/Redo and recovery status share the footer. At narrow window widths, mode labels collapse to accessible icon buttons with tooltips.

Select a drawing by clicking it; click empty page space or the gray surround to clear its selection. Lines and arrows are selected near their strokes, rather than throughout an empty bounding rectangle. A click on existing artwork selects it even with a drawing tool armed; an in-progress polyline/polygon keeps receiving vertices until finished or canceled. The inspector stays in place to avoid shifting the page when selection clears.

**Select several marks** in Annotate or Draw: with the Select arrow, drag across empty page space to draw a rectangle, or choose **Lasso select** and draw a freeform loop. Marks whose center falls inside are selected (the same rule as Edit → Select area). Shift-click adds or removes a mark; Shift-drag adds to the selection; ⌘A/Ctrl+A selects every mark on the current page; Esc clears it. Drag inside the selection to move it, or drag a corner handle to scale it proportionally (rotated marks keep their angle; text boxes scale their font). Arrow keys nudge by 1 pt (Shift: 10 pt), and Delete/⌫ removes the selection. The inspector sets color, opacity, stroke and style for all of them, aligns their edges or centers, and duplicates or deletes them. Each move, scale, alignment, nudge or deletion is one Undo step, and a selection stays on one page.

Drawing properties update immediately: color, fill, opacity, stroke, rotation, position and size need no Apply or Reset. A continuous slider or numeric drag is one Undo step. The **Style** samples offer Solid, Dashed, Dotted, Dash-dot and Wave for native paths, shapes, arrows, pen strokes and vector symbols. Arrowheads remain solid; filled shapes retain a matching outline. Uploaded SVG/image artwork retains its own stroke structure, with its supported color/opacity/geometry properties applied live. With nothing selected, the inspector sets stroke defaults for new drawings. Style and geometry survive Save As and reopening.

## Manage signatures

Choose **Sign → Manage signatures**, or press **⌘K** on Mac or **Ctrl+K** on Windows and search for “manage signatures”. You can set up a signature with no PDF open. Managing your library leaves existing PDFs unchanged.

### Ink signatures

Use **Ink signatures** to put a visible mark on a PDF. This works without a certificate.

1. Choose **New ink signature…** or the **New signature** tile. **Draw** lets you write by hand. **From name** generates handwriting locally in a choice of styles. **Type** uses plain text and **Image** accepts an image file or a pasted picture.
2. Give it a library name, such as *Initials*, and choose **Save signature**. The name helps you find it later.
3. Select the saved signature and choose **Place signature** to position it on an editable PDF. For faster access, choose **Make default**, then **Use my default ink signature**. You can also choose a signature each time.

For a picture of your handwriting, choose **Image → Choose image…** to open a PNG or JPEG, or use **Paste image** (⌘V on Mac when a text field isn't focused). PNG transparency is preserved. **Remove background…** can remove a paper background locally.

To create and place a signature in one step, choose **New ink signature…** in the **Sign in ink** picker, then **Save & place**. Move the preview to the desired spot and click. Escape cancels placement. Drag the placed signature to move it or use its corner handles to resize it. Undo and Redo apply to the placed signature.

### Digital signatures

Use **Digital signatures** for a certificate-based signature. A saved design pairs a digital ID with the details you want on the page.

1. Choose **Create a signature** or **New signature**. For a saved design, select its card and choose **Edit signature** or **Finish setup**.
2. Choose your digital ID. If needed, create a personal ID or import a **.p12** or **.pfx** file and enter its password in the prompt. Keep the file in place for future signing. A personal ID is self-signed, so recipients may need to trust the certificate separately.
3. Under **On the PDF**, choose the template and language. Add optional handwriting or an image and choose which details appear. A note also becomes the signing reason. The preview stays visible as you edit. Changes save automatically. Choose **Done** to return to the library.
4. Use **Sign → Digital Sign** to place a box and review it before signing. To set a favorite, choose **Use for Quick Sign** in the library. The star marks the default. Select **Review options after drawing** if you prefer to review each time.

For finer control, expand **Size and spacing**, **Text appearance & position**, **Image layout** or **Image rotation & edge spacing**. Image controls depend on the selected template and artwork. **Choose from library…** also offers other saved artwork. **Manage image…** opens its ink signature controls. Removing artwork clears its references in saved designs. Deleting a digital signature design leaves the digital ID and previously signed PDFs intact.

**Digital IDs** lists the IDs Ashina can use, grouped by where they live: *On this Mac (Keychain)*, *Smart cards and USB tokens* (any card or token macOS recognises through its driver), *Files* (.p12/.pfx) and *Certificates for checking signatures*. Each shows a plain status: *Ready · valid until …*, *Ready · expires soon* (within 30 days), *Expired* or *Not available right now*, and the one Quick Sign uses carries a *Quick Sign* pill. Selecting an ID offers **Use in a new signature**, **Share certificate…** (the public .cer for people who check your signatures), **Back up…** for files, trust controls (**Trust in Ashina**, **Trust on this Mac** or **Stop trusting**) and the certificate details. **More options** keeps creating a passphrase-protected .p12 file, adding a public certificate, and choosing another keychain. Ashina discovers Keychain and token identities in the background once at launch, with an explicit Refresh action for changed stores; missing identities are marked unavailable instead of substituting another certificate. The **Trusted** tab lists the certificates Ashina trusts, kept between sessions in `trusted_certificates.json` in the data folder. Adobe Acrobat keeps its own list, so people who receive your PDFs trust your certificate in Acrobat themselves. PKCS#12 references remember only the file, alias and certificate, and still require the passphrase when signing. On Windows, the equivalent adapter uses the Current User Personal certificate store. Hardware-token compatibility depends on the installed provider; native Windows certificate signing remains a separate validation limit below.

Choose **Sign → Digital Sign** to pick a saved signature and review its settings, or **Quick Sign** to use your default. Click to place a standard box or drag to draw one. Drag the preview with your mouse or finger, or press an arrow key to move it by 1 point. Hold Shift for 10 points. Existing signature fields stay fixed. Choose **✓** to sign a copy or **×** to discard the preview.

**Digital Sign** opens the **Sign** panel after placement. Choose a saved signature and use **More options** to set a reason, location or precise coordinates for a new box. **Quick Sign** uses the signature you starred when **Use my default digital signature** is selected. If that signature is unavailable, setup explains what is missing. Keychain and token IDs may ask for authorization. File IDs prompt for a passphrase. Quick Sign opens the signed copy in a new tab and saves it next to the original as *Name-signed.pdf* (then *Name-signed 2.pdf*, …). Unsaved new documents ask for a filename.

To request another person’s signature, choose **Sign → Request signature** and click or drag on the page. Change **Signing prompt** from “Sign here” to wording such as “Auditor signature”, or clear it to leave the box blank. Drag the preview or use the arrow keys to position it. Choose **✓** or **Add field** to insert it, or **×** to cancel. Later, select the field in **Forms**, edit the prompt under **Properties** and choose **Apply changes**. The prompt is separate from the field name. Save and share the PDF yourself. Ashina does not send invitations.

Settings groups **Ink signatures**, **Digital signatures**, **Digital IDs** and **Trusted** as tabs under **Signatures**, with **Appearance** as the second main section.

**Touch drawing:** In **Draw**, click the touch icon to the left of Select to open the right-hand touch settings, then turn on **Draw with finger** to draw with one finger; leave it off to pan with one finger. Two fingers still pan and pinch to zoom. Mouse drawing is independent of this setting. In Read, Edit, or Draw with finger drawing off, hold still for about half a second to open the page context menu. **Floating toolbar** in the touch settings opens a movable palette with large tool and color buttons, stroke width, Undo, and Redo; its position can be reset from the touch panel. Finger drawing is off by default and your choice is saved locally. In Automatic mode, **Settings → Touch** appears when Ashina detects a Windows touch digitizer, finds a touch-capable Mac display or receives direct touchscreen input. When the Touch tab is hidden, **Settings → Appearance → Input mode** offers Automatic, Touch, and Mouse only. Touch targets default to Standard. Larger targets make object handles easier to grab without expanding the toolbar. You can also adjust long-press delay, stroke smoothing and gesture hints. Manual Touch mode keeps the controls accessible even when device detection is unavailable.

**Appearance:** Settings → Appearance offers visual previews for **Studio** (the default: a white workspace, blue accents and charcoal tabs), **Sage** (soft greens and warm neutrals), **Graphite**, **Glacier** and **Calico**, applied immediately without changing the toolbar layout or icon positions. Each style supports **Match System**, **Light** and **Dark**. Match System follows macOS as it changes. Style and light/dark preferences are remembered independently in `interface.json` in the data folder. **Icon colors** shows live icon previews for **Selective accents** (default), **Color families**, and **Soft duotone** (tinted tiles and filled details), independently of the visual style. Icon positions, labels, warning colors and annotation color indicators stay unchanged. Document pages, thumbnails and artwork previews retain their original colors.

**Copy and paste.**

- **Pages and thumbnails:** select several pages with Command-click (Ctrl-click on Windows), or Shift-click a range. Right-click in either the page sorter or the thumbnail sidebar for Copy, Cut, Paste before/after, Duplicate, Rotate, Extract and Delete. Copy retains the source pages and their annotations; switch to another open PDF, select an insertion page and paste. While thumbnails have focus, the usual copy/paste shortcuts act on pages. Clicking back on the document returns shortcuts to text and artwork. Finish pending text, table or form edits before copying or changing pages.
- **Read:** drag across page text to select it, ⌘A selects the page's text, and ⌘C copies it.
- **Context shortcuts:** right-click menus show available shortcuts at the right edge, beside their icons and labels. On Mac, selected page text supports **⌃⌘H** (Highlight), **⌃⌘U** (Underline), and **⌃⌘S** (Strikethrough). Selected artwork supports **⌘D** (Duplicate), **⌘G / ⇧⌘G** (Group / Ungroup), **⌥⌘C / ⌥⌘V** (Copy / Paste style), and **Delete**. On Windows use Ctrl instead of Command; markup uses Ctrl+Alt+H/U/S. With a context menu open, shortcuts act on its clicked target. Typing fields keep their usual editing keys, and locked/read-only content cannot be changed by these shortcuts.
- **Annotate and Draw:** ⌘C, ⌘X and ⌘V copy, cut and paste the selected marks onto the current page of any open PDF. Repeated pastes on the same page step aside by 12 pt.
- **Other apps:** ⌘V also pastes their content. A copied image (for example a screenshot) becomes an image mark, and copied text becomes a text box.
- In **Edit**, a pasted image becomes part of the page and pasted text opens **Add text** with the words in place. Use **Edit → Insert → Image** or the **Edit PDF → Image…** menu command to place a PNG or JPEG on the current page. Click the image in **Edit** to move, resize or replace it.

Show or hide each side panel with its toolbar button, the **View** menu or **⇧⌘L / ⇧⌘R** (Ctrl+Shift+L/R on Windows). Both panels start docked.

Select the pin in either panel to float it over the PDF. Drag its title bar to move it or either bottom corner to resize it. Select the pin again or drag the panel back to its original edge to dock it. Ashina remembers the position, size and docking choice for each side across restarts.

Select **−** to minimize a floating panel to the top toolbar. The **Navigation** button on the left shows the active tab, such as Pages or Outline. The **Inspector** button on the right follows the current tool or selection. A highlighted button means the panel is visible. Click the button to hide or restore that panel in place.

Under **Settings → Appearance → Floating panels**, choose **Soft gray** (default), **Sky**, **Mint**, **Lilac** or **Peach**. Both floating panels use the saved color in light and dark modes. A thin colored outline marks the active panel, and its shadow deepens as you move it. Docked panels keep the workspace theme.

**View → Accessible Page Text** exposes the current page’s extracted text in a selectable native text control.

Choose **Edit → Insert → Text** on any editable page, click a blank spot and type. The first line starts where you click. The right panel shows a live sample, installed font family and style, size, bold/italic, left/center/right/justified alignment and color. Drag inside the box to move it. Use the side handles to change its width. Its height follows the number of lines. Click elsewhere on the page, press **⌘Return / Ctrl+Return** or choose **Done** to apply the text and return to regular editing. To add another block, choose **Insert → Text** again. **Esc** or **Cancel** discards the uncommitted block. Saving or closing first applies pending text. Invalid or overflowing text stays open with an error.

For characters missing from the chosen font, Ashina looks for a matching installed font such as Arial Unicode, Hiragino, Apple SD Gothic Neo or Noto. Ashina shapes Arabic, Indic and Thai text and ligatures with HarfBuzz, lays out right-to-left runs in visual order and embeds only the glyphs used. Complex scripts also carry `/ActualText`, so copy and search return the logical text. Emoji and characters without any installed outline glyph are refused with a message. Existing content stays intact. Undo and Save As work as usual. Text placement respects page crop and rotation. The initial font catalogue offers installed Arial, Times New Roman, Courier New, Georgia and Verdana faces on macOS, with platform alternatives when available. New text blocks use one style. Existing area selections preserve their mixed fonts, sizes and colors where matching installed fonts are available. For horizontal Arabic, Hebrew and CJK blocks, the live preview uses the PDF writer’s shaping and line breaks. It preserves the logical text for selection and copying. Blocks over 8,192 UTF-8 bytes, layouts over 256 rows, tabs and previews exceeding the texture budget use the basic editor display. Vertical CJK runs retain their single-column preview.

Choose **Edit → Insert → Link**, then click a word or drag over an area. Choose **Web**, **Email** or **Page**, enter the destination and select **Add link**. Switch to **Read** to try it. Ashina asks before opening a web or email link. Page links jump within the same PDF.

In **Edit**, click existing text to edit it on the page. This also works on text you inserted with **Insert → Text**. A click selects just the current line, including adjacent style fragments. Choose **Done**, click outside or press **⌘Return** to apply the edit. **Esc** or **Cancel** restores the original. The right panel formats selected characters. With no characters selected, formatting applies to the block. Scanned text and text inside Form XObjects are not editable yet. You can edit individual rotated or skewed PDF runs with their original font and matrix. Multiline area editing currently supports horizontal text.

In **Edit**, drag inside a text box to move it, or hold **Shift** while dragging to select characters. Clicking still places the caret. An open-hand cursor shows where you can grab the box, and a closed hand follows the drag. Rotated or mirrored document text is edited directly on the page, with its caret and selection following the text. Use the Text panel’s Rotation angle, −15° / +15° buttons and Reset rotation controls; document text has no on-page rotation handle. Side handles resize along the text direction, including rotated text; height grows or shrinks with line breaks, wrapping and font changes while keeping the first line anchored. Text created in Edit stays in the document-editing workflow; Annotate and Draw cannot select its text layers as text-box annotations. Conversely, Edit cannot select or change annotation text boxes, comments, callouts, stamps or drawings; use Annotate or Draw for those.

**Edit → Select area**: explicitly drag a rectangle around several lines (dragging across empty page space in Edit text does the same). Text objects whose centers fall within it highlight as you drag; releasing opens one multiline text area. Original hard line breaks, indentation, baselines and paragraph gaps are retained. Glyph advances determine word gaps so split digits in dates and version numbers do not gain spaces. The right panel's **Preserve original line spacing** option can be turned off for evenly spaced lines; narrowing the box wraps long lines. Existing font, size and color spans survive local edits; new characters inherit the surrounding style. Matching installed fonts are used, so unavailable fonts and unusual glyph tracking may not reproduce exactly. Committing replaces only the selected page text and/or Ashina text boxes with one Undo step. Empty text removes the selection. Overflow keeps the draft open. If unselected text shares positioning with a selected run, include that complete line; the app rejects edits that would shift nearby text. Selection is limited to 2,000 objects/32 KB per page. While the block is open, only the selected words are hidden; table lines, boxes and backgrounds remain visible. Closing an untouched selection leaves the PDF unchanged. This is content editing; to remove content for good, use **Redact**.

**Redact** (Edit ribbon, or **Edit PDF → Redact**) works on the areas you mark. Review the saved copy before sending it.
- Drag over text or an image, or use **Find and mark** after indexing finishes. Check each page visually. Search can miss scans, unusual encodings and outlined letters.
- **Apply Redactions…** removes supported text and image content within the marks and paints the selected boxes. Overlapping comments, related form fields and associated accessibility data may be removed. Check the rest of the form and its reading order.
- Ashina checks the rewritten content and renders the result. Overlapping vector art and unsupported text can require **Flatten marked pages to images**. This loses searchable text and interactive content on those pages.
- Save a fresh copy with **Save As**. Other uses of the same source image or text on unmarked areas can remain. If Ashina reports shared content, check every occurrence and mark them all before sharing.
- **Signed PDFs** can't be redacted, because their signed revision would still hold the original.
- Check metadata, attachments, bookmarks and other pages separately. For a copy containing only visible page images, use **Export → Prepare for sharing…** with **Remove hidden content** after redacting.

**Forms** builds and fills PDF forms:

- Choose **Forms → Fields** for a text field, check box, radio button, dropdown, list box or button. **Image**, **Date** and **Signature** have their own toolbar icons. Drag on the page to set the field size or click to place it at its standard size. Fields are named as Acrobat names them (*Text1*, *Check Box1*, …). With a radio button selected, the radio tool (or **Add a button**) adds another choice to the same group.
- **Arrange:** click a field to select it, drag it to move, drag a corner handle to resize, Delete/⌫ removes it, and Esc deselects. The whole field, with its value, moves with the pointer, and the page stays on screen while it is redrawn. Each change is one Undo step.
- **Fill:** the right panel shows the selected field's **Value**. Type text, pick a date (written in the field's format, with a **Today** button), choose from a dropdown or list, tick a check box, pick a radio choice, or **Choose a picture…** for an image field. **Sign here** on an empty signature field signs it in place with your starred signature from *My Signatures* and saves a signed copy.
- **Properties:** name, tooltip, required and read-only; for text, several lines, a character limit and default text; for dates, the format (*dd.mm.yyyy*, *mm/dd/yyyy*, *yyyy-mm-dd*, *d mmmm yyyy*, …); for check boxes and radio buttons, the export value, default state and mark (check, cross, circle or square); for dropdowns and list boxes, the choices, their order, a default and whether people may type their own value; for buttons, the caption and what clicking does (clear the form, print, or open a web page). Text size, alignment, text, border and fill colors complete the look. **Apply changes** applies them together.
- **Layouts** places whole structures at once: choose one, adjust it in a small dialog with a live picture, then drag its area on the page (or click for the standard size). A **Table** has columns with a title, a kind (text, number, check box, date, or dropdown with its choices) and a relative width, any number of rows, an optional header row and grid lines; each cell is a field named after its column and row (*Item 1*, *Quantity 1*, …). **Labeled fields** puts a label and a field on each line (a label with *date* gets a date field, *signature* a signature field). **Checklist** puts a check box before each item, **Choice group** a question with radio-button answers side by side or one below another, and **Signature block** a name, date and signature field for each signer. Lines and labels become part of the page; the fields work like any other, and one Undo removes the whole layout.
- **Detect fields** finds where a paper-style form expects answers: blanks of underscores or dots, lines to write on, empty boxes and text areas, and box characters such as ☐. Each field is named after its label, and labels such as *Date*, *Tarih* or *Signature*, *İmza* make date and signature fields.
- **Forms → Manage form** groups actions that affect the whole form.
  - Choose **Order by rows** or **Order by columns** to set the tab order on each page. **Show tab order numbers** labels each field with its position.
  - **Export data…** saves values as FDF, XFDF or CSV. CSV puts field names in the first row for spreadsheets. **Import data…** matches fields by name, accepts choice labels and *yes/true/1* for check boxes, and reports unknown fields and rejected values.
  - **Clear** restores default values. **Flatten** makes values part of the page and keeps empty signature fields available for signing. Both ask for confirmation.
- **My details** keeps your name, email, phone, company, job title, address, country and website, entered once and stored on this computer only (`my_details.json` in the data folder). **Fill with my details…** finds the empty fields that ask for them, by field name or tooltip in English or Turkish (*Name*, *Adı Soyadı*, *E-posta*, *Cep Telefonu*, *Şirket*, …), plus date fields called *Date* or *Tarih*, which get today's date. It shows what goes where, with a tick to leave any out, then fills them as one Undo step. Fields about someone else (*Father's name*, *Anne Adı*, *Emergency contact*) and other dates (*Date of birth*, *Start date*) are left alone. First and last names come from the full name when not given separately. The first time, it asks for your details.

**Interactive forms.** Choose a field in **Forms**, edit its **Value** and select **Apply value**. Ashina checks the input, recalculates dependent fields in the PDF's calculation order and redraws the formatted amounts. One Undo restores the previous values. If validation fails, you can correct the draft. Only a [restricted subset of field JavaScript](docs/form-javascript.md) runs. Opening a document never runs its scripts.

These tools are also in **Edit PDF → Form**. Fields are standard AcroForm fields with their appearances drawn in, so Acrobat, Preview and browsers show them as designed. Ashina recognizes Acrobat date formats and image fields. Fields work on landscape and upside-down pages too, including portrait pages turned with a rotation setting: their appearance turns with the page so it reads upright.

**XFA forms** open in view-only mode on desktop. Fixed forms show the original PDF pages. Supported dynamic forms open in **Text view** so you can read questions and saved answers even when the PDF contains a placeholder. Switch to **PDF pages** in Read or Forms to check the original. [See preview limitations](docs/form-javascript.md#viewing-xfa-forms).

**Flatten PDF…** (Export panel, or **Edit PDF → Flatten PDF…**) turns every page into an image at 150, 200 or 300 dpi. Annotations, pasted images and form fields are burned in, and document scripts and form definitions are removed, so nothing can be edited or selected any more. Page sizes and rotation are kept, and the flattened PDF can still be **digitally signed**. Already-signed PDFs are not flattened, since that would break their signatures; flatten first, then sign.

**Print… (Ctrl+P on Windows, ⌘P on Mac)** — File menu or the printer button next to Save — prints the document as it looks now, including annotations and form values. On Windows, Ashina opens its own print preview with the selected printer's paper size and margins. Browse with **Previous page / Next page**, use **Printer and page settings…** to choose a printer, orientation, page range and driver-managed copies, then return to the preview and click **Print** to send the job. Cancelling either dialog sends nothing. Large pages shrink to fit the printable area. Windows prints rendered pages at up to 300 dpi without depending on the default PDF reader; output from virtual PDF printers therefore contains page images. Mac uses the system print panel and preview.

The left panel's tabs are icons: **Pages**, **Outline**, **Search** and **Marks**, named when you point at them.

**Outline** is a sidebar tab next to Pages: the document's headings (bookmarks), indented by level with their page numbers. Click one to go there; the section you are reading is highlighted. Documents without an outline say so.

**Links** in a PDF work in Read: a link to another page goes there, and a web or email link asks before opening your browser or mail app, showing the address. In the other modes, ⌘-click follows a link, so tools keep working over it. Scripts and links to files are never followed.

**Password-protected PDFs** ask for their password when opened (a wrong one is simply asked again); a **Protected** label shows in the footer, and every copy you save keeps the password. **File → Protect with Password…** saves a copy that opens only with a password you choose (AES-256, the strongest PDF protection; anyone with the password can print, copy and edit). **File → Remove Password…** saves a copy that opens without one; the original keeps its password. Signed PDFs are not protected here, since that would break their signatures. For editable PDFs that require a password and use AES for streams, strings and metadata, recovery copies retain PDF encryption. Other protected PDFs have automatic recovery disabled. Save those changes explicitly.

Open **File → Reduce File Size…** or use the **Export** panel. Choose **High quality** (about 200 dpi), **Balanced** (150 dpi, the default), **Compact** (100 dpi), **Extra compact** (80 dpi) or **Smallest file** (60 dpi). These figures are approximate for a full-page A4 scan. The last two levels can make fine print in scans harder to read. Text and vector graphics stay sharp.

The dialog calculates the size of the selected copy in memory. Compare the current size, compressed size and savings before choosing **Reduce**. A ≈ mark indicates that encryption can slightly change the final size. If that quality offers no savings, Reduce stays disabled. **Cancel** leaves your document unchanged. After applying a reduction, use **Undo** to revert it or **Save As** to keep a separate copy.

**Recognize Text…** (Edit PDF on Mac, Scan & OCR on Windows, the Export panel, or the button under an empty search) makes scanned pages searchable. Choose all pages, the current page or a custom range. Mac uses Apple Vision; Windows includes Tesseract with English, Turkish and German models. Recognition runs locally and leaves pages that already contain text unchanged. The results window shows the recognized text for review and copying. The PDF keeps its appearance and gains an invisible text layer for search, selection and copy; save it to retain that layer. Recognition supports progress and cancellation.

**Tools → Compare Documents…** opens two versions side by side. Choose open tabs or files. The active document starts as the newer version. Select **Text**, **Visual** or **Combined** in the chooser or change the mode in the comparison toolbar.

- **Text** compares words. Changed words are amber, removals red and additions green. For word-level comparison of scanned pages, run Recognize Text first.
- **Visual** compares page images locally, including scans, visible signatures, illustrations and layout changes. No OCR is required. With unequal page counts, Ashina uses page previews to align matching pages around insertions and removals. Very different documents can fall back to matching by position.
- **Combined** lists word edits together with visible changes. The list groups visual differences within a changed word with that word.

Click a change in the right panel, click its highlighted region or press ↑ and ↓ to step through the results. **Swap sides** reverses the comparison. **Done** returns to your document. Visual comparison samples up to 144 dpi with a maximum long edge of 1,800 pixels. Small color differences and fine detail can be missed. It compares rendered appearances, so use signature verification to check a signature’s validity.


**Zen mode** (⇧⌘F, the sunrise button at the right of the toolbar, or **View → Zen Mode**) is for reading: the window goes full screen and only the pages remain. The page number appears briefly when it changes; the arrow keys and Space turn pages, and links still work. Move the pointer to the bottom for previous/next-page controls and Leave Zen, or to the top for a small exit bar. Esc or ⇧⌘F also leaves Zen. Your mode and window size come back as they were.

Choose **Edit → Insert → Watermark** or **Edit PDF → Watermark…** to place text such as *CONFIDENTIAL*, *DRAFT* or *COPY*, or a PNG/JPEG image, across the middle of each page. Choose the colour, a size that fits the page or a fixed one, the opacity, the angle (45°, 0°, 90°, −45° or any other) and placement in front of or behind the page content. Apply the watermark to all pages or a range and check the page preview. Text watermarks use any script and stay searchable. **Remove watermarks** in the same dialog takes off every watermark Ashina added, even after later edits, leaving headers and footers alone.

Choose **Edit → Insert → Header & Footer** or **Edit PDF → Header and Footer** in the menu bar to add selectable text to the page margins.

- **Add Page Numbers…** offers the formats *1*, *Page 1*, *Page 1 of n*, *1 of n*, *1/n* and *- 1 -*, with a start number.
- **Add Bates Numbers…** combines a prefix, a zero-padded number (start and digits) and a suffix.
- **Add Text…** takes any text. A clock menu offers recently used text, and **Field** inserts the page number, page count, date or file name.

For every kind, you choose all pages or a range, the position (top or bottom; left, center or right), margins in millimetres, and the font, style, size and color. The preview shows the result on any page. Text in any script works, and stamps are marked as pagination artifacts. **Remove Page Numbers…** and **Remove All Text** remove only what Ashina added, even after later edits; Undo restores them. Recent text and each kind's last layout are remembered in `header_footer.json` in the data folder.

Autosave queues a private recovery copy after 5 seconds without a committed change, or after 30 seconds of continued edits. Serialization and disk I/O run on one background worker. The footer distinguishes pending autosave from a completed recovery copy. Originals are never overwritten. These recovery copies are separate from explicit **Save** and do not mark a document as saved.

On launch, **Document Recovery** opens only for copies Ashina hasn't shown before. Close the window to keep them for later. **View → Document Recovery** lists all available copies, including ones you've seen. A new recovery copy of the same PDF prompts again. Copies from older versions may appear once after upgrading.

Restored documents are unsaved tabs. Recovery of an unlocked signed PDF restores editing and preserves its signed bytes for subsequent incremental saves. A failed restore remains listed for retry, including failures while loading the recovered tab. Saving or explicitly discarding a tab clears its recovery copy. A copy claimed by another running instance is excluded. Storage uses atomic same-directory replacement, file synchronization, SHA-256 validation and restrictive macOS file permissions. Corrupt records remain on disk with an explanation.

**Signed PDFs.** A signed document shows a signature bar under the ribbon, with the signer and the overall result. Click a signature on the page, the bar's **Signature panel** button, or the footer's *Signed PDF* pill to open the **Signatures** panel. Each signature lists as *Rev. N: Signed by …* with an Acrobat-style verdict (**VALID**, validity **UNKNOWN**, or **INVALID**) explained in three points (integrity since signing, signer identity, and the source of the signing time), plus details: signing time, key algorithm, signer, issuer, certificate validity dates, and the field and page (click to jump). The actions are **Add to trusted certificates** (kept between sessions), **Show certificate**, **Export certificate…** (.cer), **View signed version** (opens exactly the bytes that were signed, in a new tab), and **Remove signature…**.

Signed files are protected by default because rewriting a file breaks its signatures' byte ranges. **Enable editing…** unlocks normal editing after a confirmation. When no active digital signatures remain, the signature banner and signed-status badge are hidden. Removing the last signature closes its panel; choosing a tool or selecting an object returns to its properties. **Sign → Document signatures** still opens the details and editing controls. Saving then appends your changes as an incremental update after the signed bytes, so each signature still verifies for the revision it signed, and readers report that the document changed after signing. **Remove signature…** removes the signature and its box when Ashina placed it directly on the page. It clears signatures from pre-existing form fields so those fields can be signed again. Other signatures stay valid, the removal can be undone, and saving writes a new file while preserving the original. Signing an unlocked document appends both your edits and the new signature. Recovery copies of an unlocked signed document are written the same incremental way.

The footer distinguishes **Saved**, **Unsaved changes**, **Saving…** and **Recovery copy saved**. A recovery copy does not replace an explicit save. The signing panel shows certificate expiry and fingerprint, and explains that later edits change the signed revision.

Recovery lives under `~/Library/Application Support/MyPDF/recovery` (or `MYPDF_DATA_DIR/recovery`). Ordinary copies contain PDF content and source path metadata. Protected copies use a generic name and encrypted PDF bytes. Choose **Restore** and enter your password to open one. Restricted files can require the owner password. Limits are 256 MB per PDF and 2 GB per running session. Recovery restores the latest completed snapshot. Changes in open editors, undo history and work after that snapshot may be lost.

## Page layouts and reading positions

New PDFs open in **Continuous** view at **Fit width**, using the first page as a reference. Scrolling between paper sizes keeps the zoom steady. Choose **Fit width** from the zoom menu in the bottom bar to fit the current page or spread while keeping your reading position. Opening, closing or resizing a fixed panel adjusts the fit. Floating panels leave it unchanged. Choose the **Page layout** icon beside the zoom controls to switch views.

- **Continuous**, **Single page** and **Facing pages** remain available. **Horizontal** places pages in a strip from left to right. Swipe sideways or use the arrow keys. A vertical mouse wheel moves through the strip when the page fits vertically.
- **Book** shows two pages with a shaded binding. Choose left-to-right or right-to-left reading and a separate cover. At Fit page, swipe, drag from an outer edge or use the arrow keys. Choose **Read in full screen** for Zen mode.
- **Settings → Appearance → Reading → Animate page turns** enables a paper curl for Book, Single page and Horizontal. It starts off. When enabled, use the wheel or swipe to turn one page at a time at Fit page. Zoom in to pan freely.
- **Grid** fits 1, 2, 4, 6, 8, 12 or 16 pages on screen. **Auto** chooses a grid for the available window. In Read, double-click a page to enlarge it and press Esc to return. Previous and Next move one group at a time.

Ashina saves each file’s reading position, zoom, layout and panel visibility locally. To reopen a file in the default layout while keeping its page, clear **Remember layout for this PDF**. Reading positions are independent of Recents and tied to the file path. Option/Alt + Left/Right retraces page jumps.

## Drawing, stamps and Mac dialogs

PDFs with nonembedded fonts use installed substitutes for the standard serif, sans-serif and monospace families. Named and regional CID font fallbacks also use available local fonts, including the appropriate face inside a font collection. Rendering, search geometry and export previews share this resolver. Embedded fonts and the PDF's text positions remain unchanged. Coverage depends on the installed fonts and valid character mappings; substitution cannot reconstruct missing encodings or shaping omitted by the original PDF.

Pinch over the document to zoom in or out (10–600%). Zoom keeps the PDF point under the pointer anchored; the interface stays the same size. During the gesture, the existing page image scales immediately and a sharper render follows after a short pause. Pinching over a panel does not zoom the document.

**Draw** includes Pen, Polyline, Polygon, Rectangle, Ellipse, Line, Arrow and Double arrow. For polylines and polygons, click to add vertices, then double-click near the last vertex or press Return to finish. Backspace removes the last vertex; Esc cancels. Saved paths are standard PDF PolyLine/Polygon/Line annotations with appearance streams and remain movable, resizable, rotatable and editable in Ashina. Return commits one undoable change. Finish or cancel a pending shape before saving/closing.

The property panel has a color palette, custom colors, opacity, stroke presets and a collapsible **Position & size** section. The multicolor ring opens a compact grid of 24 standard colors; **More colors…** offers fixed-width RGB and hex controls in the same popup; it occupies the existing color well, with no extra row. This shared control is used for text, drawings, fills, signatures, form fields, image tools, headers, footers and watermarks. Signature backgrounds offer a custom fill and optional frame in the existing background tile; redaction boxes also accept a custom color. Settings uses rounded primary tabs and smaller underlined signature sub-tabs to distinguish the two levels. SVG color can be overridden without discarding its editable source. Raster artwork keeps its original colors. All artwork supports movement, scaling, rotation and opacity. The right-hand inspector keeps properties, rotation and flipping, alignment, Duplicate and Delete together, leaving the document canvas clear. Drag line/arrow endpoints to reshape them, and hold Shift to constrain their angle or the movement axis. Pink guides indicate alignment to other objects or page edges/centers while dragging follows the pointer smoothly. Alignment applies on release; hold Command/Ctrl to bypass it. Option/Alt-drag duplicates a single object or group in one Undo step.

**Annotate → Stamps** (or any asset panel’s Stamps tab) has a prominent **Standard / Custom** switch, plus **Favorites** and **Recent** shortcuts. The 26 standard stamps include Approved, Not Approved, Draft, Final, Void, For Comment, Completed, Confidential, public-release labels, checks/crosses and Witness/Initial Here/Sign Here. Wide labels use a full-width gallery card. The **collection-and-pencil** icon at the right of the collection icons opens on hover or click with **Add artwork** and **Manage collection**. Manage collection lets you reorder items by dragging or using arrows, show/hide items, and restore the original defaults for each category; save applies the changes and Cancel leaves the library unchanged. Arrows, Symbols and Stamps each include 15 additional items, hidden until enabled. Existing artwork stays visible and in its original order by default. **Add artwork** offers: paste SVG, build an external LLM prompt, import SVG/PNG/JPEG, or add a visual signature. Use a saved card’s pencil button to rename it, set its folder/tags/favorite status, change its collection, edit SVG source or replace its artwork. Search also matches folders and tags; a folder filter narrows the gallery. Right-click any stamp and choose **Create custom variant** to make an editable copy. New or imported stamps switch the gallery to Custom automatically. Duplicate and Remove controls sit below each saved card; **Undo removal** restores the most recently removed item during that session. Library updates affect future placements; marks already in documents keep their own content. A placed object’s **Change this placed copy** action affects only that document. Use the inspector’s **Save to library → Update library asset** action explicitly to reuse the changed artwork. Standard artwork is saved as a new custom asset so the built-in original stays available. The Saved collection includes all custom assets. Old libraries load without migration or loss.

**Create with prompt…** opens SVG Studio’s prompt builder. Describe the stamp and choose **Copy prompt**, run the prompt externally in your chosen LLM, and paste its response into SVG source. **Use SVG from pasted answer** strips surrounding prose/Markdown and validates the SVG. Review the preview, adjust the code/name, and save to the Stamps collection. Ashina makes no LLM requests and stores no API credentials. Static vector SVGs up to 256 KB are supported; unsupported active/external content produces an error.

Confirmation dialogs use rounded cards and full-width actions, with a blue primary action. Return chooses the safe default; Esc cancels. Closing a changed PDF offers **Save PDF…**, **Don’t Save**, or **Cancel**. Open and Save pickers remain native macOS system dialogs. Save and Close apply pending new text first; a failed text edit keeps the document open.

## Milestone 0: PDF editing and digital-signature proof

The harness proves PDF rendering, actual existing-text replacement, self-signed certificate creation, PKCS#12 (.p12/.pfx) signing, and signing through an opaque macOS Keychain key handle. Generated PDFs are checked with independent Poppler and OpenSSL tools.

The milestone 0 run passed 30 proof checks and 11 integration tests. Final PKCS#12, PFX and Keychain outputs were also inspected in Acrobat, which accepted their signed content and reported the expected unknown trust for self-signed IDs. See [MILESTONE0_RESULTS.md](MILESTONE0_RESULTS.md) for the observed limits and the signing-format restriction.

## Build and reproduce the proof

Requirements: Rust 1.93+, a TrueType font with Turkish characters, and Poppler/OpenSSL command-line tools for the independent proof. The application commands use Rust libraries; external tools are used only for verification.

```sh
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --bin mypdf-milestone0 -- prove --out artifacts/proof-001 --keychain
cargo run --locked --example annotation_proof -- artifacts/annotations-001
cargo run --locked --example signing_proof -- artifacts/signing-001 --keychain
```

Use a fresh output directory on every proof run. Outputs never overwrite existing files. On macOS the fixture uses the installed Arial font; use `--font /path/to/font.ttf` to select another font. The font is embedded in generated test PDFs and is not included in this source tree.

The Keychain proof creates a separate temporary test store, imports a generated identity, rediscovers it, signs using `SecKeyCreateSignature`, then deletes the store. It snapshots, restores, and compares the Keychain search list. It does not change trusted roots or use your personal signing identity. Run without `--keychain` on other platforms.

## Commands

```sh
# Create, inspect, and render the synthetic PDF.
cargo run --bin mypdf-milestone0 -- fixture artifacts/example.pdf
cargo run --bin mypdf-milestone0 -- text artifacts/example.pdf --page 1
cargo run --bin mypdf-milestone0 -- render artifacts/example.pdf artifacts/example-render

# Replace one complete existing text run in the page content.
cargo run --bin mypdf-milestone0 -- edit artifacts/example.pdf artifacts/example-edited.pdf \
  --find 'Invoice total: 1250.00 EUR' --replace 'Invoice total: 1450.00 EUR'

# Create a personal self-signed RSA identity; passphrase is prompted securely.
cargo run --bin mypdf-milestone0 -- create-id artifacts/personal.p12 --name 'Your Name'
# Add --ecdsa to generate a P-256 identity instead.

# Prepare an UNSIGNED copy for the currently verified PDF signing format.
cargo run --bin mypdf-milestone0 -- prepare-signing input.pdf artifacts/prepared.pdf

# Sign with a .p12 or .pfx identity; passphrase is prompted securely.
cargo run --bin mypdf-milestone0 -- sign-p12 artifacts/prepared.pdf artifacts/signed.pdf \
  --identity artifacts/personal.p12 --field Signature1

# Inspect offline integrity and trust separately.
cargo run --bin mypdf-milestone0 -- verify artifacts/signed.pdf

# macOS: inspect identity metadata, then select a signing identity explicitly.
cargo run --bin mypdf-milestone0 -- keychain-list
cargo run --bin mypdf-milestone0 -- sign-keychain artifacts/prepared.pdf artifacts/keychain-signed.pdf \
  --sha256 CERTIFICATE_SHA256_FROM_LIST --field KeychainSignature
```

For automation, identity commands accept `--password-file` instead of a prompt. Passwords are never accepted as command-line arguments. Protect such files yourself. `--alias` selects an identity in a PKCS#12 file containing multiple identities. `--keychain` selects a specific macOS store. Private-key export is not used by the Keychain signer.

## App updates and release notes

When preparing a desktop version, add its entry to the top of `changelog.json` and run `python3 -B scripts/release-notes.py --sync-readme`. The desktop checks verify that the README matches the same entry used for GitHub and Microsoft Store notes. Download links follow the published release independently of work on this branch.

On Mac, open **Help → Help & tutorials** while reading or editing a PDF. The **Ashina** menu contains **About Ashina**, **What’s New**, **Check for Updates…** and **Settings…** (⌘,). The Mac App Store edition offers **Open Mac App Store** for updates. On Windows, find help, release notes, updates and About together under **☰ → Help**.

Choose **Help → Video tutorials** to open lessons for your current task in your browser. In Draw, for example, you’ll see the [drawing tutorials](https://ashina.gokcol.online/#drawing). From Home, the [video library](https://ashina.gokcol.online/#tutorials) opens at Getting started. You can also press ⌘K on Mac or Ctrl+K on Windows and search for **Video tutorials**. The written guide works offline.

Open **What’s New** to read this version’s highlights or expand earlier releases offline. **About Ashina** lets you copy the version and build for support. Where available, **Star on GitHub** or **Rate on Microsoft Store** opens the project or review page. Giving feedback is optional.

Use **Check for Updates…** to check manually. On supported editions, automatic checks are off by default. If you enable them, Ashina checks at most once every 24 hours, including failed attempts. A small badge signals an available update. You can dismiss it and keep working. If a check fails, you can retry manually.

- **Direct downloads** check [GitHub releases](https://github.com/gokcol/Ashina/releases). Windows opens the release page so you can review the download. On Mac, Sparkle verifies the signed feed, download and app signature. Installing and relaunching follows the normal save and quit process.
- **Microsoft Store** installations check and update through the [Microsoft Store](https://apps.microsoft.com/detail/9MXR0WLW42XT). Sideloaded Windows packages without Store eligibility cannot check for Store updates.
- **Mac App Store** installations use Apple’s update service. On either Store, your system settings control automatic installation.

### Mac update signing

Published Mac builds through 3.2.5 trust the previous Sparkle key. Install 3.2.6 or later manually from the [GitHub releases](https://github.com/gokcol/Ashina/releases) page. Quit Ashina and replace it in Applications. Future updates can then use **Check for Updates…**. The daily check remains optional.

1. Run `sh scripts/macos-update-feed.sh --preflight` on the signing Mac before packaging. It checks access to the Sparkle key under the Keychain account `Ashina` and matches it against `SUPublicEDKey` in `packaging/Info.plist`. The release script also runs this check automatically.
2. Run `sh scripts/release-macos.sh` with the Developer ID and notary profile configured. It signs the app and installer and generates `appcast-v2.xml` from the final DMG and shared changelog. The release script checks the file lengths, download URL, version and build, and uses CryptoKit to verify both signatures before promoting the release.
3. Attach the notarized DMG, its checksum, **appcast-v2.xml** and **appcast.xml** to the GitHub release before marking it latest. The old URL serves a byte-for-byte copy of `packaging/legacy-appcast.xml`, the last feed signed with the previous key. Keep both assets available on every latest release. The build scripts do not upload anything.
4. Download the published feed and DMG and verify them offline with `python3 -B scripts/verify-macos-update.py appcast-v2.xml Ashina-X.Y.Z.dmg packaging/Info.plist` from that release's checkout.

The pinned Sparkle tools come from `scripts/prepare-sparkle.sh`. The signing wrapper uses the Keychain-trusted `generate_keys` tool. It deletes its private temporary export before passing the key to the signer on standard input. Keep an encrypted backup off the signing Mac with its passphrase stored separately. After a migration, restore the same key with Sparkle’s `generate_keys --account Ashina -f` from a protected temporary file, remove the temporary file and run the preflight again. Never upload a private key or its backup. A different key requires another manual install for existing users.

`changelog.json` is the shared source for GitHub, Store and Sparkle notes. Keep development changes in `unreleased`. When preparing a release, move the completed changes into a new `releases` entry matching the application version and clear those unreleased entries. Prepend a matching summary to [the offline highlights](src/desktop/updates/highlights.json) and tag platform-specific items with their audience. Use the desktop version from the first release entry when generating the publication text.

```sh
VERSION=$(python3 -c 'import json; print(json.load(open("changelog.json", encoding="utf-8"))["releases"][0]["version"])')
python3 -B scripts/release-notes.py --version "$VERSION" --out-dir artifacts/release-notes
```

This produces `github-release.md` and Store-ready `release-notes.txt`. The Store listing workflow generates its notes from this same file. Generation never publishes a release or submits to the Store.

## Verification boundaries

- **Rendering:** Hayro 0.8 handles the generated vector/image/Unicode/cropped/rotated corpus. Comparisons use Poppler at the same resolution and CropBox. This is a small compatibility corpus, not a universal-fidelity claim.
- **Text editing:** replaces one complete page-level `Tj`, `TJ`, `'`, or `"` run. The run keeps its font when the encoding round-trips and its embedded program has every glyph. Otherwise the run is re-set with a matched installed family and per-character fallback (subset CIDFontType2/CIDFontType0 with ToUnicode). Multiline paragraph selections can be reflowed with installed fonts while retaining style spans; single-run replacement preserves the original font when possible. Neither operation descends into Form XObjects. `TJ` replacement normalizes its internal kerning. A fresh content stream isolates other pages sharing the original stream.
- **Signing:** RSA/SHA-256 and P-256/SHA-256 are exercised independently. P-384/SHA-384 is implemented but awaits corpus testing. Output uses `ETSI.CAdES.detached` and signing-certificate binding. Full ETSI profile conformance has not been independently audited.
- **Adobe compatibility:** the candidate writer fails Acrobat byte-range validation when appending a traditional xref update to a PDF using xref streams. The app therefore accepts traditional xref inputs for signing, and provides explicit preparation of an unsigned copy. It rejects existing signed stream inputs rather than rewriting their bytes. Both signature mathematics and Adobe's document-structure validation must pass before expanding this boundary.
- **Visible signatures in Acrobat:** appearances use Acrobat's layered structure (`/FRM` with `/n0` and `/n2`), because Acrobat cannot validate a visible signature whose appearance draws an image directly ("Expected a dict object"). Incremental updates repeat the previous trailer's `/Info` and `/ID`, and signature widgets name their page. This was checked in Adobe Acrobat on a real document.
- **Identity trust.** Ashina checks the signing certificate’s validity and permitted purpose. Trust applies to the exact signing certificate you approved or a chain accepted by the operating system. An incomplete check, an untrusted signer or later edits prevent a green result for the current file. Verification is offline. Ashina does not independently establish a trusted signing time or check revocation online.
- **Keychain:** tested using a generated software identity in an isolated store. The adapter currently embeds the leaf certificate only. Complete intermediate-chain discovery, protected hardware keys and provider-specific tokens remain validation gates. The new Windows Personal-store adapter supports CNG and legacy RSA providers in source; native Windows signing has not been executed here.
- **Saving:** edits and exports publish a complete new file; existing paths are preserved. Signed documents stay protected until explicitly unlocked. After that, saves are incremental updates that are checked to keep the signed bytes and every still-applied signature valid. Preparation still rejects signed documents. Additional signatures preserve prior bytes through incremental updates.
- **Runtime:** source code is Rust, with native Apple APIs for Keychain access. Certificate generation/TLS dependencies include ring's compiled cryptographic backend. No Python, Java, browser, or WebView runtime is used.

## Source layout

| File | Responsibility |
|---|---|
| `src/bin/mypdf.rs`, `src/desktop/` | Native desktop viewer, per-tab state, canvas, controls, menus |
| `src/viewer.rs` | Portable background loading, rasterization, glyph search, exact save copies |
| `tests/viewer.rs` | Viewer worker, search geometry, Unicode, save races, signed copies |
| `src/document.rs` | Fixtures, rendering, exact text runs, encoding-safe replacement, unsigned preparation |
| `src/annotations.rs`, `src/pdf_font.rs` | Standard annotation geometry, appearance streams, embedded Unicode text and history |
| `src/assets.rs` | Bounded SVG/raster imports and atomic local asset storage |
| `src/desktop/digital.rs`, `src/desktop/editing.rs` | Native identity, signing, validation, annotation and asset UI |
| `src/identity.rs` | Personal IDs, modern encrypted PKCS#12, key/certificate binding, digest signing |
| `src/keychain.rs` | Native identity discovery and signing; isolated test-store lifecycle |
| `src/signing.rs` | Revision-preserving signing, offline evidence, detached CMS extraction |
| `src/signature_edit.rs`, `src/desktop/signatures.rs` | Signed-PDF unlock, incremental saves, signature fields, signed revisions and removal; the signature bar and details panel |
| `src/redact.rs`, `src/desktop/redaction.rs` | Glyph-level redaction with render verification, image pixel redaction, flatten; the Redact tool and Flatten dialog |
| `src/header_footer.rs`, `src/desktop/header_footer.rs` | Page numbers, Bates numbers and margin text: placement, marking, removal; the dialog |
| `src/unicode_text.rs` | Font fallback, shaping, bidi, subsetting and ToUnicode for new and edited text |
| `src/proof.rs` | Reproducible evidence and independent renderer/crypto checks |
| `tests/digital.rs`, `tests/annotations.rs` | Certificate profiles/export, rotated signatures, tampering, annotation round-trips and asset persistence |
| `tests/core.rs` | Negative cases, Unicode, shared streams, incremental revisions, save safety |

`artifacts/`, `dist/`, signing identities, and build caches are excluded from version control. Proof identities are synthetic and use the publicly known test passphrase `MyPDF-milestone0-synthetic-only`; they must never be used as personal identities. The milestone 2 proof uses the equally public test passphrase `synthetic-milestone23-password-only`.

## Dependency findings

The PKCS#12 adapter uses `p12-keystore` for modern AES-encrypted PKCS#12 and authenticated imports. It does not use underskrift's legacy PKCS#12 loader. ECDSA uses RustCrypto's prehash signing interface so a digest is signed exactly once; it does not use the candidate library's ECDSA software signer.

`vendor/underskrift` is crates.io release 0.1.4, upstream commit `17bca3c4ac49af475772678f1e9ccd35bfaaa3af`, with three narrowly scoped patches: include the claimed local signing time in PDF `/M`, and calculate trailer `/Size` from object numbers instead of counting rewritten objects, and encode Unicode signature metadata as UTF-16BE PDF strings. These are documented in `THIRD_PARTY_NOTICES.md`. Optional SVT/OpenSSL features are disabled. The `tsp` feature is enabled because upstream's verification module requires it to compile, but no timestamp service is configured.

## Code signing policy

Previously published Windows downloads may be unsigned. Starting with the 4.0.5 workflow, GitHub publication requires a verified publisher signature and timestamp on the Windows application and installer. Internal test packages can still be unsigned. SHA-256 files check download integrity. See [Windows signing setup](docs/windows-arm64.md#signing-direct-windows-releases). Mac releases require Developer ID signing and Apple notarization.

Microsoft Store packaging is available through the **Microsoft Store MSIX** workflow, using the reserved name configured in `MSIX_DISPLAY_NAME`. It packages the same native desktop app, with PDF Open With registration and standard Store-managed app data. Store mode requires the real Partner Center product identity; test mode uses a clearly marked validation identity. The unsigned `.msix` is a submission artifact, not a signed GitHub installer. Microsoft signs Store-distributed packages after certification. See [Windows Store packaging](packaging/windows/msix/README.md) for setup, validation and submission steps. [Ashina in Microsoft Store](https://apps.microsoft.com/detail/9MXR0WLW42XT); new versions become available after certification.

- **Committers and reviewers:** [gokcol](https://github.com/gokcol)
- **Approvers:** [gokcol](https://github.com/gokcol)

The maintainer approves releases before publication.

**Privacy:** Documents are processed locally; the app has no advertising, usage analytics or automatic crash-report uploads. See the [Ashina privacy policy](PRIVACY.md) for local storage, recovery copies, digital signatures, external services and deletion controls.

## License

Ashina is licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. The vendored `underskrift` signing library keeps its own BSD-2-Clause license; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).


Image Copy/Cut publishes real image pixels to the system clipboard for pasting into other apps and the signature Image tab. Ashina retains the editable objects for internal paste while that clipboard item remains current. Cut deletes only after the clipboard write succeeds; Undo restores the source. Crop, flips, rotation and opacity are included in the external image.

Keychain signing verifies the actual signature against its certificate without an additional probe signature, avoiding a second private-key authorization request. macOS may still require authorization for the actual signing operation. Existing signed PDFs with cross-reference streams remain unsupported for additional signing: they are never silently rewritten or stripped of signatures.


**Voice comments:** the existing **Comment** button opens **Text note / Voice note** on hover or click. Place a voice note, then use Record in the right panel. Recording uses the default microphone only after an explicit Record action and the system's permission; it stays local. Pause/resume, Stop & keep, discard, playback and Save audio are available. Recordings are limited to three minutes and stored as mono WAV audio. Save the PDF to retain them; other readers can extract the standard file attachment, while inline playback depends on reader support. Switching away finishes the recording; re-recording can be undone.

**Export → Prepare for sharing…** saves a separate copy. The default removes comments and creates image pages containing only the visible page appearance, excluding source metadata, attachments/voice recordings, hidden text, cropped content, interactive forms/links and prior revisions. Visible sensitive information remains and needs redaction first. Flattened copies lose text search, editing and signature validity. Turn off **Remove hidden content** for selective metadata/comment/attachment cleanup that retains searchable text; this mode explicitly warns that hidden information may remain. The source file is never overwritten.
