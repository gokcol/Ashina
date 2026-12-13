# Automations in Ashina

On macOS and Windows, open **Tools → Automations**. Choose an enabled script by name to preview the result on a copy of the open PDF. From Home, or if the script needs a reference, image or password, choose the input and run the preview when ready. The menu puts starred scripts first.

- **Quick Batch** combines OCR, page numbering, a text watermark and compression. Choose PDFs, set the options and preview one file. For multiple files, choose **Run on … PDFs…** to write new copies. **Edit as workflow** lets you save a recipe as a named script.
- **Record Workflow** captures supported actions as you work on a PDF.
- **Script Library** manages saved scripts. You can also reach it from **Home → Tools for You**.
- **Script Editor** opens a new workflow. For an existing script, choose **Edit script** from its preview or the library.

## Record a workflow

1. Open an editable, unsigned, unencrypted PDF and finish any pending changes. Choose **Record Workflow**. Your edits still change the open document. The recording follows Undo and Redo on this tab and pauses when you switch tabs.
2. Try rotating a page and changing the document title. Watch the count at the bottom of the window. The recorder can capture up to 32 steps.
3. Choose **Stop recording**, review the actions and give the workflow a name. Choose **Save to library** to keep it. **Run preview** uses a snapshot from before recording so the first rotation only happens once. You can also choose other PDFs.

The recorder supports page rotation, reordering, deletion, A4 blank pages, cropping, resizing, basic document properties, OCR, compression, clearing and flattening forms, and some headers, footers and watermarks. Marks use the script styling presets. **Metadata and mark text can be saved in the script.** Review them before sharing it.

Document text edits, drawing gestures, field input, digital signatures, passwords and inserted files are outside the recorder’s scope. Check the recorded steps before reusing them, especially if an omitted change affected page numbers.

## Manage scripts

Selecting a library row shows its description and actions. Click the star to pin or unpin it in the Automations menu. Use **Choose PDFs…** to select saved files or **Current PDF** to work on a snapshot of the open document. Click **Run preview** to start.

- **New script** opens the Rhai editor. Add visual steps and code, give the script a unique name, then click **Save to library**. Your library is local to this Ashina profile.
- Use **Edit script** and **Save changes** to update a saved script. **Rename** and **Duplicate** also work on the built-in scripts. Duplicate first to keep the original unchanged.
- Clear **Enable script** to block previews and runs and hide it from the Automations submenu and the editor’s **Scripts** menu. Find it again using **Disabled** in the library. Disabled scripts remain editable.
- Use the reset arrow to restore a built-in script. The enabled setting stays as you chose it. Use the trash icon to delete a custom script. Both actions ask for confirmation.
- **Import…** adds a local copy of an `.ashflow` or `.rhai` file. Imports start disabled. Use **Edit script** to review the source, then select **Enable script** to check its syntax and make it available.
- **Export script** saves a new file. Choose **Ashina workflow** to preserve editable steps or **Rhai source** to export the complete code.

| Starter | What it does |
| --- | --- |
| Review copy | Adds numbers to multi-page PDFs, marks every page DRAFT and tries balanced compression. |
| Searchable archive | Runs OCR where needed, then compresses at high quality. |
| Smaller email copy | Uses the smallest image quality preset. |
| Number all pages | Prints the page number and total on every page. |
| Remove document metadata | Clears metadata. Comments and attachments remain. |
| Flag confidential documents | Adds an INTERNAL USE ONLY watermark when searchable text contains `CONFIDENTIAL`. |
| Rotate the first page | Turns the first page clockwise by 90 degrees. |
| Check for searchable text | Reports the page count and whether the document has any searchable text. |

## Try a workflow

1. Open an unsigned, unencrypted PDF and finish any active text or table edit. Open the Script Library to take a snapshot of your document. You can also start from Home and click **Choose PDFs…**.
2. Select **Review copy** and choose **Edit script**. This workflow numbers documents longer than one page, adds a DRAFT watermark and tries balanced compression. Select **Watermark** to change the text or opacity.
3. Click **+ Add action** for more steps. Drag a step number or use the arrows to change the order. Place OCR before watermarks and page numbers so generated text does not influence scan detection.
4. Use **Check syntax** to check the whole program without processing a file. **Test to step** runs through the selected step. **Run preview** runs the complete workflow on a copy and shows the first page and log. PDF-specific errors and unknown operations are reported during the run.
5. Choose **Open in tab** to inspect the complete result as an unsaved PDF or **Save copy…** to create a PDF with a new name. Use **Save changes** or **Save to library** at the top to keep the workflow itself before quitting Ashina.

For a batch, select 2–50 PDFs and choose a representative input from the list. After a full preview, use **Run on … PDFs…** and choose an output folder separate from the input folders. Each job reads the saved file from disk and starts with fresh variables. A failed file gets a separate error and the next file can still run. Completed copies remain if you cancel. Existing files are preserved and duplicate names get a numeric suffix.

## Ask for values when running

In the editor, choose **+ Add action → Ask when running**. Give the question a short label and choose what to change. You can ask for a title, author, watermark, footer date or pages to rotate. For example, ask for a reviewer's name each time you prepare a review copy.

Scripts can also use these functions directly.

```rhai
doc.set_author(ask_text("Reviewer"));
doc.add_footer(ask_date("Review date"));
doc.rotate(ask_pages("Pages to turn clockwise"), true);
```

The preview asks once per label and input type. You can ask for up to 12 values. A batch reuses these answers for all files and validates page ranges for each PDF. A file that needs a new answer will report an error. Answers are excluded from the saved workflow but a script can write them to its output or log. Never enter secrets here.

## Debug a script

Open **Edit script → Debug…**. Click a line number to toggle a breakpoint, then **Run to breakpoint**. Without breakpoints, choose **Step into script**. While paused, check the current line, variables, page count and changes. Use **Step**, **Continue** or **Stop**. Debugging uses the preview copy.

## Mix visual actions and Rhai

**Visual** shows settings inside the step list. **Split** shows the selected step beside the list, including the Rhai generated by a visual action. **Convert step to script** makes that step editable as code. To insert your own code between two visual actions, add **Custom script** and move it into position.

**Script** shows the complete program in execution order. **Edit as one script** combines all actions into one editable block. Use the top undo button to restore the previous workflow after conversion. Save the original workflow first if you want to keep both versions. Each PDF starts with its own `doc` variable. The steps share variables in one program. Line numbers in errors refer to the complete program.

```rhai
let pages = doc.page_count();
print(`Page count = ${pages}`);
if pages > 1 {
    doc.add_page_numbers();
}
if doc.contains("CONFIDENTIAL") {
    doc.watermark("INTERNAL", 20);
}
doc.compress("balanced");
```

**Open…** accepts a UTF-8 `.rhai` file as one editable step or a versioned `.ashflow` JSON workflow. Try the [Turkish review workflow](../examples/automations/inceleme.ashflow) or the [conditional audit script](../examples/automations/denetim.rhai). The latter only changes a PDF containing the exact word sequence `Denetim`.

## Find and insert a function

Choose **New script** or **Edit script** in the Script Library. Click **Function Browser** beside the workflow name. Search by task or filter by category to see each function's arguments, return value and example. **Insert at cursor** inserts the example into editable Rhai. When a visual action is selected, **Add as step** appends the example as an editable script step. Double-clicking a function performs the same action.

In editable code, type `doc.` and a few letters. Use the arrow keys to choose a suggestion, Tab or Enter to accept it, or Escape to dismiss it. You can also click a suggestion. The browser wraps returned values in `print()` so you can see them in the preview log. In your own conditions and expressions, use the value directly.

See the [complete function reference](script-functions.md) for examples of every PDF function. Try [Document check](../examples/automations/document-check.rhai) for a read-only summary of pages, forms, bookmarks, links and review annotations. Select a reference PDF to include a visual comparison.

## Provide a reference PDF, image or password

Expand **Resources** in the editor. Each selection applies to the preview and to every input in that batch. Choose resources only for scripts you trust. They can read selected content and include it in output PDFs, PNGs and the preview log. Resource files, their paths and the password are excluded from saved workflows. Selecting another script or closing Automations clears the resources.

- **Reference PDF** supplies the earlier version for comparison or the extra pages for insertion. Use an unsigned, unencrypted PDF. Comparison treats the working copy as the newer version.
- **Image** provides artwork for insertion or replacement. The input limit is 32 MB and 24 million pixels, with a maximum of 8,192 pixels per side.
- **Output password** applies to copies produced by `doc.protect()`. Enter and confirm it here. The interpreter never receives it. Protection happens after all steps. Supplying a password without running `protect()`, or calling `protect()` without a password, stops that run. Protected copies must be saved to disk. PNG extraction requires a separate run.

For example, select an earlier PDF as the reference, then run this script to flag a visually changed copy.

```rhai
if doc.has_reference() {
    let changes = doc.compare_visual();
    if changes > 0 {
        doc.add_note(1, 36, 72, "Compare with the previous revision.");
    }
}
```

Use **Export PNGs** after previewing `extract_image()` or `capture_area()`. Output goes in a new folder. Batch runs that produce PNGs require a representative preview with PNGs first. Each result gets its own image subfolder next to the processed PDF. Errors are reported per input, and existing files stay intact.

## Choose the right operation

- Page numbers and item indexes start at **1**. A range such as `"2,4-6"` selects pages 2, 4, 5 and 6. Use `""` for all pages where the function allows it. Reordering requires every page exactly once. Extraction replaces the working copy with the requested pages, and the original PDF stays unchanged.
- Coordinates are displayed PDF points measured from the page's top left. Boxes use x, y, width and height. There are 72 points per inch.
- Search is case-sensitive. Recognition can miss text in images. Text replacement works inside individual editable text runs, with a maximum of 256 changed runs per call. It cannot reflow paragraphs or join text split across runs. A zero result means the engine found no editable match.
- Use `redact_text()` or `redact_area()` for sensitive visible content. Check every affected page manually, particularly scans. Redaction converts affected page content to images. `sanitize()` rebuilds the visible document, removing hidden content, annotations, interactive forms and searchable text. Any PNGs captured earlier still contain the content visible at capture time.
- Review indexes count editable Ashina review annotations. Imported or externally modified annotations may be preserved as foreign objects. Bulk comment removal has a wider scope, including foreign comments and stamps.
- Comparison returns a count and logs up to 20 changes. Text comparison works on words in extracted text. Visual comparison looks for changed regions in rendered pages, including scans. Neither comparison changes the PDF.


## Limits

- Opening a PDF or importing a workflow never starts a script. Review imported code before choosing a test or run command.
- Ashina embeds a restricted Rhai interpreter. Scripts can work with the current copy through the operations above. The host handles file selection and saving. The interpreter exposes no file paths, shell, network access, module imports or dynamic evaluation.
- A run can export up to 32 PNGs totaling 64 MB. A workflow has up to 32 steps and 32 KiB of combined Rhai source. Imported files are limited to 256 KiB, and each PDF to 256 MiB and 10,000 pages.
- Each run allows up to 50,000 interpreter operations and 64 PDF calls. The preview log keeps the first 100 messages, up to 512 characters each. Cancellation is cooperative and may wait for an active PDF operation to finish.
