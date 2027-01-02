# Ashina feature guide

The Microsoft Store edition uses the name **Ashina PDF Editor**. Earlier names include **MyPDF** and **SkyPDF**. Existing documents, settings and review exchange files remain compatible.

**Release 4.0.9** · macOS (Apple silicon, build 352) · Microsoft Store (x64, 4.0.9.0)

Ashina is a native desktop PDF editor for local documents. Its main workspaces are **Read, Annotate, Edit, Draw, Forms, Sign, Pages and Export**. Contextual controls appear in the right panel; tool variations share compact menus that open on hover, click or tap.

## Open, read and navigate

- Choose **Open → New Blank PDF** to start a document. Click or tap the house icon to open Home. Outside full screen, you can drag the icon to move the window.
- Hover over a toolbar icon to see a single tooltip with its shortcut or a usage hint. In **Open Recent**, hover over a shortened filename to see the full path.
- Choose **Fit width** in the bottom zoom menu to fit the current page or spread. The view adjusts when you switch to Edit or resize a docked panel. Manual zoom stays at your chosen level.
- On Windows, use the menu button beside Home or press F10. Menus and submenus have tighter spacing between commands while preserving the height of each mouse and touch target. Choose **Show menu bar** to restore the full row. Ashina remembers the setting. Alt shortcuts such as Alt+F still open individual menus.
- Reorder tabs, use named groups and restore a workspace. Ashina suggests grouping once when you reach ten tabs.
- With several PDFs open, choose **Current document**, **Current tab group** or **All open documents** in Search. Click a result to jump to it, or use Enter and Shift+Enter to move between matches. Search uses indexed text. Locked or restricted documents may be unavailable. Scanned pages need OCR first. Ashina indicates when it reaches a search limit of 1,000 results per page or 10,000 per document.
- In **Settings → Appearance → Document tabs**, use − and + or type a limit from 1 to 64 (default 32). Optionally close inactive saved tabs after a chosen number of days. Active tabs and unsaved work stay open.
- In Read mode, right-click or long-press a word or passage. The menu stays close to the selection while leaving room for both handles. Drag the blue handles to refine the selection, then copy, translate, annotate or choose a highlight color.
- Home with file opening and drag-and-drop, tool shortcuts, recent documents, favorites and page previews.
- Customize Home section order and visibility.
- Open **Home → Performance** to see how much memory open PDFs account for. Hover or drag across **Memory trend** to inspect up to five minutes of readings. The chart refreshes every 15 seconds and clears when you close Performance.
- **Open PDFs** ranks documents by estimated memory use. The bars show each document’s PDF data and edits, indexed text and cached pages. A sleeping tab keeps your work and reading position.
- **Shared & other** shows the estimated share used by fonts, the text rendering cache, Home thumbnails, tool images and previews. **Unattributed** shows the remainder. The separate whole-app readings include PDF memory and can overlap these estimates.
- Dock or float Navigation and Inspector independently. Move, resize or minimize either floating panel to its toolbar icon. The icons follow the current tab and tool. Ashina remembers each panel’s position, size and docking choice.
- Choose a shared tint for floating panels in Settings → Appearance. Five colors adapt to light and dark modes. An outline highlights the active panel.
- Page thumbnails, bookmarks/outline, document search, page navigation and reading history. Click a thumbnail and use ↑/↓ or Page Up/Page Down to browse one page at a time, or use the arrows beside the page count.
- Fit page, fit width, zoom and distraction-free Zen mode. Vertical Continuous remains the default. Choose Horizontal, Single page, Facing pages, Book or Grid beside the zoom controls.
- Book offers a separate cover and reading in either direction. Grid fits 1, 2, 4, 6, 8, 12 or 16 pages, or chooses automatically.
- Optional page curls in Book, Single page and Horizontal are off by default. Enable **Settings → Appearance → Reading → Animate page turns**.
- Per-file reading positions and layout preferences survive clearing Recents.
- **Home → Performance → Shared & other** counts interface updates over 100 ms since launch and identifies the slowest part of the longest update. Time spent waiting inside a system dialog counts toward this measure. Background tasks and display time are excluded.
- Follow internal links and approved web or email links. JavaScript in links and document-open actions stays disabled.
- Select and copy text, including supported formatting; copy images and page regions.
- Inspect document properties, page dimensions, protection and signatures.
- Print through the native Mac print system or Windows print preview.

## Edit document content

- In **Edit**, click supported text or an image to edit it in place. Text edits retain line indentation and keep words together across style changes.
- Choose **Edit → Insert → Text**, click a blank spot and type. Select **Done** to apply the text and return to regular editing. Choose **Insert → Text** again for another block.
- Preview multiline Arabic, Hebrew and East Asian text with the PDF writer’s wrapping and alignment where supported. Missing fonts and complex layouts can affect the result.
- Font family and face, size, color, paragraph alignment and selected-character formatting.
- Move text by dragging inside its box; Shift-drag selects characters.
- Resize a text box along its text direction. Text wraps and height follows the content while font sizes stay unchanged.
- Review page overflow and likely overlaps with nearby text, pictures, fields or table lines. Choose **Fit font** to reduce the text in this block before applying the edit. Other objects and page breaks stay in place.
- Edit rotated and mirrored text in place; adjust rotation in the properties panel, including ±15° and Reset.
- First click outside finishes the current text edit; another click starts the next action.
- Match nearby text styling and save reusable styles.
- Finish pending text changes, then choose **Edit → Insert → Link**. Click a word or drag a rectangle. You can also Shift-drag to select text on a single line before choosing **Insert → Link**. Choose **Web**, **Email** or **Page**, enter the destination and confirm with **Add link**. The page artwork stays unchanged. Test the link in **Read** or use Undo to remove it.
- Use **Edit → Insert → Image** to place a new image. To replace, move, resize, rotate or delete an existing image, select it on the page or in the image list in **Edit**. The image follows its outline as you drag.
- Reapply opacity, blur and border settings from the original image until you save. At 0% opacity, select the invisible image in the list to bring it back before saving. After Save or Save As, the saved appearance becomes the starting point for new edits. Use Redact for sensitive material.
- Fit inserted images to the page proportionally. Adjust opacity, borders and blur or remove the background locally where supported.
- In **Edit → Insert → Table**, create a table or select a detected bordered table. **Place** and **Cancel** stay in position while Ashina checks the page. Edit cells, resize rows and columns, merge cells, apply templates or paste from a spreadsheet.
- Inspect and change PDF title, author, subject, keywords, creator and producer; synchronize supported Info/XMP metadata.

**Mode separation:** Edit works on document content. Annotation text boxes, comments, stamps and drawings remain annotation objects; Edit does not modify them. Text created in Edit is not an annotation text box in Annotate.

## Annotate and review

- Highlight, underline, squiggly underline, strikethrough and rectangular area highlighting.
- Annotation text boxes with font family/style, size and color.
- Text comments anchored by small page markers: click to update an open right panel, or show an editable popover beside the marker when the panel is hidden; open the right panel for the complete conversation, with author names, initials, timestamps, chronological replies, a reply composer, and Resolve/Reopen. An outside click dismisses the popover without placing another note.
- Suggest replacement wording or an insertion under Annotate → More; replacement is also available on selected text. Suggestions never rewrite the original page text.
- Voice comments under the same **Comment** menu: record locally, pause/resume, keep or discard, play back, and save audio separately.
- Voice recordings use the default microphone only after Record and system permission; each recording is limited to three minutes.
- Saved PDFs contain voice audio as standard WAV attachments. Ashina provides inline playback; playback in other readers varies.
- Callouts with visible text boxes and leaders pointing to page details.
- Review replies, author information, open/resolved status and author/status/color filtering.
- Export CSV summaries or searchable PDF summaries with numbered comments beside page previews, including long replies on continuation pages.
- Saved PDFs include standard reply annotations with author names, dates and thread links for other PDF readers. Ashina reloads supported reply changes on its own unchanged parent comments; unsupported or externally altered parent annotations are preserved as foreign PDF objects.
- Export/import Ashina review files (`.mypdf-review`) from Review actions. Includes native comments, drawings, stamps, voice recordings and replies; validates the base document, skips duplicates, and keeps conflicts as separate comments after a preview. Import is undoable. This is a Ashina exchange format, not Acrobat XFDF/FDF.
- Move annotations by dragging inside them; resize and rotate using selection controls.
- Undo/Redo for supported annotation changes, including replacement recordings.

## Draw and arrange

- Freehand pen, polylines and polygons. The eraser appears only in Draw, including on the floating touch toolbar. **Ink** trims freehand strokes. **Objects** previews drawing objects in red and removes them on release. Press Esc to cancel or Undo to restore the whole gesture. Original page artwork, text, images and locked objects stay intact.
- Revision clouds for outlining areas that need review.
- Rectangle, square, diamond, triangle, pentagon and hexagon shapes; ellipse, circle and semicircle variations.
- Choose solid, dashed, short dash, dotted, dash-dot, wavy, zigzag or cross-tick strokes. Drag the pattern preview sideways to adjust spacing. Drag up or down to change wave height or tick size. Double-click the preview to reset. Line and Arrow remember separate appearances.
- Mix start and end markers, including hollow triangles, filled circles and two dimension presets. Reverse the ends, set their colors and sizes independently, or reuse a saved style.
- Choose a straight, elbow, stepped, curved, S-shaped or custom path in the inspector. Drag a diamond to adjust a bend or curve. Round corners, flip an elbow or add and remove bends. Parallel double lines are also available.
- For a line or arrow, choose **Path → Bézier** to shape the path with round handles. **+ Point** splits the longest section. Drag a diamond to move that point or double-click it to remove it. Hold Option on Mac or Alt on Windows while dragging a handle to shape one side independently.
- With snapping on, drag an endpoint onto the edge of a closed shape to link it. Moving or resizing the shape updates the connector. Drag an end away to detach it.
- Double-click a line or arrow to add a label above, below or within the line. **Follow line** becomes **Follow path** on curves, Béziers and rounded bends. The letters follow the bend as you drag the label. Choose **Horizontal** or **Custom** for a fixed angle. Double-click the position slider to center the label.
- **Label & measurement** shows the length along the path and the angle between endpoints. Calibrate against a known distance for new measurements in that tab. Each saved measurement retains its own scale.
- Adjust **Corners** on rectangles, squares, diamonds, triangles, pentagons, hexagons, semicircles, revision clouds and closed polygons. The original vertices remain editable after saving. Set **Corners** to **0%** to undo rounding.
- Set stroke color, width and opacity. Fill shapes with a solid color, a linear gradient with two to four colors, or a hatch or dot pattern with automatic or custom spacing. Click the gradient bar to add a color. Drag an intermediate marker to move it or click it again to remove it. Right-click or hold a marker to edit its color. Adjust the angle or reverse the color order.
- Select or Lasso from one grouped tool button.
- Immediately grab a completed drawing without first clicking outside.
- Smooth dragging with alignment guides, proportional resizing, rotation/reset and flipping.
- Multi-selection, grouping, layer order, duplication, alignment, equal spacing and equal sizing.
- Repeat selected artwork on chosen pages with destination previews.
- Only the selected drawing-tool icon previews the current drawing color.

## Stamps, artwork and signatures library

- Built-in Arrows, Symbols and Stamps collections, plus Saved artwork.
- Existing artwork remains visible in its original order by default.
- Fifteen optional additions in each built-in category, hidden until enabled.
- One collection-management button opens **Add artwork** and **Manage collection**.
- Reorder items by dragging or using arrows; show/hide items per category, search/filter the manager, restore defaults, save or cancel.
- Search saved artwork by name, folder or tags; stamp favorites and recent items.
- Create custom stamp variants without changing the built-in originals.
- Edit stamp text, colors and appearance; manage custom artwork, duplicate it, or remove it with session undo.
- SVG Studio with a visual editor and source editing, text/shape controls, border templates, fill/background styling and transparency.
- Import supported artwork or paste SVG; use the prompt builder to create an external prompt and import the resulting SVG. Ashina does not send that prompt to an AI service.
- Remember the last explicitly chosen placement size for stamps and saved ink signatures.

## Touch interaction

- Automatic mode checks for a touchscreen on Windows and supported Macs at startup. A trackpad alone leaves the Touch tab hidden.
- Touch targets default to **Standard**. Choose **Large** or **Extra large** to make object handles easier to grab. The toolbar keeps the spacing you chose in Appearance.
- Settings for automatic, touch-oriented or mouse-oriented operation.
- Optional finger drawing in Draw mode.
- Long-press context actions and a contextual floating toolbar.
- Touch settings remain behind one contextual button, with parameters in the right panel.
- Mouse and keyboard remain usable alongside touch. Hardware-dependent behavior must be verified on the target device.

## Pages and document assembly

- New blank pages use A4 by default.
- Resize individual pages while keeping content at its current size.
- Insert, reorder, rotate, crop, duplicate, delete and extract pages.
- Multi-page selection, page ranges, copy/cut/paste pages and copying between documents.
- Merge PDFs or split a document into separate outputs.
- Insert supported files by drag-and-drop or Insert, including into an empty document.
- Supported import families: PDF; PNG/JPEG, TIFF, HEIC/HEIF, WebP, GIF and other supported raster images; SVG; TXT, Markdown, DOCX and RTF.
- DOCX/RTF layout conversion requires a supported installed converter such as Microsoft Word or LibreOffice; Ashina explains the requirement if none is available.
- Choose **Edit → Insert → Header & Footer** for page numbers, Bates numbers or custom text. Choose **Edit → Insert → Watermark** for a text or image watermark. Set the page range and appearance, and preview a watermark in front of or behind the page content.
- Multiple-pages-per-sheet output with margins, headers/footers and watermarks.

## Forms

- Choose **Forms → Fields** for text fields, check boxes, radio buttons, dropdowns, list boxes and buttons. Add image, date and signature fields directly from the toolbar.
- Move, resize and style fields; configure names, tooltips, requirements, choices and defaults.
- Fill forms and use **Forms → Manage form** for tab order, data exchange and changes to the whole form.
  - Arrange tab order by rows or columns and show field-order numbers.
  - Import or export form values as FDF, XFDF or CSV.
  - Choose **Clear** to restore default values or **Flatten** to make values part of the page. Both ask for confirmation.
- Apply [sandboxed JavaScript field rules](docs/form-javascript.md) for calculations, validation and number, currency, percentage, date and standard US digit formatting. Undo an input and its calculated results together.
- Detect likely fields in paper-style forms.
- Reusable layouts for tables, labeled fields, checklists, choice groups and signature blocks.
- Store personal details locally and review suggested field matches before filling.

## Sign and protect

- Before signing or sharing, open **Sign → Document Health** or choose **Document health** in Export. Review missing required fields, unresolved comments, possible text overflow, font substitution risks, attachments, hidden information and signature warnings. Select a page-specific finding to inspect it. The check leaves the document unchanged.
- Health checks can flag content near page edges or fonts that might look different elsewhere. A clean report cannot guarantee that every viewer will render a PDF identically or that all private information is gone. The report indicates incomplete checks, including the 2,000-page and 5,000-finding limits.

- **Manage signatures** separates ink and digital signatures, with their own defaults and placement options.
- Draw, type, generate handwriting from your name or import an image. Reuse saved signatures from **Sign in ink**.
- Certificate-based signing with separate results for integrity, signer trust and later edits. Incomplete verification is identified. Online revocation and trusted timestamps are outside these offline checks.
- Four digital signature templates with a live page preview and English, Turkish or German signing details.
- With Digital Sign or Quick Sign, drag the preview with a mouse or finger, or nudge it with the arrow keys (1 pt, or 10 pt with Shift). Choose ✓ to sign a copy or × to discard the preview. Existing signature fields stay in place.
- **Quick Sign** uses your default identity and appearance.
- **Sign → Request signature** previews a signature field for someone else. Change or clear **Signing prompt**, drag the box or nudge it with the arrow keys, then choose **Add field**. You can edit the prompt again in **Forms → Properties**. Save and share the PDF when ready.
- Digital signatures, including Quick Sign, record the signer’s local time and UTC offset. Dated designs show both on the page.
- Signing a copy keeps pending unsaved changes in the original tab and retains its recovery copy.
- Supported signing and editing workflows preserve existing signed revisions; changes may affect a signature's document-modification status.
- Open password-protected PDFs; save protected copies or remove protection when permitted.
- Redact supported text and images with checks for retained source data. Review other occurrences of shared material. Flatten marked pages when precise removal is unavailable.
- Signed/encrypted documents have operation-specific restrictions, explained before changing them.

## OCR, comparison and conversion

- On-device OCR for all pages, the current page or a selected range.
- Review/copy recognized text and jump to its page; save a searchable text layer without changing the scan's visible appearance.
- Mac OCR uses Apple Vision. Windows bundles Tesseract with English, Turkish and German models.
- Compare two PDFs side by side using Text, Visual or Combined mode. Step through highlighted edits, scanned regions, visible drawings and layout changes.
- Export text to DOCX, TXT or Markdown; export page appearances as PNG/JPEG.
- Choose one of five quality levels in **Reduce File Size**. Check the new size and savings before applying it. Lower quality can make small text in scans harder to read.
- Flatten PDFs to rendered page images.
- Reusable document templates and local batch processing for OCR, compression, numbering and watermarks.

## Private translation

- Translate selected text or a page in the right panel, with original/result views, language choices, Copy and cancellation.
- Optionally attach a translation as an undoable note; translation does not replace the source text.
- macOS 26+ uses Apple's installed on-device translation models; language downloads require an explicit action.
- Windows uses a local CTranslate2/SentencePiece runtime with downloadable English ↔ Turkish, German, French and Spanish packs.
- No cloud fallback and no separate translation history. Model availability and supported language pairs vary by backend.

## Prepare for sharing

**Export → Prepare for sharing…** creates a separate copy. The same dialog is available through Tools and Find a Tool.

- Remove comments/drawings, document metadata and attachments/voice recordings.
- Default full cleanup rebuilds each visible page as an image in a fresh PDF, excluding source objects, hidden text, cropped content and previous revisions.
- Choose output resolution; cancel processing before the output is written.
- Keep searchable text with selective cleanup by turning off hidden-content removal. This mode clearly reports that hidden information may remain.
- The original document is not overwritten.

Visible sensitive information must be redacted first. Full cleanup removes search/editability, interactive forms/links and digital signature validity from the sharing copy. Review the exported document before distributing it.

## Automations

Open **Tools → Automations** and choose a script by name to preview a copy of your PDF. Star your favorites in **Script Library** to put them first. **Quick Batch** handles up to 50 PDFs. **Record Workflow** turns supported edits into a reusable script. In **Script Editor**, combine visual steps with Rhai, ask for values at run time and test with breakpoints. See the [workflow guide](docs/automations.md) and [function reference](docs/script-functions.md).

## Appearance, productivity and file safety

- **File → Save All** saves changed documents in sequence. When closing several edited tabs, leave checked the files whose changes you want to save. Unchecked changes are discarded only when closing succeeds. Cancelling during a save leaves tabs open and allows the current file to finish. Files already saved stay saved.
- **Tools → Compare with Last Saved** compares the current document with its saved version. This requires a saved PDF without password protection. If another app changed the file, Ashina stops the comparison.
- **View → Document Recovery** lists all copies. Only new copies prompt on startup. Supported password-protected edits keep PDF encryption and require a password on restore. Recovery opens a separate tab. After an interrupted session, automatic tab reopening pauses so you can reopen files individually.
- Resizable windows including Review comments and Document history remember their placement and adjust to smaller displays.

- Five visual styles: Studio (default), Sage, Graphite, Glacier and Calico.
- Light, dark or system appearance; compact visual previews and icon-color choices.
- Distinct selected modes and tools, contextual settings icons and configurable interface density.
- Reusable text/artwork styles, keyboard shortcuts and Find a Tool.
- Save, Save As, Undo, Redo and document history where supported. Ashina verifies temporary output before replacing files and checks each autosave before replacing the previous recovery copy.
- **Help → Video tutorials** opens the lessons for your current mode or tool in your browser. From Home, browse the [video library and practice PDFs](https://ashina.gokcol.online/#tutorials). The written guide in **Help & tutorials** works offline.
- Read **What’s New** offline and copy version and build details from **About**.
- Optional automatic checks run at most once a day. A dismissible badge indicates a new update. Direct downloads use GitHub, and Store copies use their own Store. You choose when to start an update in Ashina.
- Local document processing and libraries. Optional translation features and external conversion have their own platform/service requirements.

## Practical limits

- Existing PDF editing depends on how the source encodes text, fonts, images and layout. Not every PDF can be reconstructed as if it were a word-processing document.
- DOCX export provides readable text and basic paragraphs, not a faithful recreation of arbitrary PDF layouts.
- Scans need OCR for word-level comparison. Visual comparison works directly on rendered pages and can miss small or low-contrast changes.
- Standard AcroForms are editable within the documented field capabilities. Desktop XFA support is view-only. Fixed forms use their PDF pages. Supported dynamic forms offer a text preview of labels and saved values. Complex layouts, images and script-driven changes may be missing.
- A black shape, cropped area or blurred image is not secure redaction.
- Readers differ in support for interactive attachments, review details and editable appearances.
- Published desktop packages target Apple Silicon Macs and Windows x64 / ARM64. Use ARM64 for Windows on ARM, including Parallels on Apple Silicon; use x64 for Intel/AMD PCs. Microsoft Store packaging currently remains x64. The separate iPad development preview does not have full desktop parity.

## Feature freeze

Version 3.1.3 closes the agreed feature set. Subsequent work prioritizes reliability, performance, compatibility, accessibility/usability corrections and regression prevention. New feature work requires a separate decision.
